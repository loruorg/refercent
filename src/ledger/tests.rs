use super::*;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use serde_json::json;
use sqlx::PgPool;
use tower::ServiceExt;

struct Workspace {
    db: PgPool,
    app: Router,
    id: Uuid,
    partner: Uuid,
    session: String,
}

impl Workspace {
    async fn new(db: PgPool) -> Self {
        let id = Uuid::now_v7();
        let partner = Uuid::now_v7();
        let session = crate::token();
        sqlx::query(
            "WITH w AS (INSERT INTO workspaces(id,name) VALUES($1,'Store')),
               u AS (INSERT INTO users(id,name,email,password_hash)
                      VALUES($2,'Owner','owner@example.org','disabled')),
               m AS (INSERT INTO members(workspace_id,user_id,role) VALUES($1,$2,'owner')),
               s AS (INSERT INTO sessions(workspace_id,user_id,token_hash) VALUES($1,$2,$3)),
               g AS (INSERT INTO programs(id,workspace_id,name,slug,website,currency,commission_bps,hold_days)
                     VALUES ($4,$1,'Store','store','https://example.org','USD',2000,0),
                            ($5,$1,'Euro','euro','https://example.org','EUR',1000,0))
             INSERT INTO partners(id,workspace_id,program_id,name,email,code,coupon,status)
             VALUES($6,$1,$4,'A','a@example.org','alpha','SAVE','approved'),
                   ($7,$1,$4,'B','b@example.org','beta',NULL,'approved'),
                   ($8,$1,$5,'C','c@example.org','euro',NULL,'approved')"
        ).bind(id).bind(Uuid::now_v7()).bind(crate::auth::digest(&session))
            .bind(Uuid::now_v7()).bind(Uuid::now_v7()).bind(partner)
            .bind(Uuid::now_v7()).bind(Uuid::now_v7()).execute(&db).await.unwrap();
        let app = routes().with_state(AppState {
            db: db.clone(),
            key: [0; 32],
            site_url: "https://example.org".into(),
            api_url: "https://example.org".into(),
            http: reqwest::Client::new(),
            login_slots: std::sync::Arc::new(tokio::sync::Semaphore::new(1)),
        });
        Self {
            db,
            app,
            id,
            partner,
            session,
        }
    }

    async fn request(&self, path: &str, body: Value, expected: StatusCode) -> Value {
        let request = Request::builder()
            .uri(path)
            .method(if body.is_null() { "GET" } else { "POST" })
            .header("content-type", "application/json")
            .header("cookie", format!("rc_session={}", self.session))
            .body(Body::from(body.to_string()))
            .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        assert_eq!(status, expected, "{path}: {bytes:?}");
        serde_json::from_slice(&bytes).unwrap()
    }

    async fn api(&self, path: &str, body: Value) -> Value {
        self.request(path, body, StatusCode::OK).await
    }

    async fn approved_sale(&self, order: &str, amount: i64) -> String {
        let input = json!({"code":"alpha","order_id":order,"amount":amount,"currency":"USD"});
        let sale = self.api("/api/conversions", input).await;
        let id = sale["id"].as_str().unwrap();
        self.api(&format!("/api/commissions/{id}/approve"), json!({}))
            .await;
        id.to_owned()
    }

    async fn balance(&self) -> Value {
        self.api(
            &format!("/api/balances?partner_id={}", self.partner),
            Value::Null,
        )
        .await[0]
            .clone()
    }
}

#[sqlx::test(migrations = "./migrations")]
async fn a_refund_after_payment_offsets_the_next_payment_exactly_once(db: PgPool) {
    let shop = Workspace::new(db).await;
    let first = shop.approved_sale("one", 10000).await;
    let payment = json!({"partner_id":shop.partner,"amount":2000,"reference":"bank-1"});
    let (a, b) = tokio::join!(
        shop.api("/api/payouts", payment.clone()),
        shop.api("/api/payouts", payment.clone())
    );
    assert_eq!(a["id"], b["id"]);
    assert_ne!(a["status"], b["status"]);
    let path = format!("/api/conversions/{first}/refund");
    for refunded in [1000, 2500, 2500] {
        shop.api(&path, json!({"refunded":refunded})).await;
    }
    assert_eq!(shop.balance().await["payable"], -500);
    shop.approved_sale("two", 4000).await;
    assert_eq!(shop.balance().await["payable"], 300);
    shop.request(
        "/api/payouts",
        json!({"partner_id":shop.partner,"amount":800,"reference":"bank-2"}),
        StatusCode::CONFLICT,
    )
    .await;
    shop.api(
        "/api/payouts",
        json!({"partner_id":shop.partner,"amount":300,"reference":"bank-2"}),
    )
    .await;
    let balance = shop.balance().await;
    assert_eq!(balance["payable"], 0);
    assert_eq!(balance["paid"], 2300);
    let details = shop
        .api(&format!("/api/conversions/{first}"), Value::Null)
        .await;
    assert_eq!(details["entries"].as_array().unwrap().len(), 6);
    assert_eq!(details["commission"], 1500);
    let report = shop
        .api("/api/report?days=7&currency=USD", Value::Null)
        .await;
    assert_eq!(report["totals"]["commission"], 2300);
    assert_eq!(report["totals"]["paid"], 2300);
    assert_eq!(report["totals"]["revenue"], 11500);
    assert_eq!(report["daily"].as_array().unwrap().len(), 7);
}

