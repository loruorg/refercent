use crate::{AppState, server, token};
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header, request::Builder},
    response::Response,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::Arc;
use tokio::sync::Semaphore;
use tower::ServiceExt;
use url::Url;

const SITE: &str = "https://site.example.org";
const MERCHANT: &str = "https://store.example.org";

#[derive(Clone)]
struct Client {
    app: Router,
    auth: Option<(header::HeaderName, String)>,
}

impl Client {
    fn new(db: PgPool) -> Self {
        let app = server::router(AppState {
            db,
            key: [6; 32],
            site_url: SITE.to_owned(),
            api_url: "https://api.example.org".to_owned(),
            http: reqwest::Client::new(),
            login_slots: Arc::new(Semaphore::new(4)),
        })
        .unwrap();
        Self { app, auth: None }
    }

    async fn send(&self, builder: Builder, body: Value, expected: StatusCode) -> Response {
        let builder = match &self.auth {
            Some((name, value)) => builder.header(name, value),
            None => builder,
        };
        let request = builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .unwrap();
        let route = format!("{} {}", request.method(), request.uri().path());
        let response = self.app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), expected, "{route}");
        response
    }

    async fn request(&self, method: &str, path: &str, body: Value, expected: StatusCode) -> Value {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::ORIGIN, SITE);
        let response = self.send(request, body, expected).await;
        if expected == StatusCode::NO_CONTENT {
            return Value::Null;
        }
        json_body(response).await
    }

    async fn get(&self, path: &str) -> Value {
        self.request("GET", path, Value::Null, StatusCode::OK).await
    }

    async fn post(&self, path: &str, body: Value) -> Value {
        self.request("POST", path, body, StatusCode::OK).await
    }

    async fn signup(&self, name: &str) -> Self {
        let form = credentials(name);
        self.session("/api/signup", &form).await
    }

    async fn session(&self, path: &str, form: &Value) -> Self {
        let response = self
            .send(
                Request::post(path).header(header::ORIGIN, SITE),
                form.clone(),
                StatusCode::OK,
            )
            .await;
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
        for flag in ["HttpOnly", "SameSite=Lax", "Secure"] {
            assert!(cookie.contains(flag));
        }
        let session = cookie.split_once(';').unwrap().0.to_owned();
        let profile = json_body(response).await;
        assert_eq!(profile["role"], "owner");
        assert!(profile.get("password_hash").is_none());
        Self {
            app: self.app.clone(),
            auth: Some((header::COOKIE, session)),
        }
    }

    async fn create_program(&self) -> Value {
        self.post(
            "/api/programs",
            json!({
                "name":"Market","slug":"market","website":MERCHANT,"currency":"USD",
                "commission_bps":2500,"hold_days":0,"min_payout":500,"public":true,
                "terms":"No self-referrals."
            }),
        )
        .await
    }

    async fn create_partner(&self, program: &Value) -> Value {
        self.post(
            "/api/partners",
            json!({
                "program_id":program["id"],"name":"Editor","email":"editor@example.org",
                "code":"editor","coupon":"SAVE","notes":"Private instruction"
            }),
        )
        .await
    }
}

fn credentials(name: &str) -> Value {
    json!({"name":name,"email":format!("{name}@example.org"),"password":token()})
}

