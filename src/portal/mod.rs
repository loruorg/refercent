mod creatives;
mod directory;
mod invitations;
mod overview;
mod public;
mod sitemap;

use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde_json::Value;
use uuid::Uuid;

use crate::{Actor, AppState, Error};

type Document = Json<Value>;
type Documents = Json<Vec<Value>>;

#[derive(sqlx::FromRow, serde::Serialize)]
struct Membership {
    id: Uuid,
    status: String,
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/programs/sitemap.xml", get(sitemap::serve))
        .route("/programs/{slug}", get(public::page))
        .route("/api/directory", get(directory::browse))
        .route("/api/directory/{slug}", get(directory::program))
        .route("/api/directory/{slug}/apply", post(directory::apply))
        .route("/api/partners/{id}/invite", post(invitations::invite))
        .route("/api/portal/claim", post(invitations::claim))
        .route("/api/portal", get(overview::list))
        .route("/api/portal/{id}", get(overview::details))
        .route("/api/portal/{id}/payout", put(overview::payout))
        .route(
            "/api/portal/{id}/statements/{payout}",
            get(overview::statement),
        )
        .route(
            "/api/creatives",
            get(creatives::list).post(creatives::create),
        )
        .route("/api/creatives/{id}", delete(creatives::remove))
}

// A partner can belong to several merchants. The audit entry belongs to the program owner.
async fn record_partner_action(
    conn: &mut sqlx::PgConnection,
    actor: &Actor,
    id: Uuid,
    action: &str,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO audit (id,workspace_id,user_id,action,entity_id)
         SELECT $1,workspace_id,user_id,$2,id FROM partners WHERE id=$3 AND user_id=$4",
    )
    .bind(Uuid::now_v7())
    .bind(action)
    .bind(id)
    .bind(actor.user_id)
    .execute(conn)
    .await?;
    Ok(())
}
