use super::{
    access, card_account,
    config::{Config, Credentials, Plan, Turmite},
    open_subscription,
};
use crate::{
    Actor, AppState, Error,
    connectors::{minor_units, seal, unseal},
};
use axum::{Json, extract::State};
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration as Timeout;
use uuid::Uuid;

const STRIPE: &str = "https://api.stripe.com/v1";
const TIMEOUT: Timeout = Timeout::from_secs(10);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    provider: String,
    plan: String,
}

#[derive(sqlx::FromRow)]
struct Pending {
    id: Uuid,
    provider: String,
    plan: String,
    amount: i64,
    days: i32,
    max_programs: i32,
    stripe_price: Option<String>,
    sealed_url: Option<Vec<u8>>,
}

enum Reservation {
    Resume(String),
    Created { id: Uuid, customer: Option<String> },
}

struct Link {
    id: String,
    url: String,
    expires: DateTime<Utc>,
}

fn failed() -> Error {
    Error::internal("The payment service did not open. Try again in a few minutes.")
}

fn unavailable() -> Error {
    Error::bad("Select an available payment method.")
}

async fn response(request: reqwest::RequestBuilder) -> Result<Value, Error> {
    request
        .timeout(TIMEOUT)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|_| failed())?
        .json()
        .await
        .map_err(|_| failed())
}

fn redirect(value: &Value) -> Result<String, Error> {
    let url = url::Url::parse(value.as_str().ok_or_else(failed)?).map_err(|_| failed())?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(failed());
    }
    match (url.scheme(), url.host_str()) {
        ("https", Some(_)) | ("http", Some("localhost" | "127.0.0.1" | "[::1]")) => Ok(url.into()),
        _ => Err(failed()),
    }
}

async fn reserve(
    state: &AppState,
    workspace: Uuid,
    provider: &str,
    plan: &Plan,
) -> Result<Reservation, Error> {
    let mut tx = state.db.begin().await?;
    access::lock(&mut tx, workspace).await?;
    if open_subscription(&mut tx, workspace).await? {
        return Err(Error::conflict(
            "Manage the current subscription in the billing portal.",
        ));
    }
    if let Some(access) = access::current(&mut tx, workspace).await?
        && (access.provider != "turmite" || provider != "turmite")
    {
        return Err(Error::conflict(
            "Wait until the current plan ends before you switch payment methods.",
        ));
    }
    let active = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM programs WHERE workspace_id=$1 AND active",
    )
    .bind(workspace)
    .fetch_one(&mut *tx)
    .await?;
    if active > i64::from(plan.max_programs) {
        return Err(Error::conflict(
            "Pause some programs or select a plan that covers all active programs.",
        ));
    }
    let stripe_price = if provider == "stripe" {
        plan.stripe_price.as_deref()
    } else {
        None
    };
    let pending = sqlx::query_as::<_, Pending>(
        "SELECT id,provider,plan,amount,days,max_programs,stripe_price,sealed_url FROM billing_orders
         WHERE workspace_id=$1 AND checkout_expires > now() ORDER BY created_at DESC LIMIT 1",
    )
    .bind(workspace)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(order) = pending {
        if order.provider != provider || order.plan != plan.id {
            return Err(Error::conflict(
                "Complete the open checkout or wait for it to expire.",
            ));
        }
        if order.amount != plan.amount
            || order.days != plan.days
            || order.max_programs != plan.max_programs
            || order.stripe_price.as_deref() != stripe_price
        {
            return Err(Error::conflict(
                "The plan changed. Wait for the open checkout to expire before you try again.",
            ));
        }
        let sealed = order
            .sealed_url
            .ok_or_else(|| Error::conflict("Checkout is starting. Try again in a moment."))?;
        let url =
            String::from_utf8(unseal(&state.key, order.id, &sealed)?).map_err(|_| failed())?;
        tx.commit().await?;
        return Ok(Reservation::Resume(url));
    }
    let id = Uuid::now_v7();
    let customer = card_account(&mut tx, workspace).await?;
    // Reserve the order before sending a request. A retry can resume one open checkout.
    sqlx::query(
        "INSERT INTO billing_orders
         (id,workspace_id,provider,plan,amount,days,max_programs,stripe_price,checkout_expires)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,now()+interval '1 minute')",
    )
    .bind(id)
    .bind(workspace)
    .bind(provider)
    .bind(&plan.id)
    .bind(plan.amount)
    .bind(plan.days)
    .bind(plan.max_programs)
    .bind(stripe_price)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Reservation::Created { id, customer })
}