async fn json_body(response: Response) -> Value {
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn id(value: &Value) -> &str {
    value["id"].as_str().unwrap()
}

#[sqlx::test(migrations = "./migrations")]
async fn login_logout_origin_checks_and_key_revocation(db: PgPool) {
    let browser = Client::new(db);
    let options = Request::builder()
        .method("OPTIONS")
        .uri("/api/login")
        .header(header::ORIGIN, SITE)
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST");
    let response = browser.send(options, Value::Null, StatusCode::OK).await;
    assert_eq!(
        response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
        SITE
    );
    assert_eq!(
        response.headers()[header::ACCESS_CONTROL_ALLOW_CREDENTIALS],
        "true"
    );
    browser
        .request("GET", "/api/me", Value::Null, StatusCode::UNAUTHORIZED)
        .await;
    let form = credentials("owner");
    let owner = browser.session("/api/signup", &form).await;
    owner
        .send(
            Request::post("/api/logout").header(header::ORIGIN, MERCHANT),
            json!({}),
            StatusCode::FORBIDDEN,
        )
        .await;
    let profile = owner.get("/api/me").await;
    owner.post("/api/logout", json!({})).await;
    owner
        .request("GET", "/api/me", Value::Null, StatusCode::UNAUTHORIZED)
        .await;
    let owner = browser.session("/api/login", &form).await;
    assert_eq!(
        profile["workspace_id"],
        owner.get("/api/me").await["workspace_id"]
    );
    let key = owner.post("/api/keys", json!({"name":"Test API"})).await;
    let client = Client {
        app: browser.app.clone(),
        auth: Some((
            header::AUTHORIZATION,
            format!("Bearer {}", key["key"].as_str().unwrap()),
        )),
    };
    assert_eq!(client.get("/api/programs").await, json!([]));
    client
        .request("GET", "/api/keys", Value::Null, StatusCode::FORBIDDEN)
        .await;
    let keys = owner.get("/api/keys").await;
    assert_eq!(keys[0]["id"], key["id"]);
    assert!(keys[0].get("key").is_none());
    owner
        .request(
            "DELETE",
            &format!("/api/keys/{}", id(&key)),
            Value::Null,
            StatusCode::OK,
        )
        .await;
    client
        .request(
            "GET",
            "/api/programs",
            Value::Null,
            StatusCode::UNAUTHORIZED,
        )
        .await;
}

#[sqlx::test(migrations = "./migrations")]
async fn team_links_expire_and_can_be_revoked_before_signup(db: PgPool) {
    let browser = Client::new(db.clone());
    let owner = browser.signup("owner").await;
    let request = json!({"email":"invitee@example.org","role":"admin"});
    let revoked = owner.post("/api/team", request.clone()).await;
    let path = format!("/api/team/invitations/{}", id(&revoked));
    owner
        .request("DELETE", &path, Value::Null, StatusCode::OK)
        .await;
    let expired = owner.post("/api/team", request).await;
    sqlx::query("UPDATE team_invitations SET expires_at=now() WHERE id=$1::text::uuid")
        .bind(id(&expired))
        .execute(&db)
        .await
        .unwrap();
    let invitee = browser.signup("invitee").await;
    for token in [revoked, expired] {
        invitee
            .request("POST", "/api/team/claim", token, StatusCode::FORBIDDEN)
            .await;
    }
    assert_eq!(owner.get("/api/team/invitations").await, json!([]));
}

#[sqlx::test(migrations = "./migrations")]
async fn roles_follow_membership_and_cannot_cross_workspaces(db: PgPool) {
    let browser = Client::new(db);
    let owner = browser.signup("owner").await;
    let colleague = browser.signup("colleague").await;
    let profile = owner.get("/api/me").await;
    let workspace = json!({"workspace_id":profile["workspace_id"]});
    let program = owner.create_program().await;
    let partner = owner.create_partner(&program).await;
    let program_path = format!("/api/programs/{}", id(&program));
    let partner_path = format!("/api/partners/{}", id(&partner));
    assert_eq!(colleague.get("/api/partners").await, json!([]));
    colleague
        .request(
            "PATCH",
            &program_path,
            json!({"active":false}),
            StatusCode::NOT_FOUND,
        )
        .await;
    colleague
        .request(
            "PATCH",
            &partner_path,
            json!({"status":"suspended"}),
            StatusCode::NOT_FOUND,
        )
        .await;
    colleague
        .request(
            "POST",
            "/api/switch",
            workspace.clone(),
            StatusCode::NOT_FOUND,
        )
        .await;
    let input = json!({"email":"colleague@example.org","role":"viewer"});
    let old = owner.post("/api/team", input.clone()).await;
    let invitation = owner.post("/api/team", input).await;
    let pending = owner.get("/api/team/invitations").await;
    assert_eq!(pending[0]["id"], invitation["id"]);
    assert!(pending[0].get("digest").is_none() && pending[0].get("token").is_none());
    colleague
        .request(
            "POST",
            "/api/switch",
            workspace.clone(),
            StatusCode::NOT_FOUND,
        )
        .await;
    colleague
        .request("POST", "/api/team/claim", old, StatusCode::FORBIDDEN)
        .await;
    owner
        .request(
            "POST",
            "/api/team/claim",
            invitation.clone(),
            StatusCode::FORBIDDEN,
        )
        .await;
    let membership = colleague.post("/api/team/claim", invitation.clone()).await;
    colleague
        .request("POST", "/api/team/claim", invitation, StatusCode::FORBIDDEN)
        .await;
    assert_eq!(owner.get("/api/team/invitations").await, json!([]));
    assert_eq!(
        colleague.post("/api/switch", workspace).await["role"],
        "viewer"
    );
    let contacts = colleague.get("/api/partners").await;
    assert_eq!(contacts[0]["id"], partner["id"]);
    for field in ["email", "notes", "application", "payout_address"] {
        assert!(contacts[0].get(field).is_none());
    }
    let sale = json!({"order_id":"order-1","code":"editor","amount":2000,"currency":"USD"});
    colleague
        .request(
            "POST",
            "/api/conversions",
            sale.clone(),
            StatusCode::FORBIDDEN,
        )
        .await;
    colleague
        .request(
            "GET",
            "/api/balances.csv",
            Value::Null,
            StatusCode::FORBIDDEN,
        )
        .await;
    owner
        .post(
            "/api/team",
            json!({"email":"colleague@example.org","role":"finance"}),
        )
        .await;
    colleague
        .request(
            "PATCH",
            &program_path,
            json!({"active":false}),
            StatusCode::FORBIDDEN,
        )
        .await;
    colleague
        .request("GET", "/api/team", Value::Null, StatusCode::FORBIDDEN)
        .await;
    let order = colleague.post("/api/conversions", sale).await;
    assert_eq!(order["commission"], 500);
    owner
        .request(
            "DELETE",
            &format!("/api/team/{}", membership["user_id"].as_str().unwrap()),
            Value::Null,
            StatusCode::OK,
        )
        .await;
    colleague
        .request(
            "GET",
            "/api/partners",
            Value::Null,
            StatusCode::UNAUTHORIZED,
        )
        .await;
    assert_eq!(owner.get("/api/partners").await[0]["status"], "approved");
}

#[sqlx::test(migrations = "./migrations")]
async fn invitation_tracking_commission_and_partner_statement(db: PgPool) {
    let browser = Client::new(db);
    let owner = browser.signup("owner").await;
    let editor = browser.signup("editor").await;
    let program = owner.create_program().await;
    let partner = owner.create_partner(&program).await;
    let invitation = format!("/api/partners/{}/invite", id(&partner));
    let portal = format!("/api/portal/{}", id(&partner));
    let replaced = owner.post(&invitation, json!({})).await;
    let valid = owner.post(&invitation, json!({})).await;
    editor
        .request("POST", "/api/portal/claim", replaced, StatusCode::FORBIDDEN)
        .await;
    owner
        .request(
            "POST",
            "/api/portal/claim",
            valid.clone(),
            StatusCode::FORBIDDEN,
        )
        .await;
    let claim = editor.post("/api/portal/claim", valid.clone()).await;
    assert_eq!(claim["id"], partner["id"]);
    editor
        .request("POST", "/api/portal/claim", valid, StatusCode::FORBIDDEN)
        .await;
    owner
        .request("GET", &portal, Value::Null, StatusCode::NOT_FOUND)
        .await;
    editor
        .request(
            "PUT",
            &format!("{portal}/payout"),
            json!({"payout_method":"paypal","payout_address":"pay@example.org"}),
            StatusCode::NO_CONTENT,
        )
        .await;
    let target = browser
        .send(
            Request::get("/r/editor?path=%2Fproduct&sub_id=article"),
            Value::Null,
            StatusCode::TEMPORARY_REDIRECT,
        )
        .await;
    let target = Url::parse(target.headers()[header::LOCATION].to_str().unwrap()).unwrap();
    assert_eq!(target.origin().ascii_serialization(), MERCHANT);
    assert_eq!(target.path(), "/product");
    let query = target
        .query_pairs()
        .into_owned()
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(query["ref"], "editor");
    let visit = browser
        .send(
            Request::post("/api/track").header(header::ORIGIN, MERCHANT),
            json!({"code":"editor","sub_id":"social"}),
            StatusCode::OK,
        )
        .await;
    assert_eq!(visit.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
    assert!(
        !visit
            .headers()
            .contains_key(header::ACCESS_CONTROL_ALLOW_CREDENTIALS)
    );
    let sale=owner.post("/api/conversions",json!({
        "order_id":"private-order","click_id":query["rc_click"],"amount":4000,"currency":"USD"
    })).await;
    assert_eq!(sale["commission"], 1000);
    assert_eq!(editor.get(&portal).await["balance"]["pending"], 1000);
    editor
        .request(
            "GET",
            &format!("/api/conversions/{}", id(&sale)),
            Value::Null,
            StatusCode::NOT_FOUND,
        )
        .await;
    owner
        .post(
            &format!("/api/commissions/{}/approve", id(&sale)),
            json!({}),
        )
        .await;
    assert_eq!(owner.get("/api/balances").await[0]["payable"], 1000);
    let file = owner
        .send(
            Request::get("/api/balances.csv?format=paypal&currency=USD"),
            Value::Null,
            StatusCode::OK,
        )
        .await;
    let contents = to_bytes(file.into_body(), 4096).await.unwrap();
    assert!(
        std::str::from_utf8(&contents)
            .unwrap()
            .contains(",10.00,USD,")
    );
    let payout = owner
        .post(
            "/api/payouts",
            json!({
                "partner_id":partner["id"],"amount":1000,"reference":"private-reference"
            }),
        )
        .await;
    let details = editor.get(&portal).await;
    assert_eq!(details["balance"]["paid"], 1000);
    assert_eq!(details["balance"]["payable"], 0);
    assert_eq!(details["channels"][0]["sub_id"], "article");
    assert_eq!(details["traffic"]["clicks"], 2);
    for private in ["private-order", "private-reference", "Private instruction"] {
        assert!(!details.to_string().contains(private));
    }
    let path = format!("{portal}/statements/{}", id(&payout));
    let statement = editor.get(&path).await;
    assert_eq!(statement[0]["id"], sale["id"]);
    assert_eq!(statement[0]["amount"], 1000);
    crate::billing::HOSTED
        .scope((), async {
            assert_eq!(editor.get("/api/portal").await[0]["active"], false);
            let history = editor.get(&portal).await;
            assert_eq!(history["partner"]["active"], false);
            assert_eq!(history["balance"]["paid"], 1000);
            assert_eq!(history["creatives"], json!([]));
            assert_eq!(editor.get(&path).await, statement);
            editor
                .request(
                    "PUT",
                    &format!("{portal}/payout"),
                    json!({"payout_method":"wise","payout_address":"new@example.org"}),
                    StatusCode::NO_CONTENT,
                )
                .await;
        })
        .await;
    owner
        .request("GET", &path, Value::Null, StatusCode::NOT_FOUND)
        .await;
    owner
        .request(
            "PATCH",
            &format!("/api/programs/{}", id(&program)),
            json!({"currency":"EUR"}),
            StatusCode::CONFLICT,
        )
        .await;
    owner
        .request(
            "PATCH",
            &format!("/api/partners/{}", id(&partner)),
            json!({"status":"suspended"}),
            StatusCode::OK,
        )
        .await;
    browser
        .request("GET", "/r/editor", Value::Null, StatusCode::NOT_FOUND)
        .await;
}

#[sqlx::test(migrations = "./migrations")]
async fn only_paid_workspaces_can_publish_and_track_on_the_hosted_service(db: PgPool) {
    let browser = Client::new(db.clone());
    let owner = browser.signup("merchant").await;
    let program = owner.create_program().await;
    owner.create_partner(&program).await;
    let paid = browser.signup("second").await;
    paid.post(
        "/api/programs",
        json!({
            "name":"Store","slug":"store","website":MERCHANT,"currency":"USD",
            "commission_bps":1000,"public":true,"tiers":[{"sales":5,"commission_bps":1500}]
        }),
    )
    .await;
    for (slug, age) in [("market", 31), ("store", 1)] {
        sqlx::query(
            "WITH o AS (
                INSERT INTO billing_orders(id,workspace_id,provider,plan,amount,days,max_programs,checkout_expires)
                SELECT $1,workspace_id,'turmite','standard',500,30,1,now() FROM programs WHERE slug=$2
                RETURNING id)
             INSERT INTO billing_receipts(id,order_id,provider,invoice_id,plan,max_programs,amount,starts_at,ends_at)
             SELECT $3,id,'turmite',$2,'standard',1,500,
                    now()-make_interval(days=>$4),now()+make_interval(days=>30-$4) FROM o",
        )
        .bind(uuid::Uuid::now_v7())
        .bind(slug)
        .bind(uuid::Uuid::now_v7())
        .bind(age)
        .execute(&db)
        .await
        .unwrap();
    }
    crate::billing::HOSTED
        .scope((), async {
            let directory = browser.get("/api/directory").await;
            assert_eq!(directory.as_array().unwrap().len(), 1);
            assert_eq!(directory[0]["slug"], "store");
            assert!(directory[0].get("workspace_id").is_none());
            let listing = browser.get("/api/directory/store").await;
            assert_eq!(listing["tiers"][0]["sales"], 5);
            assert!(listing.get("workspace_id").is_none());
            for path in ["/api/directory/market", "/programs/market"] {
                browser
                    .send(Request::get(path), Value::Null, StatusCode::NOT_FOUND)
                    .await;
            }
            let xml = browser
                .send(
                    Request::get("/programs/sitemap.xml"),
                    Value::Null,
                    StatusCode::OK,
                )
                .await;
            let xml = to_bytes(xml.into_body(), 8192).await.unwrap();
            let text = std::str::from_utf8(&xml).unwrap();
            assert!(text.contains("/programs/store"));
            assert!(!text.contains("/programs/market"));
            let apply = "/api/directory/market/apply";
            let form = json!({"accept_terms":true,"terms":"No self-referrals."});
            browser
                .request("POST", apply, form.clone(), StatusCode::UNAUTHORIZED)
                .await;
            paid.request("POST", apply, form, StatusCode::NOT_FOUND)
                .await;
            browser
                .request(
                    "POST",
                    "/api/track",
                    json!({"code":"editor"}),
                    StatusCode::NOT_FOUND,
                )
                .await;
            let response = browser
                .send(
                    Request::get("/r/editor?path=%2Fp%3Fx%3D1%26ref%3Dother%26rc_click%3D123"),
                    Value::Null,
                    StatusCode::TEMPORARY_REDIRECT,
                )
                .await;
            assert_eq!(
                response.headers()[header::LOCATION],
                format!("{MERCHANT}/p?x=1")
            );
            assert!(!response.headers().contains_key(header::SET_COOKIE));
            assert_eq!(
                sqlx::query_scalar::<_, i64>("SELECT count(*) FROM clicks")
                    .fetch_one(&db)
                    .await
                    .unwrap(),
                0
            );
            owner
                .request(
                    "PATCH",
                    &format!("/api/programs/{}", id(&program)),
                    json!({"active":false}),
                    StatusCode::OK,
                )
                .await;
        })
        .await;
}
