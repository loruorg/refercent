use axum::Json;
use axum::extract::{Path, State};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::{Document, Membership};
use crate::{Actor, AppState, Error, audit, auth, billing, token};

pub(super) async fn invite(
    State(state): State<AppState>,
    actor: Actor,
    Path(id): Path<Uuid>,
) -> Result<Document, Error> {
    actor.require(&["owner", "admin"])?;
    billing::require_access(&state.db, actor.workspace_id).await?;
    let mut tx = state.db.begin().await?;
    let token = token();
    let invite = sqlx::query(
        "INSERT INTO partner_invitations (partner_id,workspace_id,email,digest,expires_at)
         SELECT id, workspace_id, email, $1, now() + interval '7 days'
         FROM partners WHERE workspace_id=$2 AND id=$3 AND user_id IS NULL
           AND status IN ('pending','approved') FOR UPDATE
         ON CONFLICT (partner_id) DO UPDATE
         SET email=excluded.email, digest=excluded.digest, expires_at=excluded.expires_at",
    )
    .bind(auth::digest(&token))
    .bind(actor.workspace_id)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if invite.rows_affected() == 0 {
        return Err(Error::not_found(
            "Select a partner who has not accepted an invitation.",
        ));
    }
    audit(&mut tx, &actor, "partner.invited", id).await?;
    tx.commit().await?;
    Ok(Json(json!({ "token": token })))
}

#[derive(Deserialize)]
pub(super) struct Claim {
    token: String,
}

pub(super) async fn claim(
    State(state): State<AppState>,
    actor: Actor,
    Json(form): Json<Claim>,
) -> Result<Json<Membership>, Error> {
    actor.session_only()?;
    let mut tx = state.db.begin().await?;
    // Lock in the same order as the issuer so a replacement invalidates the previous link.
    let digest = auth::digest(&form.token);
    let partner: Option<Uuid> = sqlx::query_scalar(
        "SELECT p.id FROM partners p
         JOIN partner_invitations i ON (i.workspace_id,i.partner_id)=(p.workspace_id,p.id)
         JOIN users u ON u.id=$1 AND lower(u.email)=lower(p.email)
         WHERE i.digest=$2 AND p.user_id IS NULL AND p.email=i.email
           AND p.status IN ('pending','approved')
         FOR UPDATE OF p",
    )
    .bind(actor.user_id)
    .bind(&digest)
    .fetch_optional(&mut *tx)
    .await?;
    let invalid = || {
        Error::forbidden(
            "Sign in with the email on your invitation or request a new link from the program owner.",
        )
    };
    let id = partner.ok_or_else(invalid)?;
    let claimed = sqlx::query_as::<_, Membership>(
        "WITH used AS (
             DELETE FROM partner_invitations WHERE partner_id=$1 AND digest=$2 AND expires_at>now()
             RETURNING workspace_id,partner_id
         )
         UPDATE partners p SET user_id=$3 FROM used
         WHERE (p.workspace_id,p.id)=(used.workspace_id,used.partner_id)
         RETURNING p.id,p.status",
    )
    .bind(id)
    .bind(digest)
    .bind(actor.user_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(invalid)?;
    super::record_partner_action(&mut tx, &actor, claimed.id, "partner.claimed").await?;
    tx.commit().await?;
    Ok(Json(claimed))
}
