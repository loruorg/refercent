use super::{FINANCE, check_id, lock, reports::Filter};
use crate::{Actor, AppState, Error};
use axum::{
    Json,
    extract::{Query, State},
    http::header,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Settlement {
    partner_id: Uuid,
    amount: i64,
    reference: String,
}

pub(super) async fn settle(
    State(state): State<AppState>,
    actor: Actor,
    Json(input): Json<Settlement>,
) -> Result<Json<Value>, Error> {
    actor.require(FINANCE)?;
    let mut tx = state.db.begin().await?;
    let result = record_payment(&mut tx, &actor, &input).await?;
    tx.commit().await?;
    Ok(Json(result))
}

async fn record_payment(
    tx: &mut PgConnection,
    actor: &Actor,
    input: &Settlement,
) -> Result<Value, Error> {
    let workspace = actor.workspace_id;
    let partner = input.partner_id;
    let reference = input.reference.trim();
    check_id(reference)?;
    lock(tx, workspace).await?;
    if let Some((id, amount)) = sqlx::query_as::<_, (Uuid, i64)>(
        "SELECT id,amount FROM payouts WHERE workspace_id=$1 AND partner_id=$2 AND reference=$3",
    )
    .bind(workspace)
    .bind(partner)
    .bind(reference)
    .fetch_optional(&mut *tx)
    .await?
    {
        if amount != input.amount {
            return Err(Error::conflict(
                "This payment reference has a different amount. Check the transfer.",
            ));
        }
        return Ok(json!({"id":id,"amount":amount,"status":"duplicate"}));
    }
    let (program, currency, minimum, status) = sqlx::query_as::<_, (Uuid, String, i64, String)>(
        "SELECT g.id,g.currency,g.min_payout,p.status FROM partners p
         JOIN programs g ON g.id=p.program_id
         WHERE p.workspace_id=$1 AND p.id=$2 FOR SHARE OF p,g",
    )
    .bind(workspace)
    .bind(partner)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| Error::not_found("Select a partner from this workspace."))?;
    if status != "approved" {
        return Err(Error::conflict(
            "Approve this partner before recording a payout.",
        ));
    }

    let items = sqlx::query_as::<_, (Uuid, i64)>(
        "SELECT id,payable FROM ledger_commissions
         WHERE workspace_id=$1 AND partner_id=$2 AND payable<>0",
    )
    .bind(workspace)
    .bind(partner)
    .fetch_all(&mut *tx)
    .await?;
    let total: i128 = items.iter().map(|(_, amount)| i128::from(*amount)).sum();
    if total <= 0 {
        return Err(Error::conflict(
            "No amount is due. Check approvals, holds and refunds.",
        ));
    }
    if total < i128::from(minimum) {
        return Err(Error::conflict(
            "The balance is below the program minimum. Wait for more commissions.",
        ));
    }
    if total != i128::from(input.amount) {
        return Err(Error::conflict(
            "The payable amount changed. Reload the balance and check the transfer.",
        ));
    }
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO payouts(id,workspace_id,program_id,partner_id,amount,currency,reference,actor_id)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8)"
    ).bind(id).bind(workspace).bind(program).bind(partner).bind(input.amount)
        .bind(&currency).bind(reference).bind(actor.user_id).execute(&mut *tx).await?;

    // A refund after payment leaves a negative balance. Include it in this transfer once.
    let (ids, deltas): (Vec<_>, Vec<_>) = items
        .into_iter()
        .map(|(item, value)| (item, -value))
        .unzip();
    let entries = ids.iter().map(|_| Uuid::now_v7()).collect::<Vec<_>>();
    sqlx::query(
        "INSERT INTO ledger_entries(id,workspace_id,partner_id,conversion_id,payout_id,actor_id,action,delta)
         SELECT entry,$1,$2,sale,$3,$4,'payout',delta
         FROM unnest($5::uuid[],$6::uuid[],$7::bigint[]) AS items(entry,sale,delta)"
    ).bind(workspace).bind(partner).bind(id).bind(actor.user_id).bind(entries).bind(&ids)
        .bind(deltas).execute(&mut *tx).await?;
    sqlx::query(
        "UPDATE conversions SET review='paid'
         WHERE workspace_id=$1 AND partner_id=$2 AND id=ANY($3) AND review='approved'",
    )
    .bind(workspace)
    .bind(partner)
    .bind(ids)
    .execute(&mut *tx)
    .await?;
    crate::audit(tx, actor, "payout.record", id).await?;
    Ok(json!({"id":id,"amount":input.amount,"currency":currency,"status":"recorded"}))
}