fn matches_price(plan: &Plan, price: &Value) -> bool {
    let interval = match price["recurring"]["interval"].as_str() {
        Some("month") => 1,
        Some("year") => 12,
        _ => return false,
    };
    price["active"] == true
        && price["currency"] == "usd"
        && price["unit_amount"].as_i64() == Some(plan.amount)
        && price["recurring"]["usage_type"] == "licensed"
        && price["recurring"]["interval_count"]
            .as_i64()
            .and_then(|n| n.checked_mul(interval))
            == Some(i64::from(plan.days / 30))
}

async fn card(
    state: &AppState,
    credentials: &Credentials,
    plan: &Plan,
    id: Uuid,
    customer: Option<String>,
) -> Result<Link, Error> {
    let key = &credentials.api_key;
    let price = plan.stripe_price.as_deref().ok_or_else(unavailable)?;
    let actual = response(
        state
            .http
            .get(format!("{STRIPE}/prices/{price}"))
            .bearer_auth(key),
    )
    .await?;
    if actual["id"] != price || !matches_price(plan, &actual) {
        return Err(Error::conflict(
            "The card price has changed. Contact support before you pay.",
        ));
    }
    let data = response(card_request(
        &state.http,
        &state.site_url,
        key,
        price,
        id,
        customer.as_deref(),
    ))
    .await?;
    if data["client_reference_id"] != id.to_string()
        || data["mode"] != "subscription"
        || data["status"] != "open"
        || data["currency"] != "usd"
        || data["amount_total"].as_i64() != Some(plan.amount)
        || customer
            .as_ref()
            .is_some_and(|value| data["customer"] != *value)
    {
        return Err(failed());
    }
    Ok(Link {
        id: data["id"].as_str().ok_or_else(failed)?.into(),
        url: redirect(&data["url"])?,
        expires: data["expires_at"]
            .as_i64()
            .and_then(|s| DateTime::from_timestamp(s, 0))
            .ok_or_else(failed)?,
    })
}

fn card_request(
    http: &reqwest::Client,
    site_url: &str,
    key: &str,
    price: &str,
    id: Uuid,
    customer: Option<&str>,
) -> reqwest::RequestBuilder {
    let mut fields = vec![
        ("mode", "subscription".into()),
        ("payment_method_types[0]", "card".into()),
        ("line_items[0][price]", price.into()),
        ("line_items[0][quantity]", "1".into()),
        ("client_reference_id", id.to_string()),
        (
            "subscription_data[metadata][refercent_order_id]",
            id.to_string(),
        ),
        (
            "success_url",
            format!("{site_url}/app?checkout=done#billing"),
        ),
        ("cancel_url", format!("{site_url}/app#billing")),
        (
            "expires_at",
            (Utc::now() + Duration::minutes(31)).timestamp().to_string(),
        ),
    ];
    if let Some(customer) = customer {
        fields.push(("customer", customer.into()));
    }
    http.post(format!("{STRIPE}/checkout/sessions"))
        .bearer_auth(key)
        .header("Idempotency-Key", id.to_string())
        .form(&fields)
}

