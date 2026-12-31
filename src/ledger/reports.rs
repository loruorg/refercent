use crate::{Actor, AppState, Error};
use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Default, Deserialize)]
pub(super) struct Filter {
    pub program_id: Option<Uuid>,
    pub partner_id: Option<Uuid>,
    pub format: Option<String>,
    pub currency: Option<String>,
    days: Option<i32>,
    limit: Option<i64>,
    offset: Option<i64>,
    q: Option<String>,
}

impl Filter {
    fn page(&self) -> Result<(i64, i64), Error> {
        let limit = self.limit.unwrap_or(250);
        let offset = self.offset.unwrap_or(0);
        if !(1..=1000).contains(&limit) || offset < 0 {
            return Err(Error::bad(
                "Use a limit of 1 to 1000 and a nonnegative offset.",
            ));
        }
        Ok((limit, offset))
    }
}

pub(super) async fn report(
    State(state): State<AppState>,
    actor: Actor,
    Query(filter): Query<Filter>,
) -> Result<Json<Value>, Error> {
    let days = filter.days.unwrap_or(30);
    if !(1..=366).contains(&days) {
        return Err(Error::bad("Select a range of 1 to 366 days."));
    }
    if let Some(code) = &filter.currency
        && (code.len() != 3 || !code.bytes().all(|b| b.is_ascii_uppercase()))
    {
        return Err(Error::bad("Use a three-letter currency code, such as USD."));
    }
    let result = sqlx::query_scalar(include_str!("report.sql"))
        .bind(actor.workspace_id)
        .bind(filter.program_id)
        .bind(filter.partner_id)
        .bind(filter.currency)
        .bind(days)
        .fetch_one(&state.db)
        .await?;
    Ok(Json(result))
}

async fn rows(
    db: &PgPool,
    actor: &Actor,
    filter: Filter,
    sql: &'static str,
) -> Result<Json<Vec<Value>>, Error> {
    let (limit, offset) = filter.page()?;
    let result = sqlx::query_scalar(sql)
        .bind(actor.workspace_id)
        .bind(filter.program_id)
        .bind(filter.partner_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(db)
        .await?;
    Ok(Json(result))
}

pub(super) async fn clicks(
    State(state): State<AppState>,
    actor: Actor,
    Query(filter): Query<Filter>,
) -> Result<Json<Vec<Value>>, Error> {
    rows(
        &state.db,
        &actor,
        filter,
        "SELECT jsonb_build_object('id',c.id,'created_at',c.created_at,'partner_id',c.partner_id,
             'program_id',c.program_id,'name',p.name,'code',p.code,'sub_id',c.sub_id,
             'visitor_id',c.visitor_id,'bot',c.bot)
         FROM clicks c JOIN partners p ON p.id=c.partner_id
         WHERE c.workspace_id=$1 AND ($2::uuid IS NULL OR c.program_id=$2)
             AND ($3::uuid IS NULL OR c.partner_id=$3)
         ORDER BY c.created_at DESC,c.id DESC LIMIT $4 OFFSET $5",
    )
    .await
}

pub(super) async fn leads(
    State(state): State<AppState>,
    actor: Actor,
    Query(filter): Query<Filter>,
) -> Result<Json<Vec<Value>>, Error> {
    rows(
        &state.db,
        &actor,
        filter,
        "SELECT jsonb_build_object('id',c.id,'created_at',c.created_at,'partner_id',c.partner_id,
             'program_id',c.program_id,'name',p.name,'code',p.code,'provider',c.provider,
             'click_id',c.click_id,'first_sale_at',c.first_sale_at)
         FROM customers c JOIN partners p ON p.id=c.partner_id
         WHERE c.workspace_id=$1 AND c.is_lead AND ($2::uuid IS NULL OR c.program_id=$2)
             AND ($3::uuid IS NULL OR c.partner_id=$3)
         ORDER BY c.created_at DESC,c.id DESC LIMIT $4 OFFSET $5",
    )
    .await
}

pub(super) async fn payouts(
    State(state): State<AppState>,
    actor: Actor,
    Query(filter): Query<Filter>,
) -> Result<Json<Vec<Value>>, Error> {
    rows(
        &state.db,
        &actor,
        filter,
        "SELECT to_jsonb(o)-'workspace_id' || jsonb_build_object('name',p.name,'code',p.code)
         FROM payouts o JOIN partners p ON p.id=o.partner_id
         WHERE o.workspace_id=$1 AND ($2::uuid IS NULL OR o.program_id=$2)
             AND ($3::uuid IS NULL OR o.partner_id=$3)
         ORDER BY o.created_at DESC,o.id DESC LIMIT $4 OFFSET $5",
    )
    .await
}

pub(super) async fn balances(
    State(state): State<AppState>,
    actor: Actor,
    Query(filter): Query<Filter>,
) -> Result<Json<Vec<Value>>, Error> {
    rows(
        &state.db,
        &actor,
        filter,
        "SELECT to_jsonb(b)-'workspace_id' FROM ledger_balances b
         WHERE b.workspace_id=$1 AND ($2::uuid IS NULL OR b.program_id=$2)
             AND ($3::uuid IS NULL OR b.partner_id=$3)
         ORDER BY b.payable DESC,b.partner_id LIMIT $4 OFFSET $5",
    )
    .await
}

pub(super) async fn commissions(
    State(state): State<AppState>,
    actor: Actor,
    Query(filter): Query<Filter>,
) -> Result<Json<Vec<Value>>, Error> {
    let (limit, offset) = filter.page()?;
    let result=sqlx::query_scalar(
        "SELECT to_jsonb(c)-'workspace_id' || jsonb_build_object('name',p.name,'code',p.code)
         FROM ledger_commissions c JOIN partners p ON p.id=c.partner_id
         WHERE c.workspace_id=$1 AND ($2::uuid IS NULL OR c.program_id=$2)
             AND ($3::uuid IS NULL OR c.partner_id=$3)
             AND ($6::text IS NULL OR c.order_id=$6 OR c.id::text=$6 OR c.click_id::text=$6 OR p.code=lower($6))
         ORDER BY c.created_at DESC,c.id DESC LIMIT $4 OFFSET $5"
    ).bind(actor.workspace_id).bind(filter.program_id).bind(filter.partner_id).bind(limit)
        .bind(offset).bind(filter.q).fetch_all(&state.db).await?;
    Ok(Json(result))
}

pub(super) async fn details(
    State(state): State<AppState>,
    actor: Actor,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, Error> {
    let result = sqlx::query_scalar(
        "SELECT to_jsonb(c)-'workspace_id' ||
           jsonb_build_object('name',p.name,'code',p.code,'entries',ARRAY(
             SELECT to_jsonb(e)-'workspace_id' FROM ledger_entries e
             WHERE e.workspace_id=$1 AND e.conversion_id=c.id ORDER BY e.created_at,e.id))
         FROM ledger_commissions c JOIN partners p ON p.id=c.partner_id
         WHERE c.workspace_id=$1 AND c.id=$2",
    )
    .bind(actor.workspace_id)
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| Error::not_found("Select a sale from this workspace."))?;
    Ok(Json(result))
}
