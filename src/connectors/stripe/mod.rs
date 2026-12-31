mod payment;

use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use super::{identifier as id, malformed};
use crate::{
    Error,
    ledger::{self, Dispute, Event, Refund, Sale},
};
use payment::{amount_in_minor_units, payment, reference};

pub(super) async fn apply(
    db: &mut PgConnection,
    workspace: Uuid,
    event: &Value,
) -> Result<(), Error> {
    let object = &event["data"]["object"];
    let kind = event["type"].as_str().ok_or_else(malformed)?;
    match kind {
        "invoice_payment.paid" => {
            let Some(reference) = reference(&object["payment"]) else {
                return Ok(());
            };
            let order = id(&object["invoice"]).ok_or_else(malformed)?;
            link(db, workspace, reference, order).await?;
            reconcile(db, workspace, order).await
        }
        "charge.refunded" | "charge.dispute.created" | "charge.dispute.closed" => {
            reversal(db, workspace, kind, object).await
        }
        _ => {
            let Some(mut payment) = payment(object, kind)? else {
                return Ok(());
            };
            if let Some(subscription) = payment.subscription {
                referral(db, workspace, &subscription, &mut payment.sale).await?;
            }
            if payment.sale.amount == 0 {
                return Ok(());
            }
            let order = payment.sale.order_id.clone();
            for reference in payment.references {
                link(db, workspace, &reference, &order).await?;
            }
            ledger::record(db, workspace, Event::Sale(payment.sale)).await?;
            reconcile(db, workspace, &order).await
        }
    }
}

async fn referral(
    db: &mut PgConnection,
    workspace: Uuid,
    subscription: &str,
    sale: &mut Sale,
) -> Result<(), Error> {
    if sale.click_id.is_some() || sale.code.is_some() || sale.coupon.is_some() {
        sqlx::query(
            "INSERT INTO stripe_referrals (workspace_id,subscription_id,click_id,code,coupon)
             VALUES ($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING",
        )
        .bind(workspace)
        .bind(subscription)
        .bind(sale.click_id)
        .bind(&sale.code)
        .bind(&sale.coupon)
        .execute(&mut *db)
        .await?;
    } else if let Some((click, code, coupon)) = sqlx::query_as(
        "SELECT click_id,code,coupon FROM stripe_referrals WHERE workspace_id = $1 AND subscription_id = $2",
    )
    .bind(workspace)
    .bind(subscription)
    .fetch_optional(db)
    .await? {
        sale.click_id = click;
        sale.code = code;
        sale.coupon = coupon;
    }
    Ok(())
}

async fn link(
    db: &mut PgConnection,
    workspace: Uuid,
    reference: &str,
    order: &str,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO stripe_payments (workspace_id,reference,order_id) VALUES ($1,$2,$3)
         ON CONFLICT (workspace_id,reference) DO UPDATE SET order_id = EXCLUDED.order_id
         WHERE stripe_payments.order_id IS NULL",
    )
    .bind(workspace)
    .bind(reference)
    .bind(order)
    .execute(db)
    .await?;
    Ok(())
}

async fn reversal(
    db: &mut PgConnection,
    workspace: Uuid,
    kind: &str,
    object: &Value,
) -> Result<(), Error> {
    let refund = kind == "charge.refunded";
    let reference = reference(object)
        .or_else(|| refund.then(|| id(object)).flatten())
        .ok_or_else(malformed)?;
    let amount = amount_in_minor_units(object, if refund { "amount_refunded" } else { "amount" })?;
    if amount == 0 {
        return Err(malformed());
    }
    let order: Option<String> = sqlx::query_scalar(
        "INSERT INTO stripe_payments (workspace_id,reference,order_id,refunded) VALUES ($1,$2,$3,$4)
         ON CONFLICT (workspace_id,reference) DO UPDATE
         SET refunded = GREATEST(stripe_payments.refunded, EXCLUDED.refunded),
             order_id = COALESCE(stripe_payments.order_id, EXCLUDED.order_id)
         RETURNING order_id",
    )
    .bind(workspace)
    .bind(reference)
    .bind(id(&object["invoice"]))
    .bind(if refund { amount } else { 0 })
    .fetch_one(&mut *db)
    .await?;
    if !refund {
        let status = match (kind, object["status"].as_str()) {
            ("charge.dispute.closed", Some("lost")) => "lost",
            ("charge.dispute.closed", Some("won" | "warning_closed" | "prevented")) => "won",
            ("charge.dispute.closed", _) => return Err(malformed()),
            _ => "open",
        };
        sqlx::query(
            "INSERT INTO stripe_disputes (workspace_id,dispute_id,reference,status,amount)
             VALUES ($1,$2,$3,$4,$5)
             ON CONFLICT (workspace_id,dispute_id) DO UPDATE SET status = EXCLUDED.status
             WHERE stripe_disputes.status = 'open'",
        )
        .bind(workspace)
        .bind(id(object).ok_or_else(malformed)?)
        .bind(reference)
        .bind(status)
        .bind(amount)
        .execute(&mut *db)
        .await?;
    }
    if let Some(order) = order {
        reconcile(db, workspace, &order).await?;
    }
    Ok(())
}

async fn reconcile(db: &mut PgConnection, workspace: Uuid, order: &str) -> Result<(), Error> {
    // Sum payment refunds separately so two disputes never count a refund twice.
    let (refunded, status): (i64, Option<String>) = sqlx::query_as(
        "WITH payments AS (
            SELECT workspace_id,reference,refunded FROM stripe_payments
            WHERE workspace_id = $1 AND order_id = $2
         )
         SELECT (COALESCE((SELECT SUM(refunded) FROM payments),0) +
                 COALESCE(SUM(d.amount) FILTER (WHERE d.status = 'lost'),0))::bigint,
                CASE WHEN bool_or(d.status = 'open') THEN 'open'
                     WHEN bool_or(d.status = 'lost') THEN 'lost'
                     WHEN bool_or(d.status = 'won') THEN 'won' END
         FROM payments JOIN stripe_disputes d USING (workspace_id,reference)",
    )
    .bind(workspace)
    .bind(order)
    .fetch_one(&mut *db)
    .await?;
    let dispute = match status.as_deref() {
        Some("open") => Some(Dispute::Open),
        Some("lost") => Some(Dispute::Lost),
        Some("won") => Some(Dispute::Won),
        _ if refunded == 0 => return Ok(()),
        _ => None,
    };
    ledger::record(
        db,
        workspace,
        Event::Refund(Refund {
            provider: "stripe".into(),
            order_id: order.into(),
            refunded: Some(refunded),
            dispute,
        }),
    )
    .await?;
    Ok(())
}
