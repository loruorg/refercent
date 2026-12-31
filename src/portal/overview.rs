use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use uuid::Uuid;

use super::{Document, Documents};
use crate::{Actor, AppState, Error, billing};

async fn available_program_owners(
    db: &sqlx::PgPool,
    user: Uuid,
    partner: Option<Uuid>,
) -> Result<Vec<Uuid>, Error> {
    let mut conn = db.acquire().await?;
    let ids = sqlx::query_scalar(
        "SELECT DISTINCT workspace_id FROM partners WHERE user_id=$1 AND ($2::uuid IS NULL OR id=$2)",
    )
    .bind(user)
    .bind(partner)
    .fetch_all(&mut *conn)
    .await?;
    billing::available(&mut conn, &ids).await
}

pub(super) async fn list(State(state): State<AppState>, actor: Actor) -> Result<Documents, Error> {
    actor.session_only()?;
    let workspaces = available_program_owners(&state.db, actor.user_id, None).await?;
    let partners = sqlx::query_scalar(
        "SELECT jsonb_build_object('id',p.id,'status',p.status,'name',g.name,
                                   'active',g.active AND p.workspace_id=ANY($2))
         FROM partners p JOIN programs g ON (g.workspace_id,g.id)=(p.workspace_id,p.program_id)
         WHERE p.user_id=$1 ORDER BY p.created_at DESC,p.id DESC",
    )
    .bind(actor.user_id)
    .bind(workspaces)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(partners))
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Pages {
    channels: u32,
    commissions: u32,
    payouts: u32,
}

pub(super) async fn details(
    State(state): State<AppState>,
    actor: Actor,
    Path(id): Path<Uuid>,
    Query(pages): Query<Pages>,
) -> Result<Document, Error> {
    actor.session_only()?;
    let workspaces = available_program_owners(&state.db, actor.user_id, Some(id)).await?;
    let data = sqlx::query_scalar(include_str!("summary.sql"))
        .bind(actor.user_id)
        .bind(id)
        .bind(i64::from(pages.channels) * 20)
        .bind(i64::from(pages.commissions) * 20)
        .bind(i64::from(pages.payouts) * 20)
        .bind(workspaces)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| Error::not_found("Choose one of your programs."))?;
    Ok(Json(data))
}

#[derive(Deserialize)]
pub(super) struct Destination {
    payout_method: String,
    payout_address: String,
}

impl Destination {
    fn validate(&self) -> Result<&str, Error> {
        let address = self.payout_address.trim();
        if address.len() > 254
            || address.chars().any(char::is_control)
            || address.starts_with(['=', '+', '-', '@'])
        {
            return Err(Error::bad(
                "Enter a payout address on one line without a formula.",
            ));
        }
        match self.payout_method.as_str() {
            "manual" => Ok(address),
            "paypal" | "wise" => {
                crate::auth::email(address)
                    .map_err(|_| Error::bad("Enter the email address for your payout account."))?;
                Ok(address)
            }
            _ => Err(Error::bad("Select PayPal, Wise or manual payment.")),
        }
    }
}

pub(super) async fn payout(
    State(state): State<AppState>,
    actor: Actor,
    Path(id): Path<Uuid>,
    Json(form): Json<Destination>,
) -> Result<StatusCode, Error> {
    actor.session_only()?;
    let address = form.validate()?;
    let changed = sqlx::query(
        "WITH saved AS (
            UPDATE partners SET payout_method=$1,payout_address=$2
            WHERE id=$3 AND user_id=$4 AND status='approved'
            RETURNING workspace_id,id,user_id
         )
         INSERT INTO audit (id,workspace_id,user_id,action,entity_id)
         SELECT $5,workspace_id,user_id,'partner.payout_details',id FROM saved",
    )
    .bind(&form.payout_method)
    .bind(address)
    .bind(id)
    .bind(actor.user_id)
    .bind(Uuid::now_v7())
    .execute(&state.db)
    .await?;
    if changed.rows_affected() == 0 {
        return Err(Error::not_found(
            "Choose a program that approved your application.",
        ));
    }
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn statement(
    State(state): State<AppState>,
    actor: Actor,
    Path((partner, payout)): Path<(Uuid, Uuid)>,
) -> Result<Documents, Error> {
    actor.session_only()?;
    let entries = sqlx::query_scalar(
        "SELECT jsonb_build_object('id',l.conversion_id,'sale_date',c.created_at,
                                   'amount',-l.delta,'currency',o.currency)
         FROM partners p JOIN payouts o ON (o.workspace_id,o.partner_id)=(p.workspace_id,p.id)
         JOIN ledger_entries l ON (l.workspace_id,l.partner_id,l.payout_id)=(o.workspace_id,o.partner_id,o.id)
         JOIN conversions c ON (c.workspace_id,c.partner_id,c.id)=(l.workspace_id,l.partner_id,l.conversion_id)
         WHERE p.user_id=$1 AND p.id=$2 AND o.id=$3 AND l.action='payout'
         ORDER BY c.created_at,l.id",
    )
    .bind(actor.user_id)
    .bind(partner)
    .bind(payout)
    .fetch_all(&state.db)
    .await?;
    if entries.is_empty() {
        return Err(Error::not_found("Select a payout from your history."));
    }
    Ok(Json(entries))
}

#[cfg(test)]
mod tests {
    use super::Destination;

    #[test]
    fn reject_invalid_destinations_and_formulas() {
        for (method, input, ok) in [
            ("manual", "", true),
            ("paypal", " user@example.org ", true),
            ("wise", "name+receipts@example.org", true),
            ("wise", "no-host@", false),
            ("wise", "a@b@c.com", false),
            ("paypal", "", false),
            ("manual", " =3+4", false),
            ("manual", "note\n=SUM(3,4)", false),
            ("unsupported", "name@example.org", false),
        ] {
            let details = Destination {
                payout_method: method.into(),
                payout_address: input.into(),
            };
            assert_eq!(details.validate().is_ok(), ok);
        }
    }
}
