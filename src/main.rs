mod auth;
mod billing;
mod connectors;
mod ledger;
mod management;
mod portal;
#[cfg(test)]
mod scenarios;
mod server;

use auth::Actor;
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use rand::RngCore;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub key: [u8; 32],
    pub site_url: String,
    pub api_url: String,
    pub http: reqwest::Client,
    login_slots: std::sync::Arc<tokio::sync::Semaphore>,
}

#[derive(Debug)]
pub struct Error(StatusCode, String);

impl Error {
    pub fn bad(message: impl Into<String>) -> Self {
        Self(StatusCode::BAD_REQUEST, message.into())
    }
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self(StatusCode::FORBIDDEN, message.into())
    }
    pub fn not_found(message: impl Into<String>) -> Self {
        Self(StatusCode::NOT_FOUND, message.into())
    }
    pub fn conflict(message: impl Into<String>) -> Self {
        Self(StatusCode::CONFLICT, message.into())
    }
    pub fn internal(_message: impl Into<String>) -> Self {
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            "The service could not finish the request. Try again or contact the operator.".into(),
        )
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}
impl std::error::Error for Error {}
impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        match error {
            sqlx::Error::RowNotFound => Self::not_found("Record not found. Refresh the page."),
            sqlx::Error::Database(ref db) if db.is_unique_violation() => {
                Self::conflict("This record already exists. Check the name, email or code.")
            }
            sqlx::Error::Database(ref db)
                if db.is_check_violation() || db.is_foreign_key_violation() =>
            {
                Self::bad("Invalid record. Check the fields and try again.")
            }
            _ => {
                eprintln!("Database request failed. Check the database connection and schema.");
                Self::internal("database")
            }
        }
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (self.0, Json(serde_json::json!({"error":self.1}))).into_response()
    }
}
fn token() -> String {
    let mut bytes = [0_u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}
fn short_code() -> String {
    token()[..16].to_owned()
}

async fn audit(
    tx: &mut PgConnection,
    actor: &Actor,
    action: &str,
    entity_id: Uuid,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO audit(id,workspace_id,user_id,action,entity_id) VALUES ($1,$2,$3,$4,$5)",
    )
    .bind(Uuid::now_v7())
    .bind(actor.workspace_id)
    .bind(actor.user_id)
    .bind(action)
    .bind(entity_id)
    .execute(tx)
    .await?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    server::run().await
}
