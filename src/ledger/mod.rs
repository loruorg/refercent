mod attribution;
mod commissions;
mod payouts;
mod reports;
mod tracking;

use crate::{AppState, Error};
use axum::{
    Router,
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/r/{code}", get(tracking::redirect))
        .route("/api/track", post(tracking::track))
        .route("/api/clicks", get(reports::clicks))
        .route("/api/leads", get(reports::leads).post(attribution::lead))
        .route("/api/report", get(reports::report))
        .route(
            "/api/conversions",
            get(reports::commissions).post(commissions::manual_sale),
        )
        .route("/api/conversions/{id}", get(reports::details))
        .route(
            "/api/conversions/{id}/refund",
            post(commissions::manual_refund),
        )
        .route("/api/commissions", get(reports::commissions))
        .route("/api/commissions/{id}/{action}", post(commissions::review))
        .route("/api/payouts", get(reports::payouts).post(payouts::settle))
        .route("/api/balances", get(reports::balances))
        .route("/api/balances.csv", get(payouts::export))
}

pub enum Event {
    Sale(Sale),
    Refund(Refund),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sale {
    #[serde(skip)]
    pub provider: String,
    pub order_id: String,
    pub customer_id: Option<String>,
    pub email: Option<String>,
    pub click_id: Option<Uuid>,
    pub code: Option<String>,
    pub coupon: Option<String>,
    pub amount: i64,
    pub currency: String,
}

pub struct Refund {
    pub provider: String,
    pub order_id: String,
    pub refunded: Option<i64>,
    pub dispute: Option<Dispute>,
}

#[derive(Clone, Copy)]
pub enum Dispute {
    Open,
    Won,
    Lost,
}

pub async fn record(tx: &mut PgConnection, workspace: Uuid, event: Event) -> Result<Value, Error> {
    lock(tx, workspace).await?;
    match event {
        // Keep reversals for earlier sales even when hosting has expired.
        Event::Sale(_) if !crate::billing::can_track(tx, workspace).await? => {
            Ok(serde_json::json!({"status":"inactive"}))
        }
        Event::Sale(sale) => commissions::sale(tx, workspace, sale, None).await,
        Event::Refund(refund) => commissions::refund(tx, workspace, refund, None).await,
    }
}

// The caller keeps this lock until the provider receipt and the ledger commit together.
// It excludes other financial writes for this workspace without blocking clicks or reports.
async fn lock(tx: &mut PgConnection, workspace: Uuid) -> Result<(), Error> {
    sqlx::query("SELECT id FROM workspaces WHERE id=$1 FOR NO KEY UPDATE")
        .bind(workspace)
        .fetch_one(tx)
        .await?;
    Ok(())
}

fn check_id(id: &str) -> Result<(), Error> {
    if id.trim().is_empty() || id.len() > 255 || id.chars().any(char::is_control) {
        return Err(Error::bad("Use an ID with 1 to 255 characters."));
    }
    Ok(())
}

const FINANCE: &[&str] = &["owner", "admin", "finance"];

#[cfg(test)]
mod tests;
