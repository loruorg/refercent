use axum::{Json, extract::State};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::{
    Actor, AppState, Error, billing,
    ledger::{self, Event, Refund, Sale},
};

use super::malformed;

#[derive(Deserialize, sqlx::FromRow, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Order {
    order_id: String,
    amount: i64,
    currency: String,
    click_id: Option<Uuid>,
    code: Option<String>,
    coupon: Option<String>,
    customer_id: Option<String>,
    email: Option<String>,
}

pub(super) async fn register(
    State(state): State<AppState>,
    actor: Actor,
    Json(mut order): Json<Order>,
) -> Result<Json<Value>, Error> {
    actor.require(&["owner", "admin"])?;
    billing::require_tracking(&mut *state.db.acquire().await?, actor.workspace_id).await?;
    order.currency.make_ascii_uppercase();
    let valid = |text: &str, max: usize| {
        !text.trim().is_empty() && text.len() <= max && !text.chars().any(char::is_control)
    };
    if !valid(&order.order_id, 255)
        || order.amount <= 0
        || order.currency.len() != 3
        || !order.currency.bytes().all(|c| c.is_ascii_uppercase())
        || order
            .customer_id
            .as_deref()
            .is_some_and(|id| !valid(id, 255))
        || order
            .email
            .as_deref()
            .is_some_and(|email| !valid(email, 320) || !email.contains('@'))
        || [&order.code, &order.coupon]
            .into_iter()
            .flatten()
            .any(|value| !valid(value, 128))
    {
        return Err(Error::bad(
            "Check the order ID, amount, currency and referral fields.",
        ));
    }
    let result = sqlx::query(
        "INSERT INTO turmite_orders
         (workspace_id,order_id,amount,currency,click_id,code,coupon,customer_id,email)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)
         ON CONFLICT (workspace_id,order_id) DO NOTHING",
    )
    .bind(actor.workspace_id)
    .bind(&order.order_id)
    .bind(order.amount)
    .bind(&order.currency)
    .bind(order.click_id)
    .bind(&order.code)
    .bind(&order.coupon)
    .bind(&order.customer_id)
    .bind(&order.email)
    .execute(&state.db)
    .await?;
    if result.rows_affected() == 0 {
        let existing = sqlx::query_as::<_, Order>(
            "SELECT order_id,amount,currency,click_id,code,coupon,customer_id,email
             FROM turmite_orders WHERE workspace_id = $1 AND order_id = $2",
        )
        .bind(actor.workspace_id)
        .bind(&order.order_id)
        .fetch_one(&state.db)
        .await?;
        if existing != order {
            return Err(Error::conflict(
                "This order ID is in use. Send the original order or use a new ID.",
            ));
        }
    }
    Ok(Json(json!({"order_id": order.order_id})))
}

// Keep the original JSON decimal digits, including amounts in scientific notation.
pub(crate) fn minor_units(value: &Value, currency: &str) -> Option<i64> {
    convert(value, currency, true)
}