async fn prepaid(state: &AppState, server: &Turmite, plan: &Plan, id: Uuid) -> Result<Link, Error> {
    let amount = format!("{}.{:02}", plan.amount / 100, plan.amount % 100);
    let data = response(
        state
            .http
            .post(format!("{}/v1/invoice", server.base))
            .header("x-api-key", &server.credentials.api_key)
            .header("User-Agent", "Refercent")
            .json(&json!({
                "price_amount": amount, "price_currency": "usd", "order_id": id,
                "order_description": format!("Refercent {} ({} days)", plan.name, plan.days),
                "ipn_callback_url": format!("{}/billing/turmite", state.api_url),
                "success_url": format!("{}/app?checkout=done#billing", state.site_url),
                "cancel_url": format!("{}/app#billing", state.site_url),
            })),
    )
    .await?;
    // Turmite returns the decimal amount as a normalized string on invoices.
    let price = data["price_amount"]
        .as_str()
        .and_then(|value| serde_json::from_str(value).ok())
        .and_then(|value| minor_units(&value, "usd"));
    if data["order_id"] != id.to_string()
        || data["price_currency"] != "usd"
        || price != Some(plan.amount)
    {
        return Err(failed());
    }
    Ok(Link {
        id: data["id"].as_str().ok_or_else(failed)?.into(),
        url: redirect(&data["invoice_url"])?,
        expires: data["expiration_estimate_date"]
            .as_str()
            .ok_or_else(failed)?
            .parse()
            .map_err(|_| failed())?,
    })
}

pub(super) async fn create(
    State(state): State<AppState>,
    actor: Actor,
    Json(input): Json<Selection>,
) -> Result<Json<Value>, Error> {
    actor.session_only()?;
    actor.require(&["owner"])?;
    start(&state, actor.workspace_id, &Config::required()?, &input).await
}

async fn start(
    state: &AppState,
    workspace: Uuid,
    config: &Config,
    input: &Selection,
) -> Result<Json<Value>, Error> {
    let plan = config
        .plans
        .iter()
        .find(|p| p.id == input.plan)
        .ok_or_else(|| Error::bad("Select an available plan."))?;
    let provider = input.provider.as_str();
    enum Checkout<'a> {
        Card(&'a Credentials),
        Crypto(&'a Turmite),
    }
    let method = match provider {
        "stripe" => Checkout::Card(config.stripe.as_ref().ok_or_else(unavailable)?),
        "turmite" => Checkout::Crypto(config.turmite.as_ref().ok_or_else(unavailable)?),
        _ => return Err(unavailable()),
    };
    let (id, customer) = match reserve(state, workspace, provider, plan).await? {
        Reservation::Resume(url) => return Ok(Json(json!({"url":url}))),
        Reservation::Created { id, customer } => (id, customer),
    };
    let link = match method {
        Checkout::Card(keys) => card(state, keys, plan, id, customer).await?,
        Checkout::Crypto(server) => prepaid(state, server, plan, id).await?,
    };
    if link.expires <= Utc::now() || link.id.is_empty() {
        return Err(failed());
    }
    let sealed = seal(&state.key, id, link.url.as_bytes())?;
    sqlx::query(
        "UPDATE billing_orders SET checkout_id=$1,sealed_url=$2,checkout_expires=$3
                 WHERE id=$4 AND workspace_id=$5",
    )
    .bind(link.id)
    .bind(sealed)
    .bind(link.expires)
    .bind(id)
    .bind(workspace)
    .execute(&state.db)
    .await?;
    Ok(Json(json!({"url":link.url})))
}

pub(super) async fn portal(
    State(state): State<AppState>,
    actor: Actor,
) -> Result<Json<Value>, Error> {
    actor.session_only()?;
    actor.require(&["owner"])?;
    let credentials = Config::required()?.stripe.ok_or_else(unavailable)?;
    let customer = card_account(&mut *state.db.acquire().await?, actor.workspace_id)
        .await?
        .ok_or_else(|| Error::not_found("No card account is linked to this workspace."))?;
    let data = response(
        state
            .http
            .post(format!("{STRIPE}/billing_portal/sessions"))
            .bearer_auth(credentials.api_key)
            .form(&[
                ("customer", customer),
                ("return_url", format!("{}/app#billing", state.site_url)),
            ]),
    )
    .await?;
    Ok(Json(json!({"url":redirect(&data["url"])?})))
}

#[cfg(test)]
mod tests;
