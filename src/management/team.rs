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
    let email = auth::email(&body.email)?;
    let mut tx = state.db.begin().await?;
    // Serialize claims and role changes so renewing a link cannot race its use.
    sqlx::query("SELECT id FROM workspaces WHERE id=$1 FOR NO KEY UPDATE")
        .bind(actor.workspace_id)
        .execute(&mut *tx)
        .await?;
    let member = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT m.user_id,m.role FROM members m JOIN users u ON u.id=m.user_id
         WHERE m.workspace_id=$1 AND u.email=$2 FOR UPDATE OF m",
    )
    .bind(actor.workspace_id)
    .bind(&email)
    .fetch_optional(&mut *tx)
    .await?;
    let result = if let Some((id, role)) = member {
        if role == "owner" {
            return Err(Error::bad("Select a member other than the owner."));
        }
        sqlx::query("UPDATE members SET role=$1 WHERE workspace_id=$2 AND user_id=$3")
            .bind(body.role)
            .bind(actor.workspace_id)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        audit(&mut tx, &actor, "member.saved", id).await?;
        json!({"user_id":id})
    } else {
        let id = Uuid::now_v7();
        let key = token();
        sqlx::query(
            "INSERT INTO team_invitations (id,workspace_id,email,role,digest,expires_at)
             VALUES ($1,$2,$3,$4,$5,now()+interval '7 days')
             ON CONFLICT (workspace_id,email) DO UPDATE SET id=excluded.id,role=excluded.role,
             digest=excluded.digest,expires_at=excluded.expires_at",
        )
        .bind(id)
        .bind(actor.workspace_id)
        .bind(email)
        .bind(body.role)
        .bind(auth::digest(&key))
        .execute(&mut *tx)
        .await?;
        audit(&mut tx, &actor, "member.invited", id).await?;
        json!({"id":id,"token":key})
    };
    tx.commit().await?;
    Ok(Json(result))
}

pub(super) async fn pending(
    State(state): State<AppState>,
    actor: Actor,
) -> Result<Json<Vec<Value>>, Error> {
    actor.session_only()?;
    actor.require(&["owner"])?;
    records(
        &state.db,
        actor.workspace_id,
        "SELECT jsonb_build_object('id',id,'email',email,'role',role,'expires_at',expires_at)
         FROM team_invitations WHERE workspace_id=$1 AND expires_at>now() ORDER BY expires_at",
    )
    .await
}

pub(super) async fn cancel(
    State(state): State<AppState>,
    actor: Actor,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, Error> {
    actor.session_only()?;
    actor.require(&["owner"])?;
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM team_invitations WHERE workspace_id=$1 AND id=$2 RETURNING id")
        .bind(actor.workspace_id)
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    audit(&mut tx, &actor, "member.invitation_revoked", id).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}

#[derive(Deserialize)]
pub(super) struct Claim {
    token: String,
}

pub(super) async fn claim(
    State(state): State<AppState>,
    actor: Actor,
    Json(input): Json<Claim>,
) -> Result<Json<Value>, Error> {
    actor.session_only()?;
    let digest = auth::digest(&input.token);
    let invalid =
        || Error::forbidden("Sign in with the invited email or ask the owner for a new link.");
    let mut tx = state.db.begin().await?;
    let workspace = sqlx::query_scalar::<_, Uuid>(
        "SELECT w.id FROM workspaces w JOIN team_invitations i ON i.workspace_id=w.id
         JOIN users u ON u.email=i.email WHERE i.digest=$1 AND u.id=$2 FOR NO KEY UPDATE OF w",
    )
    .bind(&digest)
    .bind(actor.user_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(invalid)?;
    let role=sqlx::query_scalar::<_,String>(
        "WITH used AS (
             DELETE FROM team_invitations WHERE workspace_id=$1 AND digest=$2 AND expires_at>clock_timestamp()
             RETURNING workspace_id,role
         )
         INSERT INTO members (workspace_id,user_id,role) SELECT workspace_id,$3,role FROM used
         ON CONFLICT DO NOTHING RETURNING role",
    ).bind(workspace).bind(digest).bind(actor.user_id).fetch_optional(&mut *tx).await?.ok_or_else(invalid)?;
    sqlx::query("INSERT INTO audit(id,workspace_id,user_id,action,entity_id) VALUES ($1,$2,$3,'member.joined',$3)")
        .bind(Uuid::now_v7()).bind(workspace).bind(actor.user_id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(
        json!({"workspace_id":workspace,"user_id":actor.user_id,"role":role}),
    ))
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
