mod partners;
mod programs;
mod team;
use crate::{Actor, AppState, Error, audit, auth, billing};
use axum::{
    Json, Router,
    extract::{Path, State},
    routing::{delete, get, patch, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/programs", get(programs::list).post(programs::create))
        .route("/api/programs/{id}", patch(programs::update))
        .route("/api/partners", get(partners::list).post(partners::create))
        .route("/api/partners/{id}", patch(partners::update))
        .route("/api/team", get(team::list).post(team::add))
        .route("/api/team/claim", post(team::claim))
        .route("/api/team/invitations", get(team::pending))
        .route("/api/team/invitations/{id}", delete(team::cancel))
        .route("/api/team/{id}", delete(team::remove))
        .route("/api/keys", get(team::keys).post(team::issue))
        .route("/api/keys/{id}", delete(team::revoke))
        .route("/api/audit", get(team::history))
}

fn validate_name(name: &str) -> Result<(), Error> {
    if name.trim().is_empty() || name.len() > 120 || name.chars().any(char::is_control) {
        Err(Error::bad("Enter a name of up to 120 bytes."))
    } else {
        Ok(())
    }
}
fn identifier(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 80
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
async fn records(
    db: &sqlx::PgPool,
    workspace_id: Uuid,
    sql: &'static str,
) -> Result<Json<Vec<Value>>, Error> {
    Ok(Json(
        sqlx::query_scalar(sql)
            .bind(workspace_id)
            .fetch_all(db)
            .await?,
    ))
}
fn merge(mut current: Value, patch: Value) -> Result<Value, Error> {
    let fields = patch
        .as_object()
        .ok_or_else(|| Error::bad("Send a JSON object."))?;
    for (key, value) in fields {
        current[key] = value.clone()
    }
    Ok(current)
}
