use super::{
    Dispute, FINANCE, Refund, Sale,
    attribution::{self, Rules},
    check_id, lock,
};
use crate::{Actor, AppState, Error};
use axum::{
    Json,
    extract::{Path, State},
};
use chrono::{DateTime, Months, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

// Use the original amounts for each cumulative refund so small partial refunds never drift.
fn prorate(amount: i64, numerator: i64, denominator: i64) -> i64 {
    let divisor = i128::from(denominator);
    ((i128::from(amount) * i128::from(numerator) + divisor / 2) / divisor) as i64
}

fn award(
    rules: &Rules,
    amount: i64,
    first_sale: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> (i64, &'static str) {
    if rules.self_referral {
        return (0, "self_referral");
    }
    if amount < rules.min_order {
        return (0, "below_minimum");
    }
    if let (Some(start), Some(months)) = (first_sale, rules.recurrence_months)
        && (months == 0
            || start
                .checked_add_months(Months::new(months as u32))
                .is_none_or(|end| now >= end))
    {
        return (0, "recurrence_ended");
    }
    if rules.flat_amount > 0 {
        return (rules.flat_amount, "flat");
    }
    let commission = prorate(amount, i64::from(rules.commission_bps), 10000);
    (
        commission,
        if commission == 0 {
            "zero_commission"
        } else if rules.tier_sales.is_some() {
            "tier"
        } else {
            "percentage"
        },
    )
}

pub(super) async fn sale(
    tx: &mut PgConnection,
    workspace: Uuid,
    sale: Sale,
    actor: Option<&Actor>,
) -> Result<Value, Error> {
    check_id(&sale.order_id)?;
    if sale.amount <= 0 {
        return Err(Error::bad(
            "Enter a positive sale amount in minor currency units.",
        ));
    }
    let currency = sale.currency.to_ascii_uppercase();
    if let Some((id,amount,unit)) = sqlx::query_as::<_,(Uuid,i64,String)>(
        "SELECT id,amount,currency FROM conversions WHERE workspace_id=$1 AND provider=$2 AND order_id=$3"
    ).bind(workspace).bind(&sale.provider).bind(&sale.order_id).fetch_optional(&mut *tx).await? {
        if amount!=sale.amount || unit!=currency {
            return Err(Error::conflict("A different sale has this order ID. Check the order and currency."));
        }
        return Ok(json!({"status":"duplicate","id":id}));
    }
    let Some(mut decision) = attribution::resolve(tx, workspace, (&sale).into()).await? else {
        return Ok(json!({"status":"unattributed"}));
    };
    if currency != decision.rules.currency {
        if actor.is_none() {
            return Ok(json!({"status":"currency_mismatch"}));
        }
        return Err(Error::bad("Use the currency set for this program."));
    }
    decision.bind(tx, workspace, &sale.provider, false).await?;
    let rules = &decision.rules;
    let now = sqlx::query_scalar::<_, DateTime<Utc>>("SELECT now()")
        .fetch_one(&mut *tx)
        .await?;
    let (commission, reason) = award(rules, sale.amount, decision.first_sale_at, now);
    decision.evidence["reason"] = json!(reason);
    let review = if commission > 0 {
        "pending"
    } else {
        "rejected"
    };
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO conversions(id,workspace_id,program_id,partner_id,click_id,customer_id,
             provider,order_id,amount,currency,original_commission,review,attribution,hold_until)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,now()+make_interval(days=>$14))",
    )
    .bind(id)
    .bind(workspace)
    .bind(rules.program_id)
    .bind(rules.partner_id)
    .bind(decision.click_id)
    .bind(decision.customer_id)
    .bind(sale.provider)
    .bind(sale.order_id)
    .bind(sale.amount)
    .bind(currency)
    .bind(commission)
    .bind(review)
    .bind(decision.evidence)
    .bind(rules.hold_days)
    .execute(&mut *tx)
    .await?;
    if let Some(customer) = decision.customer_id
        && decision.first_sale_at.is_none()
        && !rules.self_referral
    {
        sqlx::query("UPDATE customers SET first_sale_at=now() WHERE workspace_id=$1 AND id=$2")
            .bind(workspace)
            .bind(customer)
            .execute(&mut *tx)
            .await?;
    }
    entry(tx, workspace, id, actor, "accrue", commission).await?;
    Ok(json!({"status":"recorded","id":id,"commission":commission,"reason":reason}))
}

