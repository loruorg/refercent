use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::Deserialize;
use url::Url;
use uuid::Uuid;

use super::{Document, Documents};
use crate::{Actor, AppState, Error, audit, billing};

pub(super) async fn list(State(state): State<AppState>, actor: Actor) -> Result<Documents, Error> {
    let entries = sqlx::query_scalar(
        "SELECT to_jsonb(c) - 'workspace_id' FROM creatives c WHERE workspace_id=$1 ORDER BY id DESC",
    )
    .bind(actor.workspace_id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(entries))
}

#[derive(Deserialize)]
pub(super) struct Creative {
    program_id: Uuid,
    title: String,
    url: String,
    #[serde(default)]
    description: String,
}

fn resource_url(input: &str) -> Result<Url, Error> {
    let invalid = || Error::bad("Enter an HTTPS link without a username or password.");
    let url = Url::parse(input.trim()).map_err(|_| invalid())?;
    if url.scheme() != "https"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.as_str().len() > 2048
    {
        return Err(invalid());
    }
    Ok(url)
}

pub(super) async fn create(
    State(state): State<AppState>,
    actor: Actor,
    Json(form): Json<Creative>,
) -> Result<Document, Error> {
    actor.require(&["owner", "admin"])?;
    let title = form.title.trim();
    if title.is_empty() || title.chars().count() > 120 || form.description.chars().count() > 1000 {
        return Err(Error::bad(
            "Enter a title of up to 120 characters and a description of up to 1,000 characters.",
        ));
    }
    let url = resource_url(&form.url)?;
    billing::require_access(&state.db, actor.workspace_id).await?;
    let mut tx = state.db.begin().await?;
    let id = Uuid::now_v7();
    let entry = sqlx::query_scalar(
        "INSERT INTO creatives (id,workspace_id,program_id,title,url,description)
         SELECT $1,workspace_id,id,$2,$3,$4 FROM programs WHERE workspace_id=$5 AND id=$6
         RETURNING to_jsonb(creatives) - 'workspace_id'",
    )
    .bind(id)
    .bind(title)
    .bind(url.as_str())
    .bind(form.description.trim())
    .bind(actor.workspace_id)
    .bind(form.program_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| Error::not_found("Select a program in this workspace."))?;
    audit(&mut tx, &actor, "creative.created", id).await?;
    tx.commit().await?;
    Ok(Json(entry))
}

pub(super) async fn remove(
    State(state): State<AppState>,
    actor: Actor,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Error> {
    actor.require(&["owner", "admin"])?;
    billing::require_access(&state.db, actor.workspace_id).await?;
    let mut tx = state.db.begin().await?;
    let deleted = sqlx::query("DELETE FROM creatives WHERE workspace_id=$1 AND id=$2")
        .bind(actor.workspace_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if deleted.rows_affected() > 0 {
        audit(&mut tx, &actor, "creative.removed", id).await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::resource_url;

    #[test]
    fn allow_only_safe_resource_links() {
        assert!(resource_url("https://example.com/banner.png?size=2").is_ok());
        for url in [
            "javascript:alert(1)",
            "//example.com",
            "data:text/html,example",
            "http://example.com",
            "https://example.com@other.test",
            "https://name:pass@other.test",
        ] {
            assert!(resource_url(url).is_err());
        }
    }
}
