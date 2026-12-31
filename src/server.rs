use super::*;
use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, Method, header},
    middleware::{self, Next},
    routing::get,
};
use std::{env, sync::Arc, time::Duration};
use tower_http::{
    cors::CorsLayer,
    services::{ServeDir, ServeFile},
};

fn origin(name: &str, default: &str) -> Result<String, Error> {
    let raw = env::var(name).unwrap_or_else(|_| default.to_owned());
    let url =
        url::Url::parse(&raw).map_err(|_| Error::bad(format!("Set {name} to a valid origin.")))?;
    if url.origin().ascii_serialization() != raw.trim_end_matches('/')
        || !(url.scheme() == "https"
            || (url.scheme() == "http"
                && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))))
    {
        return Err(Error::bad(format!(
            "Use HTTPS or a loopback address for {name}."
        )));
    }
    Ok(url.origin().ascii_serialization())
}

async fn policy(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let track = req.uri().path() == "/api/track";
    if !track
        && !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS)
        && req
            .headers()
            .get(header::ORIGIN)
            .is_some_and(|o| o != state.site_url.as_str() && o != state.api_url.as_str())
    {
        return Error::forbidden("Use the application origin for this request.").into_response();
    }
    let mut response = if track && req.method() == Method::OPTIONS {
        StatusCode::NO_CONTENT.into_response()
    } else {
        next.run(req).await
    };
    let h = response.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if track {
        h.remove(header::ACCESS_CONTROL_ALLOW_CREDENTIALS);
        h.insert(
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            HeaderValue::from_static("*"),
        );
        h.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("POST, OPTIONS"),
        );
        h.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("Content-Type"),
        );
    }
    response
}

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let site_url = origin("SITE_URL", "http://localhost:8080")?;
    let api_url = origin("API_URL", &site_url)?;
    let key = hex::decode(
        env::var("ENCRYPTION_KEY")
            .map_err(|_| "Set ENCRYPTION_KEY to a random 32-byte hex string.")?,
    )
    .map_err(|_| "ENCRYPTION_KEY must be hexadecimal.")?
    .try_into()
    .map_err(|_| "ENCRYPTION_KEY must contain 32 bytes.")?;
    billing::validate_config()?;
    let db = sqlx::postgres::PgPoolOptions::new()
        .max_connections(16)
        .connect(
            &env::var("DATABASE_URL")
                .map_err(|_| "Set DATABASE_URL to the PostgreSQL connection URL.")?,
        )
        .await
        .map_err(|_| "Cannot connect to PostgreSQL. Check DATABASE_URL.")?;
    sqlx::migrate!().run(&db).await?;
    let state = AppState {
        db,
        key,
        site_url,
        api_url,
        http: reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .build()?,
        login_slots: Arc::new(tokio::sync::Semaphore::new(4)),
    };
    let app = router(state)?;
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

pub fn router(state: AppState) -> Result<Router, Error> {
    let cors = CorsLayer::new()
        .allow_origin(
            state
                .site_url
                .parse::<HeaderValue>()
                .map_err(|_| Error::bad("Check SITE_URL."))?,
        )
        .allow_credentials(true)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
        ])
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION]);
    let routes = Router::new()
        .route(
            "/health",
            get(|State(state): State<AppState>| async move {
                sqlx::query("SELECT 1").execute(&state.db).await?;
                Ok::<_, Error>(Json(serde_json::json!({"status":"ok"})))
            }),
        )
        .merge(auth::routes())
        .merge(management::routes())
        .merge(ledger::routes())
        .merge(connectors::routes())
        .merge(portal::routes())
        .merge(billing::routes())
        .layer(cors)
        .layer(middleware::from_fn_with_state(state.clone(), policy))
        .with_state(state);
    let app = Router::new().fallback_service(
        ServeDir::new("web/dist").not_found_service(ServeFile::new("web/dist/404.html")),
    );

    Ok(routes.fallback_service(app.layer(middleware::from_fn(page_paths))))
}
async fn page_paths(mut req: Request, next: Next) -> Response {
    let path = req.uri().path().trim_end_matches('/');
    if !path.is_empty()
        && !path.contains('.')
        && !path.starts_with("/api/")
        && !path.starts_with("/r/")
        && !path.starts_with("/webhooks/")
        && !path.starts_with("/billing/")
        && path != "/health"
        && let Ok(uri) = format!("{path}.html").parse()
    {
        *req.uri_mut() = uri;
    }
    next.run(req).await
}