#[sqlx::test(migrations = "./migrations")]
async fn first_touch_lead_owns_renewal_and_currency_never_leaks(db: PgPool) {
    let shop = Workspace::new(db).await;
    sqlx::query("UPDATE programs SET attribution='first' WHERE workspace_id=$1")
        .bind(shop.id)
        .execute(&shop.db)
        .await
        .unwrap();
    let first = shop
        .api("/api/track", json!({"code":"alpha","sub_id":"mail"}))
        .await;
    let second = shop
        .api(
            "/api/track",
            json!({"code":"beta","visitor_id":first["visitor_id"]}),
        )
        .await;
    let lead = shop
        .api(
            "/api/leads",
            json!({"provider":"manual","customer_id":"buyer","click_id":second["click_id"]}),
        )
        .await;
    assert_eq!(lead["click_id"], first["click_id"]);
    let order = json!({"code":"beta","order_id":"first","customer_id":"buyer","amount":2000,"currency":"USD"});
    let sale = shop.api("/api/conversions", order.clone()).await;
    assert_eq!(
        shop.api("/api/conversions", order).await["status"],
        "duplicate"
    );
    let details = shop
        .api(
            &format!("/api/conversions/{}", sale["id"].as_str().unwrap()),
            Value::Null,
        )
        .await;
    assert_eq!(details["attribution"]["source"], "customer");
    assert_eq!(details["attribution"]["sub_id"], "mail");
    assert_eq!(details["code"], "alpha");
    shop.api(
        "/api/conversions",
        json!({"order_id":"renew","customer_id":"buyer","amount":2000,"currency":"USD"}),
    )
    .await;
    shop.api(
        "/api/conversions",
        json!({"code":"euro","order_id":"eur","amount":200,"currency":"EUR"}),
    )
    .await;
    let report = shop.api("/api/report?currency=USD", Value::Null).await;
    assert_eq!(report["currencies"], json!(["EUR", "USD"]));
    assert_eq!(report["totals"]["revenue"], 4000);
    assert_eq!(report["totals"]["commission"], 800);
    assert_eq!(report["totals"]["visitors"], 1);
    assert_eq!(report["totals"]["leads"], 1);
    assert_eq!(report["totals"]["clicks"], 2);
    let other = Uuid::now_v7();
    sqlx::query("INSERT INTO workspaces(id,name) VALUES($1,'Elsewhere')")
        .bind(other)
        .execute(&shop.db)
        .await
        .unwrap();
    let mut tx = shop.db.begin().await.unwrap();
    let mut attempt: Sale = serde_json::from_value(json!({
        "amount":200,"currency":"USD","order_id":"other","click_id":first["click_id"],
        "code":"alpha","customer_id":"buyer","coupon":"SAVE"
    }))
    .unwrap();
    attempt.provider = "manual".into();
    let result = record(&mut tx, other, Event::Sale(attempt)).await.unwrap();
    assert_eq!(result["status"], "unattributed");
    tx.rollback().await.unwrap();
}

#[sqlx::test(migrations = "./migrations")]
async fn holds_and_disputes_block_payouts_and_self_referrals_pay_nothing(db: PgPool) {
    let shop = Workspace::new(db).await;
    let rejected=shop.api("/api/conversions",json!({
        "coupon":"save","email":"A@example.org","order_id":"own","amount":1000,"currency":"USD"
    })).await;
    assert_eq!(rejected["reason"], "self_referral");
    assert_eq!(rejected["commission"], 0);
    let id = shop.approved_sale("disputed", 1000).await;
    let payment = json!({"partner_id":shop.partner,"amount":200,"reference":"bank"});
    for dispute in [Dispute::Open, Dispute::Won] {
        let mut tx = shop.db.begin().await.unwrap();
        record(
            &mut tx,
            shop.id,
            Event::Refund(Refund {
                provider: "manual".into(),
                order_id: "disputed".into(),
                refunded: Some(0),
                dispute: Some(dispute),
            }),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        if matches!(dispute, Dispute::Open) {
            assert_eq!(shop.balance().await["held"], 200);
            shop.request("/api/payouts", payment.clone(), StatusCode::CONFLICT)
                .await;
        }
    }
    assert_eq!(shop.balance().await["payable"], 200);
    sqlx::query(
        "UPDATE conversions SET hold_until=now()+interval '1 day' WHERE id=$1 AND workspace_id=$2",
    )
    .bind(id.parse::<Uuid>().unwrap())
    .bind(shop.id)
    .execute(&shop.db)
    .await
    .unwrap();
    assert_eq!(shop.balance().await["held"], 200);
    shop.request("/api/payouts", payment, StatusCode::CONFLICT)
        .await;
}
