use super::{Order, Receipt, close, identifier, invalid, order, refund, settle};
use crate::Error;
use chrono::{DateTime, Duration, Utc};
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

fn reference(data: &Value) -> Option<Uuid> {
    data.as_str()?.parse().ok()
}

fn invoice_subscription(invoice: &Value) -> Option<(Uuid, &str)> {
    let parent = &invoice["parent"]["subscription_details"];
    let id = reference(&parent["metadata"]["refercent_order_id"]).or_else(|| {
        reference(&invoice["subscription_details"]["metadata"]["refercent_order_id"])
    })?;
    let subscription =
        identifier(&parent["subscription"]).or_else(|| identifier(&invoice["subscription"]))?;
    Some((id, subscription))
}

fn paid_period(invoice: &Value, order: &Order) -> Result<(DateTime<Utc>, DateTime<Utc>), Error> {
    if invoice["currency"] != "usd"
        || invoice["status"] != "paid"
        || invoice["amount_paid"].as_i64() != Some(order.amount)
        || invoice["amount_remaining"].as_i64() != Some(0)
    {
        return Err(invalid());
    }
    let price = order.stripe_price.as_deref().ok_or_else(invalid)?;
    let line = invoice["lines"]["data"]
        .as_array()
        .and_then(|lines| {
            lines.iter().find(|line| {
                identifier(&line["pricing"]["price_details"]["price"])
                    .or_else(|| identifier(&line["price"]))
                    == Some(price)
                    && line["quantity"].as_i64() == Some(1)
                    && line["amount"].as_i64() == Some(order.amount)
            })
        })
        .ok_or_else(invalid)?;
    let period = &line["period"];
    let read = |value: &Value| {
        value
            .as_i64()
            .and_then(|n| DateTime::from_timestamp(n, 0))
            .ok_or_else(invalid)
    };
    let start = read(&period["start"])?;
    let end = read(&period["end"])?;
    if end <= start || end - start > Duration::days(367) {
        return Err(invalid());
    }
    Ok((start, end))
}

async fn bind(
    db: &mut PgConnection,
    id: Uuid,
    data: &Value,
    subscription: &str,
    canceled: bool,
) -> Result<(), Error> {
    let customer = identifier(&data["customer"]).ok_or_else(invalid)?;
    let result = sqlx::query(
        "UPDATE billing_orders SET stripe_customer=$1, stripe_subscription=$2,
         canceled_at=CASE WHEN $3 THEN COALESCE(canceled_at,now()) ELSE canceled_at END
         WHERE id=$4 AND (stripe_customer IS NULL OR stripe_customer=$1)
         AND (stripe_subscription IS NULL OR stripe_subscription=$2)",
    )
    .bind(customer)
    .bind(subscription)
    .bind(canceled)
    .bind(id)
    .execute(db)
    .await?;
    if result.rows_affected() != 1 {
        return Err(invalid());
    }
    Ok(())
}

async fn paid(db: &mut PgConnection, invoice: &Value) -> Result<(), Error> {
    let Some((id, subscription)) = invoice_subscription(invoice) else {
        return Ok(());
    };
    let order = order(db, id, "stripe").await?;
    let (start, end) = paid_period(invoice, &order)?;
    bind(db, id, invoice, subscription, false).await?;
    let payment = identifier(&invoice["payment_intent"])
        .or_else(|| identifier(&invoice["payments"]["data"][0]["payment"]["payment_intent"]))
        .or_else(|| identifier(&invoice["charge"]));
    settle(
        db,
        &order,
        Receipt {
            provider: "stripe",
            invoice: identifier(invoice).ok_or_else(invalid)?,
            payment,
            start,
            end,
        },
    )
    .await
}

async fn match_payment(db: &mut PgConnection, data: &Value) -> Result<(), Error> {
    let Some(payment) = identifier(&data["payment"]["payment_intent"])
        .or_else(|| identifier(&data["payment"]["charge"]))
    else {
        return Ok(());
    };
    let invoice = identifier(&data["invoice"]).ok_or_else(invalid)?;
    sqlx::query(
        "INSERT INTO billing_card_payments (id,invoice_id,payment_id) VALUES ($1,$2,$3)
         ON CONFLICT (payment_id) DO NOTHING",
    )
    .bind(Uuid::now_v7())
    .bind(invoice)
    .bind(payment)
    .execute(db)
    .await?;
    Ok(())
}

pub(super) async fn apply(db: &mut PgConnection, event: &Value) -> Result<(), Error> {
    let data = &event["data"]["object"];
    match event["type"].as_str().ok_or_else(invalid)? {
        "invoice.paid" => paid(db, data).await?,
        "invoice_payment.paid" => match_payment(db, data).await?,
        "charge.refunded" => {
            let amount = data["amount_refunded"]
                .as_i64()
                .filter(|n| *n > 0)
                .ok_or_else(invalid)?;
            let payment = identifier(&data["payment_intent"])
                .or_else(|| identifier(data))
                .ok_or_else(invalid)?;
            refund(db, "stripe", payment, amount).await?;
        }
        "customer.subscription.deleted" => {
            if let Some(id) = reference(&data["metadata"]["refercent_order_id"]) {
                order(db, id, "stripe").await?;
                bind(db, id, data, identifier(data).ok_or_else(invalid)?, true).await?;
                close(db, id).await?;
            }
        }
        kind @ ("checkout.session.completed" | "checkout.session.expired") => {
            if let Some(id) = reference(&data["client_reference_id"]) {
                let order = order(db, id, "stripe").await?;
                if identifier(data) != Some(&order.checkout_id) {
                    return Err(invalid());
                }
                if kind == "checkout.session.completed" {
                    let subscription = identifier(&data["subscription"]).ok_or_else(invalid)?;
                    bind(db, id, data, subscription, false).await?;
                }
                close(db, id).await?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn handles_both_invoice_shapes_without_using_checkout_as_a_grant() {
        let order = Order {
            id: Uuid::now_v7(),
            checkout_id: "cs_1".into(),
            plan: "a".into(),
            amount: 1234,
            max_programs: 1,
            days: 30,
            stripe_price: Some("price_a".into()),
        };
        let mut invoice = json!({
            "currency":"usd", "amount_paid":1234, "amount_remaining":0, "status":"paid",
            "parent":{"subscription_details":{"subscription":"sub_1","metadata":{"refercent_order_id":order.id}}},
            "lines":{"data":[{"pricing":{"price_details":{"price":"price_a"}},"quantity":1,"amount":1234,
                "period":{"start":10,"end":2592010}}]}
        });
        assert_eq!(invoice_subscription(&invoice), Some((order.id, "sub_1")));
        assert!(paid_period(&invoice, &order).is_ok());
        invoice["subscription_details"] = invoice["parent"]["subscription_details"].take();
        invoice["subscription"] = json!("sub_1");
        invoice["lines"]["data"][0]["pricing"] = Value::Null;
        invoice["lines"]["data"][0]["price"] = json!({"id":"price_a"});
        assert_eq!(invoice_subscription(&invoice), Some((order.id, "sub_1")));
        assert!(paid_period(&invoice, &order).is_ok());
        invoice["lines"]["data"][0]["period"]["end"] = json!(1);
        assert!(paid_period(&invoice, &order).is_err());
        invoice["lines"]["data"][0]["period"]["end"] = json!(2592010);
        invoice["lines"]["data"][0]["price"]["id"] = json!("price_other");
        assert!(paid_period(&invoice, &order).is_err());
    }
}
