use super::*;
use crate::short_code;

#[derive(Deserialize)]
pub(super) struct Partner {
    program_id: Uuid,
    name: String,
    email: String,
    code: Option<String>,
    coupon: Option<String>,
    commission_bps: Option<i32>,
    #[serde(default)]
    notes: String,
    #[serde(default = "approved")]
    status: String,
}
fn approved() -> String {
    "approved".into()
}
impl Partner {
    fn validate(&mut self) -> Result<(), Error> {
        validate_name(&self.name)?;
        self.email = auth::email(&self.email)?;
        self.code = Some(
            self.code
                .take()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(short_code)
                .to_ascii_lowercase(),
        );
        self.coupon = self
            .coupon
            .take()
            .filter(|v| !v.is_empty())
            .map(|v| v.to_ascii_uppercase());
        if self.notes.len() > 8000
            || [self.code.as_ref(), self.coupon.as_ref()]
                .into_iter()
                .flatten()
                .any(|s| !identifier(s))
        {
            return Err(Error::bad(
                "Use letters, digits, hyphens and underscores for codes. Limit notes to 8000 bytes.",
            ));
        }
        Ok(())
    }
}
pub(super) async fn list(
    State(state): State<AppState>,
    actor: Actor,
) -> Result<Json<Vec<Value>>, Error> {
    let statement = match actor.role.as_str() {
        "viewer" => {
            "SELECT to_jsonb(p)-'email'-'payout_address'-'notes'-'application' FROM partners p WHERE workspace_id=$1 ORDER BY created_at DESC"
        }
        "finance" => {
            "SELECT to_jsonb(p)-'notes'-'application' FROM partners p WHERE workspace_id=$1 ORDER BY created_at DESC"
        }
        _ => "SELECT to_jsonb(p) FROM partners p WHERE workspace_id=$1 ORDER BY created_at DESC",
    };
    records(&state.db, actor.workspace_id, statement).await
}
pub(super) async fn create(
    State(state): State<AppState>,
    actor: Actor,
    Json(mut p): Json<Partner>,
) -> Result<Json<Value>, Error> {
    actor.require(&["owner", "admin"])?;
    billing::require_access(&state.db, actor.workspace_id).await?;
    p.validate()?;
    let id = Uuid::now_v7();
    let mut tx = state.db.begin().await?;
    let value=sqlx::query_scalar("INSERT INTO partners AS p(id,workspace_id,program_id,name,email,code,coupon,commission_bps,notes,status) SELECT $1,$2,$3,$4,$5,$6,$7,$8,$9,$10 FROM programs WHERE workspace_id=$2 AND id=$3 RETURNING to_jsonb(p)")
        .bind(id).bind(actor.workspace_id).bind(p.program_id).bind(p.name).bind(p.email).bind(p.code).bind(p.coupon).bind(p.commission_bps).bind(p.notes).bind(p.status).fetch_one(&mut *tx).await?;
    audit(&mut tx, &actor, "partner.created", id).await?;
    tx.commit().await?;
    Ok(Json(value))
}
pub(super) async fn update(
    State(state): State<AppState>,
    actor: Actor,
    Path(id): Path<Uuid>,
    Json(input): Json<Value>,
) -> Result<Json<Value>, Error> {
    actor.require(&["owner", "admin"])?;
    billing::require_access(&state.db, actor.workspace_id).await?;
    let mut tx = state.db.begin().await?;
    let old: Value = sqlx::query_scalar(
        "SELECT to_jsonb(p) FROM partners p WHERE workspace_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(actor.workspace_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    let mut p: Partner = serde_json::from_value(merge(old.clone(), input)?)
        .map_err(|_| Error::bad("Check the partner settings."))?;
    p.validate()?;
    if old["program_id"] != p.program_id.to_string()
        || (!old["user_id"].is_null() && old["email"] != p.email)
    {
        return Err(Error::conflict(
            "Keep the original program and the linked account email.",
        ));
    }
    let value=sqlx::query_scalar("UPDATE partners AS p SET name=$3,email=$4,code=$5,coupon=$6,commission_bps=$7,notes=$8,status=$9 WHERE workspace_id=$1 AND id=$2 RETURNING to_jsonb(p)")
        .bind(actor.workspace_id).bind(id).bind(p.name).bind(p.email).bind(p.code).bind(p.coupon).bind(p.commission_bps).bind(p.notes).bind(p.status).fetch_one(&mut *tx).await?;
    audit(&mut tx, &actor, "partner.updated", id).await?;
    tx.commit().await?;
    Ok(Json(value))
}
