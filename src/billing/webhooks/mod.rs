mod card;
mod prepaid;
#[cfg(test)]
mod tests;

use super::{access, config::Config};
use crate::{
    AppState, Error,
    connectors::{identifier, verify_stripe, verify_turmite},
};
use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

#[derive(sqlx::FromRow)]
struct Order {
    id: Uuid,
    checkout_id: String,
    plan: String,
    amount: i64,
    max_programs: i32,
    days: i32,
    stripe_price: Option<String>,
}

struct Receipt<'a> {
    provider: &'static str,
    invoice: &'a str,
    payment: Option<&'a str>,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
}

fn invalid() -> Error {
    Error::bad("The payment details do not match the order. Check the webhook settings.")
}

fn signature_error() -> Error {
    Error::forbidden("The signature is invalid. Check the webhook secret and timestamp.")
}

async fn order(db: &mut PgConnection, id: Uuid, provider: &str) -> Result<Order, Error> {
    let workspace =
        sqlx::query_scalar("SELECT workspace_id FROM billing_orders WHERE id=$1 AND provider=$2")
            .bind(id)
            .bind(provider)
            .fetch_one(&mut *db)
            .await?;
    access::lock(db, workspace).await?;
    Ok(sqlx::query_as(
        "SELECT id,checkout_id,plan,amount,max_programs,days,stripe_price
         FROM billing_orders WHERE id=$1 AND workspace_id=$2 AND checkout_id IS NOT NULL",
    )
    .bind(id)
    .bind(workspace)
    .fetch_one(db)
    .await?)
}

async fn close(db: &mut PgConnection, id: Uuid) -> Result<(), Error> {
    sqlx::query("UPDATE billing_orders SET sealed_url=NULL, checkout_expires=LEAST(checkout_expires,now()) WHERE id=$1")
        .bind(id).execute(db).await?;
    Ok(())
}

async fn settle(db: &mut PgConnection, order: &Order, receipt: Receipt<'_>) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO billing_receipts
          (id,order_id,provider,invoice_id,payment_id,plan,max_programs,amount,starts_at,ends_at)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT DO NOTHING",
    )
    .bind(Uuid::now_v7())
    .bind(order.id)
    .bind(receipt.provider)
    .bind(receipt.invoice)
    .bind(receipt.payment)
    .bind(&order.plan)
    .bind(order.max_programs)
    .bind(order.amount)
    .bind(receipt.start)
    .bind(receipt.end)
    .execute(&mut *db)
    .await?;
    close(db, order.id).await
}

async fn refund(
    db: &mut PgConnection,
    provider: &str,
    payment: &str,
    amount: i64,
) -> Result<(), Error> {
    // Card events contain the cumulative refund and can arrive in reverse order.
    sqlx::query(
        "INSERT INTO billing_refunds (id,provider,payment_id,amount) VALUES ($1,$2,$3,$4)
         ON CONFLICT (provider,payment_id) DO UPDATE SET amount=GREATEST(billing_refunds.amount,EXCLUDED.amount)",
    ).bind(Uuid::now_v7()).bind(provider).bind(payment).bind(amount).execute(db).await?;
    Ok(())
}

pub(super) async fn stripe(
    State(state): State<AppState>,
    headers: HeaderMap,
    raw: Bytes,
) -> Result<StatusCode, Error> {
    let config = Config::required()?;
    let keys = config.stripe.as_ref().ok_or_else(signature_error)?;
    receive_card(&state.db, keys, &headers, &raw).await
}

async fn receive_card(
    db: &PgPool,
    keys: &super::config::Credentials,
    headers: &HeaderMap,
    raw: &[u8],
) -> Result<StatusCode, Error> {
    if !verify_stripe(headers, raw, keys.secret.as_bytes()) {
        return Err(signature_error());
    }
    let event: Value = serde_json::from_slice(raw).map_err(|_| invalid())?;
    let live = keys.api_key.starts_with("rk_live_") || keys.api_key.starts_with("sk_live_");
    if event["livemode"].as_bool() != Some(live) {
        return Err(invalid());
    }
    let mut tx = db.begin().await?;
    card::apply(&mut tx, &event).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn turmite(
    State(state): State<AppState>,
    headers: HeaderMap,
    raw: Bytes,
) -> Result<StatusCode, Error> {
    let server = Config::required()?.turmite.ok_or_else(signature_error)?;
    receive_crypto(&state.db, &server.credentials.secret, &headers, &raw).await
}

async fn receive_crypto(
    db: &PgPool,
    secret: &str,
    headers: &HeaderMap,
    raw: &[u8],
) -> Result<StatusCode, Error> {
    if !verify_turmite(headers, raw, secret.as_bytes()) {
        return Err(signature_error());
    }
    let event: Value = serde_json::from_slice(raw).map_err(|_| invalid())?;
    let mut tx = db.begin().await?;
    prepaid::apply(&mut tx, &event).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