async fn entry(
    tx: &mut PgConnection,
    workspace: Uuid,
    id: Uuid,
    actor: Option<&Actor>,
    action: &str,
    delta: i64,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO ledger_entries(id,workspace_id,partner_id,conversion_id,actor_id,action,delta)
         SELECT $1,workspace_id,partner_id,id,$4,$5,$6 FROM conversions WHERE workspace_id=$2 AND id=$3"
    ).bind(Uuid::now_v7()).bind(workspace).bind(id).bind(actor.map(|a| a.user_id)).bind(action).bind(delta)
        .execute(&mut *tx).await?;
    if let Some(actor) = actor {
        crate::audit(tx, actor, &format!("commission.{action}"), id).await?;
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Original {
    id: Uuid,
    amount: i64,
    refunded: i64,
    dispute: Option<String>,
    review: String,
    original_commission: i64,
    commission: i64,
}

pub(super) async fn refund(
    tx: &mut PgConnection,
    workspace: Uuid,
    refund: Refund,
    actor: Option<&Actor>,
) -> Result<Value, Error> {
    let Some(order) = sqlx::query_as::<_, Original>(
        "SELECT id,amount,refunded,dispute,review,original_commission,commission
         FROM ledger_commissions WHERE workspace_id=$1 AND provider=$2 AND order_id=$3",
    )
    .bind(workspace)
    .bind(refund.provider)
    .bind(refund.order_id)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(json!({"status":"missing"}));
    };
    let requested = refund.refunded.unwrap_or(order.amount);
    if requested < 0 || (actor.is_some() && requested > order.amount) {
        return Err(Error::bad(
            "Enter a refund total from zero to the original sale amount.",
        ));
    }
    if actor.is_some() && requested < order.refunded {
        return Err(Error::conflict(
            "The refund total has increased. Reload the sale and check the amount.",
        ));
    }
    let total = requested.clamp(order.refunded, order.amount);
    let state = refund
        .dispute
        .map(|d| match d {
            Dispute::Open => "open",
            Dispute::Won => "won",
            Dispute::Lost => "lost",
        })
        .or(order.dispute.as_deref());
    let changed = state != order.dispute.as_deref();
    if total == order.refunded && !changed {
        return Ok(json!({"status":"duplicate","id":order.id}));
    }
    let remaining = if order.review == "rejected" {
        0
    } else {
        prorate(
            order.original_commission,
            order.amount - total,
            order.amount,
        )
    };
    sqlx::query("UPDATE conversions SET refunded=$3,dispute=$4 WHERE workspace_id=$1 AND id=$2")
        .bind(workspace)
        .bind(order.id)
        .bind(total)
        .bind(state)
        .execute(&mut *tx)
        .await?;
    let action = if changed {
        state.unwrap_or("refund")
    } else {
        "refund"
    };
    entry(
        tx,
        workspace,
        order.id,
        actor,
        action,
        remaining - order.commission,
    )
    .await?;
    Ok(json!({"status":"recorded","id":order.id,"refunded":total,"commission":remaining}))
}

