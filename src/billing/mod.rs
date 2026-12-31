mod access;
mod checkout;
mod config;
mod webhooks;

#[cfg(test)]
pub(crate) use access::HOSTED;
pub(crate) use access::{authorize_program, available, can_track, require_access};
pub(crate) use config::validate_config;

use crate::{Actor, AppState, Error};
use axum::{
    Json, Router,
    extract::State,
    routing::{get, post},
};
use config::Config;
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

pub(crate) async fn require_tracking(
    conn: &mut PgConnection,
    workspace: Uuid,
) -> Result<(), Error> {
    if can_track(conn, workspace).await? {
        Ok(())
    } else {
        Err(Error::forbidden(
            "Choose a plan or pause programs above its limit before you record referrals.",
        ))
    }
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/billing", get(status))
        .route("/api/billing/checkout", post(checkout::create))
        .route("/api/billing/portal", post(checkout::portal))
        .route("/billing/stripe", post(webhooks::stripe))
        .route("/billing/turmite", post(webhooks::turmite))
}

async fn card_account(conn: &mut PgConnection, workspace: Uuid) -> Result<Option<String>, Error> {
    Ok(sqlx::query_scalar(
        "SELECT stripe_customer FROM billing_orders WHERE workspace_id=$1
         AND stripe_customer IS NOT NULL ORDER BY created_at DESC LIMIT 1",
    )
    .bind(workspace)
    .fetch_optional(conn)
    .await?)
}

async fn open_subscription(conn: &mut PgConnection, workspace: Uuid) -> Result<bool, Error> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM billing_orders WHERE workspace_id=$1
         AND stripe_subscription IS NOT NULL AND canceled_at IS NULL)",
    )
    .bind(workspace)
    .fetch_one(conn)
    .await?)
}

async fn status(State(state): State<AppState>, actor: Actor) -> Result<Json<Value>, Error> {
    let Some(config) = Config::read()? else {
        return Ok(Json(json!({"hosted": false, "plans": [], "providers": [],
            "provider": null, "plan": null, "expires_at": null, "portal": false})));
    };
    let mut conn = state.db.acquire().await?;
    let workspace = actor.workspace_id;
    let access = access::current(&mut conn, workspace).await?;
    let subscription = open_subscription(&mut conn, workspace).await?;
    let portal = actor.role == "owner"
        && config.stripe.is_some()
        && card_account(&mut conn, workspace).await?.is_some();
    let mut providers = vec![];
    if !subscription {
        match access.as_ref().map(|a| a.provider.as_str()) {
            None => {
                if config.stripe.is_some() {
                    providers.push("stripe");
                }
                if config.turmite.is_some() {
                    providers.push("turmite");
                }
            }
            Some("turmite") if config.turmite.is_some() => providers.push("turmite"),
            _ => {}
        }
    }
    Ok(Json(json!({
        "hosted": true,
        "plans": config.plans,
        "providers": providers,
        "plan": access.as_ref().map(|a| &a.plan),
        "provider": access.as_ref().map(|a| &a.provider),
        "expires_at": access.map(|a| a.expires_at),
        "portal": portal,
    })))
}
