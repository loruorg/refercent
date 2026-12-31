mod recovery;
use crate::{AppState, Error, token};
use argon2::{
    Argon2, PasswordHasher, PasswordVerifier,
    password_hash::{PasswordHash, SaltString, rand_core::OsRng},
};
use axum::{
    Json, Router,
    extract::{FromRequestParts, State},
    http::{HeaderMap, StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

pub struct Actor {
    pub workspace_id: Uuid,
    pub user_id: Uuid,
    pub role: String,
    session: Option<Vec<u8>>,
}
impl Actor {
    pub fn require(&self, roles: &[&str]) -> Result<(), Error> {
        if roles.contains(&self.role.as_str()) {
            Ok(())
        } else {
            Err(Error::forbidden("Ask a workspace owner for access."))
        }
    }
    pub fn session_only(&self) -> Result<(), Error> {
        if self.session.is_some() {
            Ok(())
        } else {
            Err(Error::forbidden(
                "Sign in with your account for this action.",
            ))
        }
    }
}
pub fn digest(s: &str) -> Vec<u8> {
    Sha256::digest(s.as_bytes()).to_vec()
}
fn unauthorized() -> Error {
    Error(StatusCode::UNAUTHORIZED, "Sign in to continue.".into())
}
fn session_cookie(headers: &HeaderMap) -> Option<Vec<u8>> {
    headers
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .find_map(|pair| pair.trim().strip_prefix("rc_session=").map(digest))
}
impl FromRequestParts<AppState> for Actor {
    type Rejection = Error;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Error> {
        let headers = &parts.headers;
        let (query, key, session) = if let Some(value) = headers.get(header::AUTHORIZATION) {
            let key = value
                .to_str()
                .ok()
                .and_then(|s| s.strip_prefix("Bearer "))
                .ok_or_else(unauthorized)?;
            (
                "SELECT m.workspace_id,m.user_id,m.role FROM api_keys k JOIN members m USING(workspace_id,user_id) WHERE k.token_hash=$1",
                digest(key),
                false,
            )
        } else {
            (
                "SELECT m.workspace_id,m.user_id,m.role FROM sessions s JOIN members m USING(workspace_id,user_id) WHERE s.token_hash=$1 AND s.expires_at>now()",
                session_cookie(headers).ok_or_else(unauthorized)?,
                true,
            )
        };
        let (workspace_id, user_id, role) = sqlx::query_as::<_, (Uuid, Uuid, String)>(query)
            .bind(&key)
            .fetch_optional(&state.db)
            .await?
            .ok_or_else(unauthorized)?;
        Ok(Self {
            workspace_id,
            user_id,
            role,
            session: session.then_some(key),
        })
    }
}
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/signup", post(signup))
        .route("/api/login", post(login))
        .route("/api/logout", post(logout))
        .route("/api/me", get(me))
        .route("/api/switch", post(switch))
        .route("/api/password", post(change_password))
        .route("/api/recovery", post(recovery::issue))
        .route("/api/recovery/reset", post(recovery::redeem))
}
#[derive(Deserialize)]
struct Credentials {
    email: String,
    password: String,
    #[serde(default)]
    name: String,
}
pub fn email(raw: &str) -> Result<String, Error> {
    let email = raw.trim().to_ascii_lowercase();
    if email.len() > 254
        || email.chars().any(|c| c.is_whitespace() || c.is_control())
        || !email.split_once('@').is_some_and(|(a, b)| {
            !a.is_empty()
                && b.contains('.')
                && !b.contains('@')
                && !b.starts_with('.')
                && !b.ends_with('.')
        })
    {
        return Err(Error::bad("Enter a valid email address."));
    }
    Ok(email)
}
async fn password(
    state: &AppState,
    value: String,
    verify: Option<String>,
) -> Result<String, Error> {
    if value.len() > 512 || (verify.is_none() && value.chars().count() < 12) {
        return Err(Error::bad(
            "Use at least 12 characters and at most 512 bytes for your password.",
        ));
    }
    let permit = state.login_slots.clone().try_acquire_owned().map_err(|_| {
        Error(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many sign-in requests. Try again later.".into(),
        )
    })?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let hasher = Argon2::default();
        match verify {
            Some(hash) => {
                let parsed =
                    PasswordHash::new(&hash).map_err(|_| Error::internal("Password hash"))?;
                hasher
                    .verify_password(value.as_bytes(), &parsed)
                    .map_err(|_| bad_login())?;
                Ok(hash)
            }
            None => hasher
                .hash_password(value.as_bytes(), &SaltString::generate(&mut OsRng))
                .map(|hash| hash.to_string())
                .map_err(|_| Error::internal("Password hash")),
        }
    })
    .await
    .map_err(|_| Error::internal("Password operation"))?
}
fn bad_login() -> Error {
    Error(
        StatusCode::UNAUTHORIZED,
        "Check your email and password.".into(),
    )
}