fn convert(value: &Value, currency: &str, exact: bool) -> Option<i64> {
    let places: i32 = match currency.to_ascii_uppercase().as_str() {
        "BIF" | "CLP" | "DJF" | "GNF" | "ISK" | "JPY" | "KMF" | "KRW" | "PYG" | "RWF" | "UGX"
        | "VND" | "VUV" | "XAF" | "XOF" | "XPF" => 0,
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        "CLF" | "UYW" => 4,
        _ => 2,
    };
    let raw = value.as_number()?.to_string();
    let (digits, exp) = match raw.split_once(['e', 'E']) {
        Some((digits, exp)) => (digits, exp.parse::<i32>().ok()?),
        None => (raw.as_str(), 0),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.starts_with('-') {
        return None;
    }
    let shift = places
        .checked_add(exp)?
        .checked_sub(i32::try_from(fraction.len()).ok()?)?;
    let amount = format!("{whole}{fraction}").parse::<u128>().ok()?;
    let factor = 10u128.checked_pow(shift.unsigned_abs())?;
    let minor = if shift >= 0 {
        amount.checked_mul(factor)?
    } else {
        if exact && !amount.is_multiple_of(factor) {
            return None;
        }
        amount / factor
    };
    i64::try_from(minor).ok()
}

fn payment(event: &Value) -> Result<Option<&Value>, Error> {
    let data = match event.get("event") {
        None => event,
        Some(kind) => {
            let Some(status) = kind.as_str().and_then(|s| s.strip_prefix("payment.")) else {
                return Ok(None);
            };
            if event["data"]["payment_status"] != status {
                return Err(malformed());
            }
            &event["data"]
        }
    };
    Ok(match data["payment_status"].as_str() {
        Some("finished" | "refunded") => Some(data),
        _ => None,
    })
}

pub(super) async fn apply(
    db: &mut PgConnection,
    workspace: Uuid,
    event: &Value,
) -> Result<(), Error> {
    let Some(data) = payment(event)? else {
        return Ok(());
    };
    let Some(order_id) = data["order_id"].as_str() else {
        return Ok(());
    };
    let payment_id = data["payment_id"]
        .as_i64()
        .filter(|id| *id > 0)
        .ok_or_else(malformed)?;
    let Some(order) = sqlx::query_as::<_, Order>(
        "SELECT order_id,amount,currency,click_id,code,coupon,customer_id,email
         FROM turmite_orders WHERE workspace_id = $1 AND order_id = $2 FOR UPDATE",
    )
    .bind(workspace)
    .bind(order_id)
    .fetch_optional(&mut *db)
    .await?
    else {
        // A project endpoint also sends orders outside the referral program.
        return Ok(());
    };
    if !data["price_currency"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case(&order.currency))
        || minor_units(&data["price_amount"], &order.currency) != Some(order.amount)
    {
        return Err(Error::bad(
            "Match the Turmite invoice amount and currency to the registered order.",
        ));
    }
    let event = if data["payment_status"] == "refunded" {
        sqlx::query(
            "INSERT INTO turmite_refunds (workspace_id,order_id,payment_id)
             VALUES ($1,$2,$3) ON CONFLICT DO NOTHING",
        )
        .bind(workspace)
        .bind(order_id)
        .bind(payment_id)
        .execute(&mut *db)
        .await?;
        let settled = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM turmite_orders
             WHERE workspace_id = $1 AND order_id = $2 AND payment_id = $3)",
        )
        .bind(workspace)
        .bind(order_id)
        .bind(payment_id)
        .fetch_one(&mut *db)
        .await?;
        if !settled {
            return Ok(());
        }
        Event::Refund(Refund {
            provider: "turmite".into(),
            order_id: order.order_id,
            refunded: None,
            dispute: None,
        })
    } else {
        let amount = convert(&data["actually_paid_at_fiat"], &order.currency, false)
            .filter(|v| *v > 0)
            .ok_or_else(malformed)?
            .min(order.amount);
        let settled = sqlx::query(
            "UPDATE turmite_orders SET payment_id = $3
             WHERE workspace_id = $1 AND order_id = $2 AND payment_id IS NULL
             AND NOT EXISTS (SELECT 1 FROM turmite_refunds
                WHERE workspace_id = $1 AND order_id = $2 AND payment_id = $3)",
        )
        .bind(workspace)
        .bind(order_id)
        .bind(payment_id)
        .execute(&mut *db)
        .await?;
        if settled.rows_affected() == 0 {
            return Ok(());
        }
        Event::Sale(Sale {
            provider: "turmite".into(),
            order_id: order.order_id,
            amount,
            currency: order.currency,
            customer_id: order.customer_id,
            email: order.email,
            click_id: order.click_id,
            code: order.code,
            coupon: order.coupon,
        })
    };
    ledger::record(db, workspace, event).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fiat_conversion_has_no_binary_rounding() {
        let units = |s: &str, code| minor_units(&serde_json::from_str(s).unwrap(), code);
        assert_eq!(units("1.15", "USD"), Some(115));
        assert_eq!(units("1.2300", "usd"), Some(123));
        assert_eq!(units("1200", "JPY"), Some(1200));
        assert_eq!(units("1.234", "KWD"), Some(1234));
        assert_eq!(units("1.01e2", "USD"), Some(10100));
        assert_eq!(units("90071992547409.93", "USD"), Some(9007199254740993));
        assert_eq!(units("1.001", "USD"), None);
        assert_eq!(units("-0.5", "USD"), None);
        assert_eq!(units("1e30", "USD"), None);
        assert_eq!(
            convert(&serde_json::from_str("1.456").unwrap(), "USD", false),
            Some(145)
        );
    }

    #[test]
    fn only_final_payments_and_refunds_are_actionable() {
        let ipn = json!({"payment_status":"finished"});
        let envelope = json!({"event":"payment.finished", "data":ipn});
        assert_eq!(payment(&ipn).unwrap(), Some(&ipn));
        assert_eq!(payment(&envelope).unwrap(), Some(&ipn));
        assert!(
            payment(&json!({"payment_status":"confirming"}))
                .unwrap()
                .is_none()
        );
        assert!(
            payment(&json!({"payment_status":"refunded"}))
                .unwrap()
                .is_some()
        );
        assert!(
            payment(&json!({"event":"payment.finished","data":{"payment_status":"waiting"}}))
                .is_err()
        );
        assert!(payment(&json!({"event":"payout.sent"})).unwrap().is_none());
    }
}
