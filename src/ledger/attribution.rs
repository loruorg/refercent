use super::{Sale, check_id, lock};
use crate::{Actor, AppState, Error};
use axum::{Json, extract::State};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use uuid::Uuid;

pub(super) struct Hints<'a> {
    pub provider: &'a str,
    pub customer_id: Option<&'a str>,
    pub email: Option<&'a str>,
    pub click_id: Option<Uuid>,
    pub code: Option<&'a str>,
    pub coupon: Option<&'a str>,
}

impl<'a> From<&'a Sale> for Hints<'a> {
    fn from(sale: &'a Sale) -> Self {
        Self {
            provider: &sale.provider,
            customer_id: sale.customer_id.as_deref(),
            email: sale.email.as_deref(),
            click_id: sale.click_id,
            code: sale.code.as_deref(),
            coupon: sale.coupon.as_deref(),
        }
    }
}

impl Hints<'_> {
    fn validate(&self) -> Result<(), Error> {
        if !matches!(self.provider, "manual" | "stripe" | "turmite") {
            return Err(Error::bad("Select manual, Stripe or Turmite."));
        }
        for id in [self.customer_id, self.code, self.coupon]
            .into_iter()
            .flatten()
        {
            check_id(id)?;
        }
        if let Some(email) = self.email
            && (email.len() > 320 || email.chars().any(char::is_control) || !email.contains('@'))
        {
            return Err(Error::bad("Check the customer email address."));
        }
        Ok(())
    }

    fn key(&self, workspace: Uuid) -> Option<Vec<u8>> {
        let identity = match self.customer_id {
            Some(id) => format!("id:{id}"),
            None => format!("email:{}", self.email?.trim().to_lowercase()),
        };
        Some(
            Sha256::new()
                .chain_update(workspace.as_bytes())
                .chain_update(self.provider)
                .chain_update(identity)
                .finalize()
                .to_vec(),
        )
    }
}

#[derive(sqlx::FromRow)]
pub(super) struct Rules {
    pub partner_id: Uuid,
    pub program_id: Uuid,
    pub currency: String,
    pub commission_bps: i32,
    pub tier_sales: Option<i32>,
    pub qualifying_sales: Option<i64>,
    pub flat_amount: i64,
    pub min_order: i64,
    pub hold_days: i32,
    pub recurrence_months: Option<i32>,
    pub self_referral: bool,
    pub sub_id: Option<String>,
}

#[derive(sqlx::FromRow)]
struct Customer {
    id: Uuid,
    partner_id: Uuid,
    click_id: Option<Uuid>,
    first_sale_at: Option<DateTime<Utc>>,
}

#[derive(sqlx::FromRow)]
struct Candidate {
    click_id: Uuid,
    partner_id: Uuid,
    code: String,
    created_at: DateTime<Utc>,
    reason: Option<String>,
    attribution: String,
}

pub(super) struct Decision {
    pub rules: Rules,
    pub click_id: Option<Uuid>,
    pub customer_id: Option<Uuid>,
    pub first_sale_at: Option<DateTime<Utc>>,
    pub evidence: Value,
    customer_key: Option<Vec<u8>>,
}

// A checkout can finish after another link opens. Later clicks cannot change that checkout.
async fn candidates(
    tx: &mut PgConnection,
    workspace: Uuid,
    click_id: Option<Uuid>,
) -> Result<Vec<Candidate>, Error> {
    let Some(id) = click_id else {
        return Ok(Vec::new());
    };
    Ok(sqlx::query_as::<_, Candidate>(
        "SELECT c.id AS click_id,c.partner_id,p.code,c.created_at,g.attribution,
         CASE WHEN c.bot THEN 'bot'
              WHEN c.created_at + make_interval(days=>g.cookie_days) < now() THEN 'expired'
              WHEN NOT g.active THEN 'paused'
              WHEN p.status<>'approved' THEN 'inactive'
         END AS reason
         FROM clicks origin
         JOIN clicks c ON (c.workspace_id,c.program_id,c.visitor_id) =
                          (origin.workspace_id,origin.program_id,origin.visitor_id)
         JOIN partners p ON p.id=c.partner_id
         JOIN programs g ON g.id=c.program_id
         WHERE origin.workspace_id=$1 AND origin.id=$2 AND NOT origin.bot
           AND (c.created_at,c.id)<=(origin.created_at,origin.id)
         ORDER BY reason NULLS FIRST,
           CASE WHEN g.attribution='first' THEN c.created_at END ASC,
           CASE WHEN g.attribution='first' THEN c.id END ASC,
           c.created_at DESC,c.id DESC LIMIT 50",
    )
    .bind(workspace)
    .bind(id)
    .fetch_all(tx)
    .await?)
}