async fn signup(
    State(state): State<AppState>,
    Json(c): Json<Credentials>,
) -> Result<Response, Error> {
    let email = email(&c.email)?;
    let name = c.name.trim();
    if name.is_empty() || name.len() > 120 {
        return Err(Error::bad("Enter a name of up to 120 bytes."));
    }
    let hash = password(&state, c.password, None).await?;
    let (user, workspace) = (Uuid::now_v7(), Uuid::now_v7());
    let mut tx = state.db.begin().await?;
    sqlx::query("INSERT INTO users(id,email,name,password_hash) VALUES($1,$2,$3,$4)")
        .bind(user)
        .bind(email)
        .bind(name)
        .bind(&hash)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO workspaces(id,name) VALUES($1,$2)")
        .bind(workspace)
        .bind(name)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO members(workspace_id,user_id,role) VALUES($1,$2,'owner')")
        .bind(workspace)
        .bind(user)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    sign_in(&state, user, workspace, &hash).await
}
async fn login(
    State(state): State<AppState>,
    Json(c): Json<Credentials>,
) -> Result<Response, Error> {
    let account=sqlx::query_as::<_,(Uuid,String,Uuid,bool)>("SELECT u.id,u.password_hash,m.workspace_id,(u.failures>=10 AND coalesce(u.first_failure>now()-interval '15 minutes',false)) FROM users u JOIN members m ON m.user_id=u.id WHERE u.email=$1 ORDER BY (m.role='owner') DESC,m.workspace_id LIMIT 1")
        .bind(email(&c.email)?).fetch_optional(&state.db).await?;
    let Some((user, hash, workspace, blocked)) = account else {
        let _ = password(&state, c.password, None).await;
        return Err(bad_login());
    };
    if blocked {
        return Err(Error(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many failed sign-ins. Wait 15 minutes or use a recovery code.".into(),
        ));
    }
    if let Err(error) = password(&state, c.password, Some(hash.clone())).await {
        if error.0 == StatusCode::UNAUTHORIZED {
            sqlx::query("UPDATE users SET
              failures=CASE WHEN first_failure>now()-interval '15 minutes' THEN failures+1 ELSE 1 END,
              first_failure=CASE WHEN first_failure>now()-interval '15 minutes' THEN first_failure ELSE now() END
              WHERE id=$1 AND password_hash=$2").bind(user).bind(hash).execute(&state.db).await?;
        }
        return Err(error);
    }
    sign_in(&state, user, workspace, &hash).await
}
fn cookie(state: &AppState, token: &str, max_age: u32) -> String {
    let secure = if state.api_url.starts_with("https:") {
        "; Secure"
    } else {
        ""
    };
    format!("rc_session={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}")
}
async fn sign_in(
    state: &AppState,
    user: Uuid,
    workspace: Uuid,
    verified_hash: &str,
) -> Result<Response, Error> {
    let key = token();
    sqlx::query("DELETE FROM sessions WHERE expires_at<=now()")
        .execute(&state.db)
        .await?;
    let mut tx = state.db.begin().await?;
    // A concurrent password reset must also invalidate a sign-in that already checked the old password.
    sqlx::query("UPDATE users SET failures=0,first_failure=NULL WHERE id=$1 AND password_hash=$2 RETURNING id")
        .bind(user).bind(verified_hash).fetch_optional(&mut *tx).await?.ok_or_else(bad_login)?;
    sqlx::query("INSERT INTO sessions(token_hash,user_id,workspace_id) VALUES($1,$2,$3)")
        .bind(digest(&key))
        .bind(user)
        .bind(workspace)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((
        [(header::SET_COOKIE, cookie(state, &key, 2592000))],
        profile(&state.db, user, workspace).await?,
    )
        .into_response())
}
async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, Error> {
    if let Some(key) = session_cookie(&headers) {
        sqlx::query("DELETE FROM sessions WHERE token_hash=$1")
            .bind(key)
            .execute(&state.db)
            .await?;
    }
    Ok((
        [(header::SET_COOKIE, cookie(&state, "", 0))],
        Json(json!({"ok":true})),
    )
        .into_response())
}
async fn profile(db: &PgPool, user: Uuid, workspace: Uuid) -> Result<Json<Value>, Error> {
    Ok(Json(sqlx::query_scalar("SELECT jsonb_build_object('id',u.id,'name',u.name,'email',u.email,'workspace_id',w.id,'workspace_name',w.name,'role',m.role,'workspaces',(SELECT jsonb_agg(jsonb_build_object('id',ws.id,'name',ws.name,'role',ms.role) ORDER BY ws.name) FROM members ms JOIN workspaces ws ON ws.id=ms.workspace_id WHERE ms.user_id=u.id)) FROM users u JOIN members m ON u.id=m.user_id JOIN workspaces w ON w.id=m.workspace_id WHERE u.id=$1 AND w.id=$2")
        .bind(user).bind(workspace).fetch_one(db).await?))
}
async fn me(State(state): State<AppState>, actor: Actor) -> Result<Json<Value>, Error> {
    actor.session_only()?;
    profile(&state.db, actor.user_id, actor.workspace_id).await
}
#[derive(Deserialize)]
struct Switch {
    workspace_id: Uuid,
}
async fn switch(
    State(state): State<AppState>,
    actor: Actor,
    Json(body): Json<Switch>,
) -> Result<Json<Value>, Error> {
    actor.session_only()?;
    sqlx::query("UPDATE sessions SET workspace_id=$1 WHERE token_hash=$2 AND EXISTS(SELECT 1 FROM members WHERE user_id=$3 AND workspace_id=$1) RETURNING user_id")
        .bind(body.workspace_id).bind(actor.session).bind(actor.user_id).fetch_one(&state.db).await?;
    profile(&state.db, actor.user_id, body.workspace_id).await
}
#[derive(Deserialize)]
struct Password {
    current: String,
    password: String,
}
async fn change_password(
    State(state): State<AppState>,
    actor: Actor,
    Json(body): Json<Password>,
) -> Result<StatusCode, Error> {
    actor.session_only()?;
    let old: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id=$1")
        .bind(actor.user_id)
        .fetch_one(&state.db)
        .await?;
    password(&state, body.current, Some(old.clone())).await?;
    let hash = password(&state, body.password, None).await?;
    let mut tx = state.db.begin().await?;
    sqlx::query("UPDATE users SET password_hash=$1,recovery_hash=NULL,failures=0,first_failure=NULL WHERE id=$2 AND password_hash=$3 RETURNING id")
        .bind(hash)
        .bind(actor.user_id)
        .bind(old)
        .fetch_one(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM sessions WHERE user_id=$1 AND token_hash<>$2")
        .bind(actor.user_id)
        .bind(actor.session)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
