use super::{Order, Receipt, invalid, order, refund, settle};
use crate::{Error, connectors::minor_units};
use chrono::{Duration, Utc};
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

fn number(value: &Value) -> Result<String, Error> {
    value
        .as_i64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|n| *n > 0)
        .map(|n| n.to_string())
        .ok_or_else(invalid)
}

fn verify(payment: &Value, order: &Order) -> Result<(), Error> {
    if number(&payment["invoice_id"])? != order.checkout_id
        || !payment["price_currency"]
            .as_str()
            .is_some_and(|v| v.eq_ignore_ascii_case("usd"))
        || minor_units(&payment["price_amount"], "usd") != Some(order.amount)
    {
        return Err(invalid());
    }
    Ok(())
}

pub(super) async fn apply(db: &mut PgConnection, event: &Value) -> Result<(), Error> {
    let data = match event.get("event") {
        None => event,
        Some(kind) => {
            let Some(status) = kind.as_str().and_then(|kind| kind.strip_prefix("payment.")) else {
                return Ok(());
            };
            if event["data"]["payment_status"] != status {
                return Err(invalid());
            }
            &event["data"]
        }
    };
    let refunded = match data["payment_status"].as_str() {
        Some("finished") => false,
        Some("refunded") => true,
        _ => return Ok(()),
    };
    let id = data["order_id"]
        .as_str()
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(invalid)?;
    let order = order(db, id, "turmite").await?;
    verify(data, &order)?;
    let payment = number(&data["payment_id"])?;
    if refunded {
        return refund(db, "turmite", &payment, order.amount).await;
    }
    // A delayed finish for a refunded coin must not claim the invoice's only receipt.
    let reversed = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM billing_refunds WHERE provider='turmite' AND payment_id=$1)",
    )
    .bind(&payment)
    .fetch_one(&mut *db)
    .await?;
    if reversed {
        return Ok(());
    }
    let start = Utc::now();
    settle(
        db,
        &order,
        Receipt {
            provider: "turmite",
            invoice: &order.checkout_id,
            payment: Some(&payment),
            start,
            end: start + Duration::days(i64::from(order.days)),
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_expected_invoice_currency_and_exact_amount_match() {
        let order = Order {
            id: Uuid::now_v7(),
            checkout_id: "42".into(),
            plan: "example".into(),
            amount: 1234,
            days: 30,
            max_programs: 1,
            stripe_price: None,
        };
        let mut payment: Value = serde_json::from_str(
            r#"{"invoice_id":42,"price_currency":"usd","price_amount":12.34}"#,
        )
        .unwrap();
        assert!(verify(&payment, &order).is_ok());
        payment["invoice_id"] = json!(45);
        assert!(verify(&payment, &order).is_err());
        payment["invoice_id"] = json!("42");
        payment["price_currency"] = json!("eur");
        assert!(verify(&payment, &order).is_err());
        payment["price_currency"] = json!("USD");
        payment["price_amount"] = serde_json::from_str("12.345").unwrap();
        assert!(verify(&payment, &order).is_err());
    }
}