#[derive(sqlx::FromRow)]
struct Recipient {
    partner_id: Uuid,
    code: String,
    payout_method: String,
    payout_address: String,
    currency: String,
    payable: i64,
}

fn csv(value: &str) -> String {
    let prefix = if value.trim_start().starts_with(['=', '+', '-', '@']) {
        "'"
    } else {
        ""
    };
    format!("\"{prefix}{}\"", value.replace('"', "\"\""))
}

fn paypal_amount(value: i64, currency: &str) -> Result<String, Error> {
    let major = value / 100;
    let minor = value % 100;
    match currency {
        "EUR" | "BRL" | "PLN" | "DKK" | "SEK" | "NOK" | "CZK" => {
            Ok(format!("\"{major},{minor:02}\""))
        }
        "USD" | "GBP" | "CAD" | "AUD" | "NZD" | "HKD" | "SGD" | "MXN" | "CHF" => {
            Ok(format!("{major}.{minor:02}"))
        }
        "JPY" => Ok(value.to_string()),
        _ => Err(Error::bad("Use the standard CSV export for this currency.")),
    }
}

pub(super) async fn export(
    State(state): State<AppState>,
    actor: Actor,
    Query(filter): Query<Filter>,
) -> Result<Response, Error> {
    actor.require(FINANCE)?;
    let paypal = match filter.format.as_deref() {
        Some("paypal") => true,
        None | Some("csv") => false,
        _ => return Err(Error::bad("Use the standard CSV or PayPal format.")),
    };
    let rows = sqlx::query_as::<_, Recipient>(
        "SELECT b.partner_id,p.code,p.payout_method,p.payout_address,b.currency,b.payable
         FROM ledger_balances b JOIN partners p ON p.id=b.partner_id
         WHERE b.workspace_id=$1 AND ($2::uuid IS NULL OR b.program_id=$2)
             AND ($3::uuid IS NULL OR b.partner_id=$3) AND ($4::text IS NULL OR b.currency=$4)
             AND (NOT $5::bool OR p.payout_method='paypal')
             AND p.status='approved' AND b.payable>0 AND b.payable>=b.minimum
         ORDER BY b.currency,b.partner_id",
    )
    .bind(actor.workspace_id)
    .bind(filter.program_id)
    .bind(filter.partner_id)
    .bind(filter.currency)
    .bind(paypal)
    .fetch_all(&state.db)
    .await?;
    let mut data = String::new();
    if paypal {
        if rows.is_empty() {
            return Err(Error::bad("No PayPal payment is due for this selection."));
        }
        if rows.len() > 5000
            || rows.first().map(|r| &r.currency) != rows.last().map(|r| &r.currency)
        {
            return Err(Error::bad(
                "Select one currency and up to 5000 PayPal payments.",
            ));
        }
    } else {
        data.push_str("partner_id,code,method,address,currency,amount_minor\r\n");
    }
    for row in rows {
        let Recipient {
            partner_id,
            code,
            payout_method,
            payout_address,
            currency,
            payable,
        } = row;
        if paypal {
            if crate::auth::email(&payout_address).is_err()
                || payout_address
                    .trim_start()
                    .starts_with(['=', '+', '-', '@'])
            {
                return Err(Error::bad(
                    "Check the PayPal email addresses before export.",
                ));
            }
            let customer = partner_id.simple().to_string();
            data.push_str(&format!(
                "{},{},{currency},{},,PAYPAL\r\n",
                csv(&payout_address),
                paypal_amount(payable, &currency)?,
                &customer[2..]
            ));
        } else {
            data.push_str(&format!(
                "{partner_id},{},{},{},{},{payable}\r\n",
                csv(&code),
                csv(&payout_method),
                csv(&payout_address),
                csv(&currency)
            ));
        }
    }
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=payments.csv",
            ),
        ],
        data,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_uses_integer_amounts_and_escapes_formulas() {
        assert_eq!(paypal_amount(105, "USD").unwrap(), "1.05");
        assert_eq!(paypal_amount(1, "EUR").unwrap(), "\"0,01\"");
        assert_eq!(paypal_amount(105, "JPY").unwrap(), "105");
        assert_eq!(csv(" =1+1"), "\"' =1+1\"");
        assert_eq!(csv("a,\"b"), "\"a,\"\"b\"");
    }
}
