use super::*;

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Tier {
    sales: i32,
    commission_bps: i32,
}

#[derive(Deserialize)]
pub(super) struct Program {
    name: String,
    slug: String,
    website: String,
    currency: String,
    commission_bps: i32,
    #[serde(default)]
    tiers: Vec<Tier>,
    #[serde(default)]
    description: String,
    #[serde(default)]
    terms: String,
    #[serde(default)]
    flat_amount: i64,
    #[serde(default = "month")]
    cookie_days: i32,
    #[serde(default = "month")]
    hold_days: i32,
    #[serde(default)]
    min_payout: i64,
    #[serde(default)]
    min_order: i64,
    recurrence_months: Option<i32>,
    #[serde(default = "last")]
    attribution: String,
    #[serde(default)]
    public: bool,
    #[serde(default)]
    auto_approve: bool,
    #[serde(default = "enabled")]
    active: bool,
}
fn month() -> i32 {
    30
}
fn last() -> String {
    "last".into()
}
fn enabled() -> bool {
    true
}

impl Program {
    fn validate(&mut self) -> Result<(), Error> {
        validate_name(&self.name)?;
        self.slug.make_ascii_lowercase();
        self.currency.make_ascii_uppercase();
        if !identifier(&self.slug) || self.description.len() > 4000 || self.terms.len() > 50_000 {
            return Err(Error::bad("Check the program slug, description and terms."));
        }
        if self.currency.len() != 3 || !self.currency.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err(Error::bad("Use a three-letter currency code."));
        }
        if !url::Url::parse(&self.website).is_ok_and(|url| {
            url.scheme() == "https"
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
        }) || self.website.len() > 2048
        {
            return Err(Error::bad(
                "Enter an HTTPS website without sign-in details.",
            ));
        }
        if self.flat_amount > 0 {
            self.commission_bps = 0;
        }
        if !self.tiers.is_empty() && self.commission_bps <= 0 {
            return Err(Error::bad(
                "Set a positive base percentage and remove the flat amount to use tiers.",
            ));
        }
        let mut previous = (0, self.commission_bps);
        for tier in &self.tiers {
            if tier.sales <= previous.0 {
                return Err(Error::bad(
                    "Start with at least one sale. Increase the sale count for each tier.",
                ));
            }
            if tier.commission_bps <= previous.1 || tier.commission_bps > 10000 {
                return Err(Error::bad(
                    "Increase the rate for each tier. The highest rate is 100%.",
                ));
            }
            previous = (tier.sales, tier.commission_bps);
        }
        Ok(())
    }
}
pub(super) async fn list(
    State(state): State<AppState>,
    actor: Actor,
) -> Result<Json<Vec<Value>>, Error> {
    records(
        &state.db,
        actor.workspace_id,
        "SELECT to_jsonb(p) FROM programs p WHERE workspace_id=$1 ORDER BY created_at DESC",
    )
    .await
}
pub(super) async fn create(
    State(state): State<AppState>,
    actor: Actor,
    Json(mut p): Json<Program>,
) -> Result<Json<Value>, Error> {
    actor.require(&["owner", "admin"])?;
    p.validate()?;
    let id = Uuid::now_v7();
    if !p.active {
        billing::require_access(&state.db, actor.workspace_id).await?;
    }
    let mut tx = state.db.begin().await?;
    if p.active {
        billing::authorize_program(&mut tx, actor.workspace_id).await?;
    }
    let value=sqlx::query_scalar("INSERT INTO programs AS p (id,workspace_id,name,slug,website,currency,commission_bps,description,terms,flat_amount,cookie_days,hold_days,min_payout,min_order,recurrence_months,attribution,public,auto_approve,active,tiers) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20) RETURNING to_jsonb(p)")
        .bind(id).bind(actor.workspace_id).bind(p.name).bind(p.slug).bind(p.website).bind(p.currency).bind(p.commission_bps)
        .bind(p.description).bind(p.terms).bind(p.flat_amount).bind(p.cookie_days).bind(p.hold_days).bind(p.min_payout).bind(p.min_order)
        .bind(p.recurrence_months).bind(p.attribution).bind(p.public).bind(p.auto_approve).bind(p.active).bind(sqlx::types::Json(p.tiers)).fetch_one(&mut *tx).await?;
    audit(&mut tx, &actor, "program.created", id).await?;
    tx.commit().await?;
    Ok(Json(value))
}
// An owner may need to reduce the active program count before renewing.
fn owner_pause(role: &str, input: &Value) -> bool {
    role == "owner" && input == &json!({"active": false})
}