pub(super) async fn manual_sale(
    State(state): State<AppState>,
    actor: Actor,
    Json(mut input): Json<Sale>,
) -> Result<Json<Value>, Error> {
    actor.require(FINANCE)?;
    input.provider = "manual".to_owned();
    let mut tx = state.db.begin().await?;
    lock(&mut tx, actor.workspace_id).await?;
    crate::billing::require_tracking(&mut tx, actor.workspace_id).await?;
    let result = sale(&mut tx, actor.workspace_id, input, Some(&actor)).await?;
    if result["status"] == "unattributed" {
        return Err(Error::bad(
            "Use an active referral code, coupon, click or customer from this workspace.",
        ));
    }
    tx.commit().await?;
    Ok(Json(result))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ManualRefund {
    refunded: i64,
}

pub(super) async fn manual_refund(
    State(state): State<AppState>,
    actor: Actor,
    Path(id): Path<Uuid>,
    Json(input): Json<ManualRefund>,
) -> Result<Json<Value>, Error> {
    actor.require(FINANCE)?;
    let mut tx = state.db.begin().await?;
    lock(&mut tx, actor.workspace_id).await?;
    let (provider, order_id) = sqlx::query_as::<_, (String, String)>(
        "SELECT provider,order_id FROM conversions WHERE workspace_id=$1 AND id=$2",
    )
    .bind(actor.workspace_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| Error::not_found("Select a sale from this workspace."))?;
    if provider != "manual" {
        return Err(Error::bad(
            "Issue the refund through the payment provider. Its webhook updates the commission.",
        ));
    }
    let event = Refund {
        provider,
        order_id,
        refunded: Some(input.refunded),
        dispute: None,
    };
    let result = refund(&mut tx, actor.workspace_id, event, Some(&actor)).await?;
    tx.commit().await?;
    Ok(Json(result))
}

pub(super) async fn review(
    State(state): State<AppState>,
    actor: Actor,
    Path((id, action)): Path<(Uuid, String)>,
) -> Result<Json<Value>, Error> {
    actor.require(FINANCE)?;
    let requested = match action.as_str() {
        "approve" => "approved",
        "reject" => "rejected",
        _ => return Err(Error::bad("Choose approve or reject.")),
    };
    let mut tx = state.db.begin().await?;
    lock(&mut tx, actor.workspace_id).await?;
    let (status, amount, dispute) = sqlx::query_as::<_, (String, i64, Option<String>)>(
        "SELECT status,commission,dispute FROM ledger_commissions WHERE workspace_id=$1 AND id=$2",
    )
    .bind(actor.workspace_id)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| Error::not_found("Select a commission from this workspace."))?;
    if status != requested {
        if status != "pending" || dispute.as_deref() == Some("open") {
            return Err(Error::conflict(
                "Select a pending commission without an open dispute.",
            ));
        }
        sqlx::query("UPDATE conversions SET review=$3 WHERE workspace_id=$1 AND id=$2")
            .bind(actor.workspace_id)
            .bind(id)
            .bind(requested)
            .execute(&mut *tx)
            .await?;
        let delta = if action == "reject" { -amount } else { 0 };
        entry(
            &mut tx,
            actor.workspace_id,
            id,
            Some(&actor),
            &action,
            delta,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(json!({"id":id,"status":requested})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_once_in_minor_units_without_multiplication_overflow() {
        assert_eq!(prorate(101, 5000, 10000), 51);
        assert_eq!(prorate(i64::MAX, 10000, 10000), i64::MAX);
        assert_eq!(prorate(i64::MAX, i64::MAX, i64::MAX), i64::MAX);
        assert_eq!(prorate(1, 0, i64::MAX), 0);
    }

    #[test]
    fn recurrence_uses_calendar_months_and_first_charge_only() {
        let mut rules = Rules {
            program_id: Uuid::now_v7(),
            partner_id: Uuid::now_v7(),
            currency: "USD".to_string(),
            commission_bps: 2000,
            qualifying_sales: None,
            tier_sales: None,
            flat_amount: 0,
            min_order: 500,
            hold_days: 0,
            recurrence_months: Some(1),
            self_referral: false,
            sub_id: None,
        };
        let start = "2024-01-31T18:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let end = "2024-02-29T18:00:00Z".parse::<DateTime<Utc>>().unwrap();
        assert_eq!(award(&rules, 500, Some(start), end).1, "recurrence_ended");
        assert_eq!(
            award(&rules, 500, Some(start), end - chrono::Duration::seconds(1)).0,
            100
        );
        rules.recurrence_months = Some(0);
        assert_eq!(award(&rules, 500, None, start).0, 100);
        assert_eq!(award(&rules, 500, Some(start), start).0, 0);
        rules.recurrence_months = None;
        rules.flat_amount = 75;
        assert_eq!(award(&rules, 500, Some(start), end).0, 75);
        assert_eq!(award(&rules, 499, None, start).1, "below_minimum");
        rules.self_referral = true;
        assert_eq!(award(&rules, 500, None, start).1, "self_referral");
    }
}