pub(super) async fn resolve(
    tx: &mut PgConnection,
    workspace: Uuid,
    hints: Hints<'_>,
) -> Result<Option<Decision>, Error> {
    hints.validate()?;
    let key = hints.key(workspace);
    let customer = sqlx::query_as::<_, Customer>(
        "SELECT id, partner_id, click_id, first_sale_at FROM customers
         WHERE workspace_id=$1 AND provider=$2 AND customer_key=$3",
    )
    .bind(workspace)
    .bind(hints.provider)
    .bind(&key)
    .fetch_optional(&mut *tx)
    .await?;

    let clicks = candidates(tx, workspace, hints.click_id).await?;
    let explicit = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT p.id, CASE WHEN p.code=lower($2) THEN 'code' ELSE 'coupon' END
         FROM partners p JOIN programs g ON g.id=p.program_id
         WHERE p.workspace_id=$1 AND (p.code=lower($2) OR lower(p.coupon)=lower($3))
           AND p.status='approved' AND g.active
         ORDER BY (p.code=lower($2)) DESC NULLS LAST LIMIT 1",
    )
    .bind(workspace)
    .bind(hints.code)
    .bind(hints.coupon)
    .fetch_optional(&mut *tx)
    .await?;

    let (partner, click, source) = if let Some(c) = &customer {
        (c.partner_id, c.click_id, "customer")
    } else if let Some((id, source)) = &explicit {
        let click = clicks
            .iter()
            .find(|c| c.partner_id == *id && c.reason.is_none());
        (*id, click.map(|c| c.click_id), source.as_str())
    } else if let Some(c) = clicks.iter().find(|c| c.reason.is_none()) {
        (c.partner_id, Some(c.click_id), c.attribution.as_str())
    } else {
        return Ok(None);
    };
    let rules = sqlx::query_as::<_, Rules>(
        "SELECT p.id AS partner_id,p.program_id,g.currency,
                coalesce(p.commission_bps,tier.commission_bps,g.commission_bps) AS commission_bps,
                tier.sales AS tier_sales,history.total AS qualifying_sales,
                CASE WHEN p.commission_bps IS NULL THEN g.flat_amount ELSE 0 END AS flat_amount,
                g.min_order,g.hold_days,g.recurrence_months,
                coalesce(lower(p.email)=lower(trim($3)),false) AS self_referral,c.sub_id
         FROM partners p JOIN programs g ON g.id=p.program_id
         LEFT JOIN clicks c ON c.partner_id=p.id AND c.id=$4
         LEFT JOIN LATERAL (
             SELECT count(*) AS total FROM conversions s
             WHERE s.workspace_id=p.workspace_id AND s.program_id=p.program_id AND s.partner_id=p.id
               AND s.review <> 'rejected' AND s.original_commission > 0 AND s.refunded < s.amount
               AND s.dispute IS DISTINCT FROM 'open'
             HAVING p.commission_bps IS NULL AND g.tiers <> '[]'::jsonb
         ) history ON true
         LEFT JOIN LATERAL (
             SELECT t.sales,t.commission_bps
             FROM jsonb_to_recordset(g.tiers) AS t(sales integer,commission_bps integer)
             WHERE t.sales<=history.total ORDER BY t.sales DESC LIMIT 1
         ) tier ON true
         WHERE p.workspace_id=$1 AND p.id=$2 AND p.status='approved' AND g.active
         FOR SHARE OF g,p",
    )
    .bind(workspace)
    .bind(partner)
    .bind(hints.email)
    .bind(click)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(rules) = rules else { return Ok(None) };
    let customer_id = customer.as_ref().map(|c| c.id);
    let candidates = clicks
        .iter()
        .map(|c| {
            let reason = c.reason.as_deref().unwrap_or(if Some(c.click_id) == click {
                "selected"
            } else {
                "superseded"
            });
            json!({"click_id":c.click_id,"code":c.code,"created_at":c.created_at,"reason":reason})
        })
        .collect::<Vec<_>>();
    let evidence = json!({
        "source":source,"click_id":click,"sub_id":rules.sub_id,"candidates":candidates,
        "rule":{
            "commission_bps":rules.commission_bps,"flat_amount":rules.flat_amount,
            "tier_sales":rules.tier_sales,"qualifying_sales":rules.qualifying_sales,
            "hold_days":rules.hold_days,"min_order":rules.min_order,"recurrence_months":rules.recurrence_months
        },
    });
    Ok(Some(Decision {
        rules,
        click_id: click,
        customer_id,
        first_sale_at: customer.and_then(|c| c.first_sale_at),
        evidence,
        customer_key: key,
    }))
}

impl Decision {
    pub(super) async fn bind(
        &mut self,
        tx: &mut PgConnection,
        workspace: Uuid,
        provider: &str,
        lead: bool,
    ) -> Result<(), Error> {
        if let Some(key) = self.customer_key.take()
            && self.customer_id.is_none()
            && !self.rules.self_referral
        {
            let id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO customers(id,workspace_id,program_id,partner_id,click_id,provider,customer_key,is_lead)
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8)"
            ).bind(id).bind(workspace).bind(self.rules.program_id).bind(self.rules.partner_id)
                .bind(self.click_id).bind(provider).bind(key).bind(lead).execute(tx).await?;
            self.customer_id = Some(id);
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Lead {
    provider: String,
    customer_id: String,
    click_id: Uuid,
    email: Option<String>,
}

pub(super) async fn lead(
    State(state): State<AppState>,
    actor: Actor,
    Json(input): Json<Lead>,
) -> Result<Json<Value>, Error> {
    actor.require(super::FINANCE)?;
    let mut tx = state.db.begin().await?;
    lock(&mut tx, actor.workspace_id).await?;
    crate::billing::require_tracking(&mut tx, actor.workspace_id).await?;
    let hints = Hints {
        provider: &input.provider,
        customer_id: Some(&input.customer_id),
        click_id: Some(input.click_id),
        email: input.email.as_deref(),
        code: None,
        coupon: None,
    };
    let mut result = resolve(&mut tx, actor.workspace_id, hints)
        .await?
        .ok_or_else(|| Error::bad("Use a valid click from an active program."))?;
    if result.rules.self_referral {
        return Err(Error::bad("A partner cannot refer their own account."));
    }
    result
        .bind(&mut tx, actor.workspace_id, &input.provider, true)
        .await?;
    tx.commit().await?;
    Ok(Json(
        json!({"id":result.customer_id,"click_id":result.click_id,"partner_id":result.rules.partner_id}),
    ))
}
