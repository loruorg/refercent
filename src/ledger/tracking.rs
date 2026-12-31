use crate::{AppState, Error, billing};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Redirect, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use url::Url;
use uuid::Uuid;

#[derive(Deserialize)]
pub(super) struct Touch {
    code: String,
    visitor_id: Option<Uuid>,
    sub_id: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct Link {
    path: Option<String>,
    sub_id: Option<String>,
}

struct Visit {
    website: String,
    attribution: Option<Attribution>,
}

struct Attribution {
    id: Uuid,
    visitor: Uuid,
    days: i32,
}

fn valid_sub_id(id: &str) -> bool {
    id.len() <= 100
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn is_bot(headers: &HeaderMap) -> bool {
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    [
        "bot",
        "spider",
        "crawler",
        "facebookexternalhit",
        "preview",
        "slurp",
    ]
    .iter()
    .any(|term| ua.contains(term))
        || ["purpose", "sec-purpose"].iter().any(|key| {
            headers
                .get(*key)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.contains("prefetch"))
        })
}

fn inactive() -> Error {
    Error::not_found("This referral link is inactive. Ask the partner for a new link.")
}

async fn visit(db: &PgPool, headers: &HeaderMap, touch: &Touch) -> Result<Visit, Error> {
    let sub_id = touch.sub_id.as_deref().unwrap_or_default();
    if !valid_sub_id(sub_id) {
        return Err(Error::bad(
            "Use up to 100 letters, digits, dots, hyphens or underscores for the channel.",
        ));
    }
    super::check_id(&touch.code)?;
    let mut tx = db.begin().await?;
    let (partner, workspace, program, days, website): (Uuid, Uuid, Uuid, i32, String) =
        sqlx::query_as(
            "SELECT p.id,p.workspace_id,p.program_id,g.cookie_days,g.website
             FROM partners p JOIN programs g ON (g.workspace_id,g.id)=(p.workspace_id,p.program_id)
             WHERE p.code=$1 AND p.status='approved' AND g.active FOR SHARE",
        )
        .bind(touch.code.trim().to_ascii_lowercase())
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(inactive)?;
    if !billing::can_track(&mut tx, workspace).await? {
        tx.commit().await?;
        return Ok(Visit {
            website,
            attribution: None,
        });
    }
    let visitor = touch
        .visitor_id
        .filter(|id| !id.is_nil())
        .unwrap_or_else(Uuid::now_v7);
    let id = sqlx::query_scalar(
        "INSERT INTO clicks(id,workspace_id,program_id,partner_id,visitor_id,sub_id,bot)
         VALUES ($1,$2,$3,$4,$5,$6,$7)
         ON CONFLICT (partner_id,visitor_id,sub_id,bot,minute)
         DO UPDATE SET visitor_id=excluded.visitor_id RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(workspace)
    .bind(program)
    .bind(partner)
    .bind(visitor)
    .bind(sub_id)
    .bind(is_bot(headers))
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Visit {
        attribution: Some(Attribution { id, visitor, days }),
        website,
    })
}

pub(super) async fn track(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(touch): Json<Touch>,
) -> Result<Json<Value>, Error> {
    let visit = visit(&state.db, &headers, &touch)
        .await?
        .attribution
        .ok_or_else(inactive)?;
    Ok(Json(json!({
        "click_id":visit.id,
        "visitor_id":visit.visitor,
        "cookie_days":visit.days,
        "code":touch.code,
    })))
}

fn landing_page(website: &str, path: Option<&str>) -> Result<Url, Error> {
    let invalid = || Error::bad("Use a path on the program website that starts with a slash.");
    let base = Url::parse(website).map_err(|_| invalid())?;
    if !matches!(base.scheme(), "http" | "https")
        || !base.has_host()
        || !base.username().is_empty()
        || base.password().is_some()
    {
        return Err(invalid());
    }
    let Some(path) = path else { return Ok(base) };
    if path.len() > 2048
        || !path.starts_with('/')
        || path.starts_with("//")
        || path.contains('\\')
        || path.chars().any(char::is_control)
    {
        return Err(invalid());
    }
    let url = base.join(path).map_err(|_| invalid())?;
    if url.origin() != base.origin() {
        return Err(invalid());
    }
    Ok(url)
}

pub(super) async fn redirect(
    State(state): State<AppState>,
    Path(code): Path<String>,
    Query(link): Query<Link>,
    headers: HeaderMap,
) -> Result<Response, Error> {
    let visitor_id = headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            v.split(';')
                .find_map(|s| s.trim().strip_prefix("rc_visitor="))
        })
        .and_then(|id| id.parse().ok());
    let touch = Touch {
        code,
        visitor_id,
        sub_id: link.sub_id,
    };
    let visit = visit(&state.db, &headers, &touch).await?;
    let mut url = landing_page(&visit.website, link.path.as_deref())?;
    let mut pairs = url
        .query_pairs()
        .filter(|(name, _)| {
            !matches!(
                name.as_ref(),
                "ref" | "via" | "rc_click" | "rc_visitor" | "rc_days"
            )
        })
        .map(|(name, value)| (name.into_owned(), value.into_owned()))
        .collect::<Vec<_>>();
    if let Some(click) = &visit.attribution {
        pairs.extend([
            ("ref".to_owned(), touch.code),
            ("rc_click".to_owned(), click.id.to_string()),
            ("rc_visitor".to_owned(), click.visitor.to_string()),
            ("rc_days".to_owned(), click.days.to_string()),
        ]);
    }
    url.set_query(None);
    if !pairs.is_empty() {
        url.query_pairs_mut().extend_pairs(pairs);
    }
    let mut response = Redirect::temporary(url.as_str()).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    let Some(click) = visit.attribution else {
        return Ok(response);
    };
    let cookie = format!(
        "rc_visitor={}; Max-Age={}; Path=/r/; HttpOnly; SameSite=Lax; Secure",
        click.visitor,
        click.days * 86400
    );
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie)
            .map_err(|_| Error::bad("Could not save the visit. Open the link again."))?,
    );
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deep_links_keep_the_merchant_origin() {
        for path in [
            "//attacker.test",
            "/\\attacker.test",
            "https://attacker.test",
            "/\n/bad",
        ] {
            assert!(landing_page("https://merchant.test", Some(path)).is_err());
        }
        assert!(landing_page("javascript:void(0)", None).is_err());
        assert_eq!(
            landing_page("https://merchant.test/home", Some("/p?a=1#top"))
                .ok()
                .as_ref()
                .map(Url::as_str),
            Some("https://merchant.test/p?a=1#top")
        );
    }

    #[test]
    fn prefetch_and_crawlers_cannot_earn_commission() {
        let mut headers = HeaderMap::new();
        assert!(!is_bot(&headers));
        headers.insert("sec-purpose", HeaderValue::from_static("prefetch"));
        assert!(is_bot(&headers));
        headers.clear();
        headers.insert(header::USER_AGENT, HeaderValue::from_static("ExampleBot"));
        assert!(is_bot(&headers));
    }
}
