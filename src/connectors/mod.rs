mod secret;
mod signature;
mod stripe;
#[cfg(test)]
mod tests;
mod turmite;

use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post, put},
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{Actor, AppState, Error, audit, billing};
pub(crate) use secret::{seal, unseal};
pub(crate) use signature::{verify_stripe, verify_turmite};
pub(crate) use turmite::minor_units;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/connectors", get(list))
        .route(
            "/api/connectors/{provider}",
            put(connect).delete(disconnect),
        )
        .route("/api/orders/turmite", post(turmite::register))
        .route("/webhooks/{provider}/{workspace_id}", post(receive))
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Provider {
    Stripe,
    Turmite,
}

impl Provider {
    fn name(self) -> &'static str {
        match self {
            Self::Stripe => "stripe",
            Self::Turmite => "turmite",
        }
    }

    fn info(self, workspace: Uuid, connected: bool, last: Option<DateTime<Utc>>) -> Value {
        json!({
            "provider": self.name(),
            "connected": connected,
            "path": format!("/webhooks/{}/{workspace}", self.name()),
            "last_event_at": last,
        })
    }
}

async fn list(State(state): State<AppState>, actor: Actor) -> Result<Json<Vec<Value>>, Error> {
    let connected = sqlx::query_as::<_, (String, Option<DateTime<Utc>>)>(
        "SELECT provider, last_event_at FROM connectors WHERE workspace_id = $1",
    )
    .bind(actor.workspace_id)
    .fetch_all(&state.db)
    .await?;
    let providers = [Provider::Stripe, Provider::Turmite]
        .into_iter()
        .map(|provider| {
            let row = connected.iter().find(|(name, _)| name == provider.name());
            provider.info(
                actor.workspace_id,
                row.is_some(),
                row.and_then(|(_, last)| *last),
            )
        });
    Ok(Json(providers.collect()))
}

#[derive(Deserialize)]
struct Credentials {
    secret: String,
}

async fn connect(
    State(state): State<AppState>,
    actor: Actor,
    Path(provider): Path<Provider>,
    Json(input): Json<Credentials>,
) -> Result<Json<Value>, Error> {
    actor.require(&["owner", "admin"])?;
    billing::require_access(&state.db, actor.workspace_id).await?;
    let secret = input.secret.trim();
    let valid = match provider {
        Provider::Stripe => {
            secret.starts_with("whsec_")
                && (16..=256).contains(&secret.len())
                && secret.bytes().all(|c| c.is_ascii_graphic())
        }
        Provider::Turmite => secret.len() == 48 && secret.bytes().all(|c| c.is_ascii_hexdigit()),
    };
    if !valid {
        return Err(Error::bad(
            "Use the signing secret from the webhook settings.",
        ));
    }
    let id = Uuid::now_v7();
    let sealed = seal(&state.key, id, secret.as_bytes())?;
    let mut tx = state.db.begin().await?;
    // A new ID invalidates deliveries verified with a previous key.
    sqlx::query(
        "INSERT INTO connectors (id, workspace_id, provider, signing_secret) VALUES ($1,$2,$3,$4)
         ON CONFLICT (workspace_id, provider) DO UPDATE
         SET id = EXCLUDED.id, signing_secret = EXCLUDED.signing_secret, last_event_at = NULL",
    )
    .bind(id)
    .bind(actor.workspace_id)
    .bind(provider.name())
    .bind(sealed)
    .execute(&mut *tx)
    .await?;
    audit(
        &mut tx,
        &actor,
        &format!("{}.connected", provider.name()),
        id,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(provider.info(actor.workspace_id, true, None)))
}

async fn disconnect(
    State(state): State<AppState>,
    actor: Actor,
    Path(provider): Path<Provider>,
) -> Result<Json<Value>, Error> {
    actor.require(&["owner", "admin"])?;
    let mut tx = state.db.begin().await?;
    let removed: Option<Uuid> = sqlx::query_scalar(
        "DELETE FROM connectors WHERE workspace_id = $1 AND provider = $2 RETURNING id",
    )
    .bind(actor.workspace_id)
    .bind(provider.name())
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(id) = removed {
        audit(
            &mut tx,
            &actor,
            &format!("{}.disconnected", provider.name()),
            id,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(provider.info(actor.workspace_id, false, None)))
}

fn malformed() -> Error {
    Error::bad("Check the webhook event type and payment fields.")
}

pub(crate) fn identifier(value: &Value) -> Option<&str> {
    value
        .as_str()
        .or_else(|| value["id"].as_str())
        .filter(|s| !s.is_empty())
}

fn delivery_id(provider: Provider, event: &Value, raw: &[u8]) -> Result<String, Error> {
    let signed_id = match provider {
        Provider::Stripe => &event["id"],
        Provider::Turmite if event.get("event").is_some() => &event["delivery_id"],
        // IPN delivery headers are outside the signed payload.
        Provider::Turmite => return Ok(hex::encode(Sha256::digest(raw))),
    };
    signed_id
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 255)
        .map(str::to_owned)
        .ok_or_else(malformed)
}

async fn receive(
    State(state): State<AppState>,
    Path((provider, workspace)): Path<(Provider, Uuid)>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, Error> {
    let unauthorized =
        || Error::forbidden("Check the webhook URL, signing secret and server clock.");
    let (id, sealed) = sqlx::query_as::<_, (Uuid, Vec<u8>)>(
        "SELECT id, signing_secret FROM connectors WHERE workspace_id = $1 AND provider = $2",
    )
    .bind(workspace)
    .bind(provider.name())
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(unauthorized)?;
    let key = unseal(&state.key, id, &sealed)?;
    let verified = match provider {
        Provider::Stripe => verify_stripe(&headers, &body, &key),
        Provider::Turmite => verify_turmite(&headers, &body, &key),
    };
    if !verified {
        return Err(unauthorized());
    }
    let event: Value = serde_json::from_slice(&body).map_err(|_| malformed())?;
    let delivery = delivery_id(provider, &event, &body)?;
    let mut tx = state.db.begin().await?;
    // Serialize related events while the invoice and payment IDs are reconciled.
    let active = sqlx::query(
        "UPDATE connectors SET last_event_at = clock_timestamp()
         WHERE workspace_id = $1 AND provider = $2 AND id = $3",
    )
    .bind(workspace)
    .bind(provider.name())
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if active.rows_affected() == 0 {
        return Err(unauthorized());
    }
    let receipt = sqlx::query(
        "INSERT INTO webhook_receipts (workspace_id, provider, delivery_id)
         VALUES ($1,$2,$3) ON CONFLICT DO NOTHING",
    )
    .bind(workspace)
    .bind(provider.name())
    .bind(delivery)
    .execute(&mut *tx)
    .await?;
    if receipt.rows_affected() == 1 {
        match provider {
            Provider::Stripe => stripe::apply(&mut tx, workspace, &event).await?,
            Provider::Turmite => turmite::apply(&mut tx, workspace, &event).await?,
        }
    }
    tx.commit().await?;
    Ok(StatusCode::OK)
}
