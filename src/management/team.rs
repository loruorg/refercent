use super::*;
use crate::token;

pub(super) async fn list(
    State(state): State<AppState>,
    actor: Actor,
) -> Result<Json<Vec<Value>>, Error> {
    actor.session_only()?;
    actor.require(&["owner"])?;
    records(&state.db,actor.workspace_id,"SELECT jsonb_build_object('name',u.name,'email',u.email,'user_id',m.user_id,'role',m.role) FROM members m JOIN users u ON u.id=m.user_id WHERE m.workspace_id=$1 ORDER BY u.name").await
}

#[derive(Deserialize)]
pub(super) struct Membership {
    email: String,
    role: String,
}
pub(super) async fn add(
    State(state): State<AppState>,
    actor: Actor,
    Json(body): Json<Membership>,
) -> Result<Json<Value>, Error> {
    actor.session_only()?;
    actor.require(&["owner"])?;
    if !matches!(body.role.as_str(), "admin" | "viewer" | "finance") {
        return Err(Error::bad("Select admin, viewer or finance."));
    }
    let mut tx = state.db.begin().await?;
    let id:Uuid=sqlx::query_scalar("INSERT INTO members AS m(workspace_id,user_id,role) SELECT $1,id,$2 FROM users WHERE email=$3 AND id<>$4 ON CONFLICT (workspace_id,user_id) DO UPDATE SET role=excluded.role WHERE m.role<>'owner' RETURNING user_id")
        .bind(actor.workspace_id).bind(body.role).bind(auth::email(&body.email)?).bind(actor.user_id)
        .fetch_optional(&mut *tx).await?.ok_or_else(||Error::bad("Select an existing account other than the owner."))?;
    audit(&mut tx, &actor, "member.saved", id).await?;
    tx.commit().await?;
    Ok(Json(json!({"user_id":id})))
}
pub(super) async fn remove(
    State(state): State<AppState>,
    actor: Actor,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, Error> {
    actor.session_only()?;
    actor.require(&["owner"])?;
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM members WHERE workspace_id=$1 AND user_id=$2 AND role<>'owner' RETURNING user_id")
        .bind(actor.workspace_id).bind(id).fetch_one(&mut *tx).await?;
    audit(&mut tx, &actor, "member.removed", id).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}
pub(super) async fn keys(
    State(state): State<AppState>,
    actor: Actor,
) -> Result<Json<Vec<Value>>, Error> {
    actor.session_only()?;
    actor.require(&["owner", "admin"])?;
    records(&state.db,actor.workspace_id,"SELECT jsonb_build_object('id',id,'name',name,'prefix',prefix,'created_at',created_at) FROM api_keys WHERE workspace_id=$1 ORDER BY created_at DESC").await
}
#[derive(Deserialize)]
pub(super) struct KeyName {
    name: String,
}
pub(super) async fn issue(
    State(state): State<AppState>,
    actor: Actor,
    Json(body): Json<KeyName>,
) -> Result<Json<Value>, Error> {
    actor.session_only()?;
    actor.require(&["owner", "admin"])?;
    validate_name(&body.name)?;
    let id = Uuid::now_v7();
    let key = format!("rc_{}", token());
    let mut tx = state.db.begin().await?;
    sqlx::query("INSERT INTO api_keys (id,workspace_id,user_id,name,prefix,token_hash) VALUES($1,$2,$3,$4,$5,$6)")
        .bind(id).bind(actor.workspace_id).bind(actor.user_id).bind(body.name).bind(&key[..11]).bind(auth::digest(&key)).execute(&mut *tx).await?;
    audit(&mut tx, &actor, "key.created", id).await?;
    tx.commit().await?;
    Ok(Json(json!({"id":id,"key":key})))
}
pub(super) async fn revoke(
    State(state): State<AppState>,
    actor: Actor,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, Error> {
    actor.session_only()?;
    actor.require(&["owner", "admin"])?;
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM api_keys WHERE workspace_id=$1 AND id=$2 RETURNING id")
        .bind(actor.workspace_id)
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    audit(&mut tx, &actor, "key.revoked", id).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}
pub(super) async fn history(
    State(state): State<AppState>,
    actor: Actor,
) -> Result<Json<Vec<Value>>, Error> {
    records(
        &state.db,
        actor.workspace_id,
        "SELECT to_jsonb(a) FROM audit a WHERE workspace_id=$1 ORDER BY created_at DESC LIMIT 500",
    )
    .await
}