pub(super) async fn update(
    State(state): State<AppState>,
    actor: Actor,
    Path(id): Path<Uuid>,
    Json(input): Json<Value>,
) -> Result<Json<Value>, Error> {
    actor.require(&["owner", "admin"])?;
    if !owner_pause(&actor.role, &input) {
        billing::require_access(&state.db, actor.workspace_id).await?;
    }
    let mut tx = state.db.begin().await?;
    // Activation and sales must lock the workspace before the program.
    if input["active"] == true {
        sqlx::query("SELECT id FROM workspaces WHERE id=$1 FOR UPDATE")
            .bind(actor.workspace_id)
            .fetch_one(&mut *tx)
            .await?;
    }
    let old: Value = sqlx::query_scalar(
        "SELECT to_jsonb(p) FROM programs p WHERE workspace_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(actor.workspace_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    let mut p: Program = serde_json::from_value(merge(old.clone(), input)?)
        .map_err(|_| Error::bad("Check the program settings."))?;
    p.validate()?;
    if old["active"] == false && p.active {
        billing::authorize_program(&mut tx, actor.workspace_id).await?
    }
    if old["currency"] != p.currency
        && sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT FROM conversions WHERE workspace_id=$1 AND program_id=$2)",
        )
        .bind(actor.workspace_id)
        .bind(id)
        .fetch_one(&mut *tx)
        .await?
    {
        return Err(Error::conflict(
            "Create a new program to change the currency after a sale.",
        ));
    }
    let value=sqlx::query_scalar("UPDATE programs AS p SET name=$3,slug=$4,website=$5,currency=$6,commission_bps=$7,description=$8,terms=$9,flat_amount=$10,cookie_days=$11,hold_days=$12,min_payout=$13,min_order=$14,recurrence_months=$15,attribution=$16,public=$17,auto_approve=$18,active=$19,tiers=$20 WHERE id=$1 AND workspace_id=$2 RETURNING to_jsonb(p)")
        .bind(id).bind(actor.workspace_id).bind(p.name).bind(p.slug).bind(p.website).bind(p.currency).bind(p.commission_bps)
        .bind(p.description).bind(p.terms).bind(p.flat_amount).bind(p.cookie_days).bind(p.hold_days).bind(p.min_payout).bind(p.min_order)
        .bind(p.recurrence_months).bind(p.attribution).bind(p.public).bind(p.auto_approve).bind(p.active).bind(sqlx::types::Json(p.tiers)).fetch_one(&mut *tx).await?;
    audit(&mut tx, &actor, "program.updated", id).await?;
    tx.commit().await?;
    Ok(Json(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_an_owner_can_pause_without_a_plan() {
        let pause = json!({"active":false});
        assert!(owner_pause("owner", &pause));
        assert!(!owner_pause("admin", &pause));
        for input in [
            json!({"active":true}),
            json!({"active":false,"name":"changed"}),
            json!({}),
        ] {
            assert!(!owner_pause("owner", &input));
        }
    }

    #[test]
    fn tier_thresholds_and_rates_increase_from_a_percentage_base() {
        let tier = |sales, rate| json!({"sales":sales,"commission_bps":rate});
        let valid = |rate, flat, tiers: Value| {
            let p = serde_json::from_value::<Program>(json!({
                "name":"Shop","slug":"shop","currency":"USD","website":"https://example.org",
                "commission_bps": rate, "flat_amount":flat,"tiers":tiers
            }));
            p.is_ok_and(|mut p| p.validate().is_ok())
        };
        assert!(valid(1000, 0, json!([tier(1, 2000), tier(10, 10000)])));
        assert!(valid(0, 500, json!([])));
        assert!(!valid(0, 0, json!([tier(1, 2000)])));
        assert!(!valid(1000, 500, json!([tier(1, 2000)])));
        for tiers in [
            json!([tier(0, 2000)]),
            json!([tier(-1, 2000)]),
            json!([tier(1, 1000)]),
            json!([tier(1, 10001)]),
            json!([tier(1, 1500), tier(1, 1800)]),
            json!([tier(2, 1500), tier(1, 1800)]),
            json!([tier(1, 3000), tier(2, 2000)]),
            json!([{"sales":1.5,"commission_bps":1500}]),
            json!([{"sales":1}]),
        ] {
            assert!(!valid(1000, 0, tiers));
        }
    }

    #[test]
    fn program_target() {
        for target in [
            "javascript:alert(0)",
            "https://user:pass@example.org",
            "http://example.org",
            "data:text/plain,hi",
        ] {
            let mut p:Program=serde_json::from_value(json!({"name":"Test","slug":"test","currency":"USD","commission_bps":1200,"website":target})).unwrap();
            assert!(p.validate().is_err());
        }
    }
}
