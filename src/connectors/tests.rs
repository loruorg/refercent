use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use chrono::Utc;
use hmac::{Hmac, Mac};
use serde_json::{Value, json};
use sha2::Sha256;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use crate::{AppState, auth, token};

struct Merchant {
    db: PgPool,
    app: Router,
    workspace: Uuid,
    session: String,
    path: String,
    secret: String,
}

impl Merchant {
    async fn new(db: PgPool, provider: &str) -> Self {
        let user = Uuid::now_v7();
        let workspace = Uuid::now_v7();
        let program = Uuid::now_v7();
        let session = token();
        sqlx::query("INSERT INTO workspaces (id,name) VALUES ($1,'Shop')")
            .bind(workspace)
            .execute(&db)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO users (id,email,password_hash,name)
            VALUES ($1,'owner@example.org','disabled','Shop')",
        )
        .bind(user)
        .execute(&db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO members (workspace_id,user_id,role) VALUES ($1,$2,'owner')")
            .bind(workspace)
            .bind(user)
            .execute(&db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO sessions (workspace_id,user_id,token_hash) VALUES ($1,$2,$3)")
            .bind(workspace)
            .bind(user)
            .bind(auth::digest(&session))
            .execute(&db)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO programs (workspace_id,id,name,slug,website,currency,commission_bps)
            VALUES ($1,$2,'Shop','shop','https://example.org','USD',2000)",
        )
        .bind(workspace)
        .bind(program)
        .execute(&db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO partners (workspace_id,program_id,id,name,email,code,coupon,status)
            VALUES ($1,$2,$3,'Partner','partner@example.org','alex','WELCOME','approved')",
        )
        .bind(workspace)
        .bind(program)
        .bind(Uuid::now_v7())
        .execute(&db)
        .await
        .unwrap();
        let app = super::routes().with_state(AppState {
            db: db.clone(),
            key: [5; 32],
            site_url: "https://example.org".into(),
            api_url: "https://example.org".into(),
            http: reqwest::Client::new(),
            login_slots: std::sync::Arc::new(tokio::sync::Semaphore::new(1)),
        });
        let secret = if provider == "stripe" {
            format!("whsec_{}", token())
        } else {
            token()[..48].to_owned()
        };
        let merchant = Self {
            db,
            app,
            workspace,
            session,
            secret,
            path: format!("/webhooks/{provider}/{workspace}"),
        };
        let response = merchant
            .api(
                "PUT",
                &format!("/api/connectors/{provider}"),
                json!({"secret":merchant.secret}),
            )
            .await;
        assert_eq!(response["path"], merchant.path);
        assert!(response.get("secret").is_none());
        let sealed: Vec<u8> = sqlx::query_scalar(
            "SELECT signing_secret FROM connectors WHERE workspace_id=$1 AND provider=$2",
        )
        .bind(workspace)
        .bind(provider)
        .fetch_one(&merchant.db)
        .await
        .unwrap();
        assert!(
            !sealed
                .windows(merchant.secret.len())
                .any(|s| s == merchant.secret.as_bytes())
        );
        merchant
    }

    async fn api(&self, method: &str, path: &str, body: Value) -> Value {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .header("cookie", format!("rc_session={}", self.session))
            .body(Body::from(body.to_string()))
            .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap()
    }

    async fn deliver(&self, body: &Value, secret: &str) -> StatusCode {
        let raw = body.to_string();
        let time = Utc::now().timestamp();
        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(format!("{time}.{raw}").as_bytes());
        let signature = hex::encode(mac.finalize().into_bytes());
        let request = Request::post(&self.path).header("content-type", "application/json");
        let request = if self.path.starts_with("/webhooks/stripe/") {
            request.header("stripe-signature", format!("t={time},v1={signature}"))
        } else {
            request
                .header("x-turmite-timestamp", time.to_string())
                .header("x-turmite-signature", format!("v1={signature}"))
        };
        self.app
            .clone()
            .oneshot(request.body(Body::from(raw)).unwrap())
            .await
            .unwrap()
            .status()
    }

    async fn send(&self, event: Value) {
        assert_eq!(self.deliver(&event, &self.secret).await, StatusCode::OK);
    }

    async fn commission(&self, order: &str) -> (i64, i64, Option<String>) {
        sqlx::query_as(
            "SELECT commission,refunded,dispute FROM ledger_commissions
             WHERE workspace_id=$1 AND order_id=$2",
        )
        .bind(self.workspace)
        .bind(order)
        .fetch_one(&self.db)
        .await
        .unwrap()
    }
}

fn stripe(kind: &str, object: Value) -> Value {
    json!({"id":Uuid::now_v7(),"type":kind,"data":{"object":object}})
}

