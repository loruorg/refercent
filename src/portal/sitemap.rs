use axum::{
    extract::{Query, State},
    http::header,
    response::{IntoResponse, Response},
};
use serde::Deserialize;

use crate::{AppState, Error};

const PAGE_SIZE: i64 = 50_000;
const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>"#;
const NAMESPACE: &str = "http://www.sitemaps.org/schemas/sitemap/0.9";

#[derive(Deserialize)]
pub(super) struct Options {
    page: Option<u32>,
}

pub(super) async fn serve(
    State(state): State<AppState>,
    Query(options): Query<Options>,
) -> Result<Response, Error> {
    let site = super::public::escape(&state.site_url);
    let mut xml = String::from(XML);
    let workspaces = super::directory::public_workspaces(&state.db).await?;
    let total = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM programs WHERE active AND public AND workspace_id=ANY($1)",
    )
    .bind(&workspaces)
    .fetch_one(&state.db)
    .await?;
    if options.page.is_none() && total > PAGE_SIZE {
        xml.push_str(&format!(r#"<sitemapindex xmlns="{NAMESPACE}">"#));
        for n in 1..=(total + PAGE_SIZE - 1) / PAGE_SIZE {
            xml.push_str(&format!(
                "<sitemap><loc>{site}/programs/sitemap.xml?page={n}</loc></sitemap>"
            ));
        }
        xml.push_str("</sitemapindex>");
    } else {
        let page = i64::from(options.page.unwrap_or(1));
        let offset = (page - 1) * PAGE_SIZE;
        if page < 1 || (options.page.is_some() && offset >= total) {
            return Err(Error::not_found(
                "Open the program sitemap without a page number.",
            ));
        }
        let slugs = sqlx::query_scalar::<_, String>(
            "SELECT slug FROM programs WHERE active AND public AND workspace_id=ANY($3) ORDER BY slug LIMIT $1 OFFSET $2",
        )
        .bind(PAGE_SIZE)
        .bind(offset)
        .bind(&workspaces)
        .fetch_all(&state.db)
        .await?;
        xml.push_str(&format!(r#"<urlset xmlns="{NAMESPACE}">"#));
        for slug in slugs {
            let slug = super::public::escape(&slug);
            xml.push_str(&format!("<url><loc>{site}/programs/{slug}</loc></url>"));
        }
        xml.push_str("</urlset>");
    }
    Ok((
        [(header::CONTENT_TYPE, "application/xml; charset=utf-8")],
        xml,
    )
        .into_response())
}
