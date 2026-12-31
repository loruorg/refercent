use axum::Json;
use axum::extract::{Path, Query, State};
use serde::Deserialize;
use uuid::Uuid;

use super::{Documents, Membership};
use crate::{Actor, AppState, Error, billing, short_code};

#[derive(Deserialize)]
pub(super) struct Search {
    #[serde(default)]
    q: String,
    #[serde(default)]
    page: u32,
}

pub(super) async fn public_workspaces(db: &sqlx::PgPool) -> Result<Vec<Uuid>, Error> {
    let mut conn = db.acquire().await?;
    let ids =
        sqlx::query_scalar("SELECT DISTINCT workspace_id FROM programs WHERE public AND active")
            .fetch_all(&mut *conn)
            .await?;
    billing::available(&mut conn, &ids).await
}

pub(super) async fn browse(
    State(state): State<AppState>,
    Query(query): Query<Search>,
) -> Result<Documents, Error> {
    if query.q.chars().count() > 96 {
        return Err(Error::bad("Use a shorter search term."));
    }
    let workspaces = public_workspaces(&state.db).await?;
    let programs = sqlx::query_scalar(
        "SELECT to_jsonb(p) FROM (
             SELECT name, slug, website, description, currency, commission_bps, flat_amount,
                    recurrence_months, cookie_days, hold_days, min_order, min_payout,
                    attribution, auto_approve, tiers
             FROM programs
             WHERE public AND active AND workspace_id=ANY($3)
               AND strpos(lower(name || ' ' || description || ' ' || website),lower($1))>0
             ORDER BY lower(name), slug LIMIT 25 OFFSET $2
         ) p",
    )
    .bind(query.q.trim())
    .bind(i64::from(query.page) * 24)
    .bind(workspaces)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(programs))
}

fn closed() -> Error {
    Error::not_found("This program is closed. Choose another program.")
}

#[derive(Deserialize, serde::Serialize)]
pub(super) struct Tier {
    pub sales: i32,
    pub commission_bps: i32,
}

#[derive(sqlx::FromRow, serde::Serialize)]
pub(super) struct Listing {
    #[serde(skip)]
    pub workspace_id: Uuid,
    pub name: String,
    pub slug: String,
    pub website: String,
    pub description: String,
    pub currency: String,
    pub commission_bps: i32,
    #[sqlx(json)]
    pub tiers: Vec<Tier>,
    pub flat_amount: i64,
    pub recurrence_months: Option<i32>,
    pub cookie_days: i32,
    pub hold_days: i32,
    pub min_order: i64,
    pub min_payout: i64,
    pub attribution: String,
    pub auto_approve: bool,
    pub terms: String,
}

pub(super) async fn get_public(db: &sqlx::PgPool, slug: String) -> Result<Option<Listing>, Error> {
    let mut conn = db.acquire().await?;
    let listing = sqlx::query_as::<_, Listing>(
        "SELECT workspace_id, name, slug, website, description, currency, commission_bps, tiers, flat_amount,
                recurrence_months, cookie_days, hold_days, min_order, min_payout,
                attribution, auto_approve, terms
         FROM programs WHERE slug=$1 AND active AND public",
    )
    .bind(slug)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(program) = &listing
        && !billing::can_track(&mut conn, program.workspace_id).await?
    {
        return Ok(None);
    }
    Ok(listing)
}

pub(super) async fn program(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Result<Json<Listing>, Error> {
    Ok(Json(get_public(&state.db, slug).await?.ok_or_else(closed)?))
}

#[derive(Deserialize)]
pub(super) struct Application {
    #[serde(default)]
    application: String,
    #[serde(default)]
    terms: String,
    accept_terms: bool,
}

pub(super) async fn apply(
    State(state): State<AppState>,
    actor: Actor,
    Path(slug): Path<String>,
    Json(form): Json<Application>,
) -> Result<Json<Membership>, Error> {
    actor.session_only()?;
    if !form.accept_terms {
        return Err(Error::bad("Accept the program terms to apply."));
    }
    if form.application.chars().count() > 2000 {
        return Err(Error::bad(
            "Use 2,000 characters or fewer for your application.",
        ));
    }
    let mut tx = state.db.begin().await?;
    let (program, workspace, terms, auto_approve): (Uuid, Uuid, String, bool) = sqlx::query_as(
        "SELECT id,workspace_id,terms,auto_approve FROM programs
         WHERE slug=$1 AND public AND active FOR SHARE",
    )
    .bind(slug)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(closed)?;
    if !billing::can_track(&mut tx, workspace).await? {
        return Err(closed());
    }
    if terms != form.terms {
        return Err(Error::conflict(
            "The terms changed. Reload the page and read the new terms.",
        ));
    }
    let member = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM members WHERE workspace_id=$1 AND user_id=$2)",
    )
    .bind(workspace)
    .bind(actor.user_id)
    .fetch_one(&mut *tx)
    .await?;
    if member {
        return Err(Error::forbidden("You cannot apply to your own program."));
    }
    let result = sqlx::query_as::<_, Membership>(
        "INSERT INTO partners (id,workspace_id,program_id,user_id,name,email,code,status,application)
         SELECT $1,$2,$3,id,name,email,$4,$5,$6 FROM users WHERE id=$7
         ON CONFLICT (program_id,email) DO NOTHING RETURNING id,status",
    )
    .bind(Uuid::now_v7())
    .bind(workspace)
    .bind(program)
    .bind(short_code())
    .bind(if auto_approve { "approved" } else { "pending" })
    .bind(form.application.trim())
    .bind(actor.user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let membership = match result {
        Some(partner) => {
            sqlx::query(
                "INSERT INTO partner_agreements (workspace_id,partner_id,terms) VALUES ($1,$2,$3)",
            )
            .bind(workspace)
            .bind(partner.id)
            .bind(terms)
            .execute(&mut *tx)
            .await?;
            super::record_partner_action(&mut tx, &actor, partner.id, "partner.applied").await?;
            partner
        }
        None => sqlx::query_as::<_, Membership>(
            "SELECT id,status FROM partners WHERE workspace_id=$1 AND program_id=$2 AND user_id=$3",
        )
        .bind(workspace)
        .bind(program)
        .bind(actor.user_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| Error::conflict("Use your invitation link or contact the program owner."))?,
    };
    tx.commit().await?;
    Ok(Json(membership))
}