#[sqlx::test(migrations = "./migrations")]
async fn expired_hosting_stops_new_sales_but_keeps_refunds(db: PgPool) {
    let shop = Merchant::new(db, "stripe").await;
    let paid = |reference: &str| {
        stripe(
            "payment_intent.succeeded",
            json!({"id":reference,"amount_received":1000,"currency":"usd",
            "metadata":{"refercent_direct":"true","refercent_code":"alex"}}),
        )
    };
    shop.send(paid("pi_before")).await;
    assert_eq!(shop.commission("pi_before").await, (200, 0, None));
    let after = paid("pi_after");
    crate::billing::HOSTED
        .scope((), async {
            shop.send(after.clone()).await;
            shop.send(stripe(
                "charge.refunded",
                json!({
                    "id":"ch_before","payment_intent":"pi_before","amount_refunded":250
                }),
            ))
            .await;
        })
        .await;
    // A provider retry after renewal must not create a commission for the gap.
    shop.send(after).await;
    assert_eq!(shop.commission("pi_before").await, (150, 250, None));
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ledger_commissions WHERE workspace_id=$1")
            .bind(shop.workspace)
            .fetch_one(&shop.db)
            .await
            .unwrap();
    assert_eq!(count, 1);
}

#[sqlx::test(migrations = "./migrations")]
async fn stripe_reconciles_late_invoices_refunds_and_disputes(db: PgPool) {
    let shop = Merchant::new(db, "stripe").await;
    let refund = stripe(
        "charge.refunded",
        json!({"id":"ch_a","payment_intent":"pi_a","amount_refunded":250}),
    );
    assert_eq!(shop.deliver(&refund, &token()).await, StatusCode::FORBIDDEN);
    shop.send(refund).await;
    shop.send(stripe(
        "checkout.session.completed",
        json!({
            "id":"cs_a","mode":"subscription","subscription":"sub_a","customer":"cus_a",
            "payment_status":"no_payment_required","currency":"usd","amount_total":0,
            "metadata":{"refercent_coupon":"WELCOME"}
        }),
    ))
    .await;
    let invoice = stripe(
        "invoice.paid",
        json!({
            "id":"in_a","customer":"cus_a","amount_paid":1000,"currency":"usd",
            "parent":{"subscription_details":{"subscription":"sub_a"}}
        }),
    );
    tokio::join!(shop.send(invoice.clone()), shop.send(invoice));
    shop.send(stripe(
        "invoice_payment.paid",
        json!({
            "invoice":"in_a","payment":{"payment_intent":"pi_a"}
        }),
    ))
    .await;
    assert_eq!(shop.commission("in_a").await, (150, 250, None));
    let dispute = json!({"id":"dp_a","payment_intent":"pi_a","amount":500});
    shop.send(stripe("charge.dispute.created", dispute.clone()))
        .await;
    assert_eq!(
        shop.commission("in_a").await,
        (150, 250, Some("open".into()))
    );
    let mut closed = dispute.clone();
    closed["status"] = json!("lost");
    shop.send(stripe("charge.dispute.closed", closed)).await;
    shop.send(stripe("charge.dispute.created", dispute)).await;
    shop.send(stripe(
        "charge.refunded",
        json!({"id":"ch_a","payment_intent":"pi_a","amount_refunded":100}),
    ))
    .await;
    assert_eq!(
        shop.commission("in_a").await,
        (50, 750, Some("lost".into()))
    );
    shop.send(stripe(
        "invoice.paid",
        json!({
            "id":"in_b","customer":"cus_a","amount_paid":2000,"currency":"usd"
        }),
    ))
    .await;
    assert_eq!(shop.commission("in_b").await, (400, 0, None));
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ledger_entries WHERE workspace_id=$1 AND action='accrue'",
    )
    .bind(shop.workspace)
    .fetch_one(&shop.db)
    .await
    .unwrap();
    assert_eq!(count, 2);
}

#[sqlx::test(migrations = "./migrations")]
async fn turmite_matches_only_the_settled_payment(db: PgPool) {
    let shop = Merchant::new(db, "turmite").await;
    let order = json!({"order_id":"sale-a","currency":"USD","amount":2000,"code":"alex"});
    shop.api("POST", "/api/orders/turmite", order.clone()).await;
    shop.api("POST", "/api/orders/turmite", order).await;
    let payment = |id, status| {
        json!({
            "order_id":"sale-a","payment_id":id,"payment_status":status,"price_currency":"usd",
            "price_amount":20,"actually_paid_at_fiat":21
        })
    };
    let mut wrong = payment(10, "finished");
    wrong["price_amount"] = json!(100);
    assert_eq!(
        shop.deliver(&wrong, &shop.secret).await,
        StatusCode::BAD_REQUEST
    );
    shop.send(payment(11, "refunded")).await;
    shop.send(payment(11, "finished")).await;
    let first = json!({"event":"payment.finished","delivery_id":"delivery_1","data":payment(12,"finished")});
    shop.send(first.clone()).await;
    shop.send(first).await;
    shop.send(payment(13, "finished")).await;
    shop.send(payment(13, "refunded")).await;
    assert_eq!(shop.commission("sale-a").await, (400, 0, None));
    shop.send(payment(12, "refunded")).await;
    shop.send(payment(12, "finished")).await;
    assert_eq!(shop.commission("sale-a").await, (0, 2000, None));
    shop.api("DELETE", "/api/connectors/turmite", Value::Null)
        .await;
    assert_eq!(
        shop.deliver(&payment(10, "finished"), &shop.secret).await,
        StatusCode::FORBIDDEN
    );
}
