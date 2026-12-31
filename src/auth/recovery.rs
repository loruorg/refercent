use super::{digest, email, password};
use crate::{Actor, AppState, Error, token};
use axum::{Json, extract::State, http::StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Deserialize)]
pub(super) struct Proof {
    current: String,
}

pub(super) async fn issue(
    State(state): State<AppState>,
    actor: Actor,
    Json(proof): Json<Proof>,
) -> Result<Json<Value>, Error> {
    actor.session_only()?;
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id=$1")
        .bind(actor.user_id)
        .fetch_one(&state.db)
        .await?;
    password(&state, proof.current, Some(hash.clone())).await?;
    let code = token();
    sqlx::query("UPDATE users SET recovery_hash=$1 WHERE id=$2 AND password_hash=$3 RETURNING id")
        .bind(digest(&code))
        .bind(actor.user_id)
        .bind(hash)
        .fetch_one(&state.db)
        .await?;
    Ok(Json(json!({"code":code})))
}

#[derive(Deserialize)]
pub(super) struct Reset {
    email: String,
    code: String,
    password: String,
}

fn invalid() -> Error {
    Error::bad("Check the email address and use your latest unused recovery code.")
}

pub(super) async fn redeem(
    State(state): State<AppState>,
    Json(input): Json<Reset>,
) -> Result<StatusCode, Error> {
    let code = input.code.trim();
    if code.len() != 64 || !code.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid());
    }
    let mut tx = state.db.begin().await?;
    let user:Uuid=sqlx::query_scalar("UPDATE users SET recovery_hash=NULL, failures=0,first_failure=NULL WHERE email=$1 AND recovery_hash=$2 RETURNING id")
        .bind(email(&input.email)?).bind(digest(code)).fetch_optional(&mut *tx).await?.ok_or_else(invalid)?;
    let hash = password(&state, input.password, None).await?;
    sqlx::query("UPDATE users SET password_hash=$1 WHERE id=$2")
        .bind(hash)
        .bind(user)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM sessions WHERE user_id=$1")
        .bind(user)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM api_keys WHERE user_id=$1")
        .bind(user)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
