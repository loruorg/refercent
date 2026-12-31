use super::*;

#[test]
fn amount_currency_and_interval_must_match_before_checkout() {
    let plan = Plan {
        id: "test".to_owned(),
        name: "Test".to_owned(),
        amount: 1234,
        days: 360,
        max_programs: 1,
        stripe_price: Some("price_example".to_owned()),
    };
    let mut price = json!({"active":true,"currency":"usd","unit_amount":1234,
            "recurring":{"interval":"year","interval_count":1,"usage_type":"licensed"}});
    assert!(matches_price(&plan, &price));
    price["recurring"]["interval"] = json!("month");
    assert!(!matches_price(&plan, &price));
    price["recurring"]["interval_count"] = json!(12);
    assert!(matches_price(&plan, &price));
    price["unit_amount"] = json!(1235);
    assert!(!matches_price(&plan, &price));
    price["unit_amount"] = json!(1234);
    price["currency"] = json!("eur");
    assert!(!matches_price(&plan, &price));
}

use axum::{Router, http::HeaderMap, routing::post};
use sqlx::PgPool;
use std::sync::Arc;
use tokio::sync::{Semaphore, oneshot};

#[sqlx::test(migrations = "./migrations")]
async fn turmite_checkout_resumes_without_opening_another_invoice(db: PgPool) -> Result<(), Error> {
    let workspace = Uuid::now_v7();
    sqlx::query("INSERT INTO workspaces(id,name) VALUES ($1,'test')")
        .bind(workspace)
        .execute(&db)
        .await?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (stop, stopped) = oneshot::channel();
    let fake_key = crate::token();
    let expected_key = fake_key.clone();
    let app = Router::new().route(
        "/v1/invoice",
        post(
            move |headers: HeaderMap, Json(data): Json<Value>| async move {
                assert!(
                    headers
                        .get("x-api-key")
                        .is_some_and(|key| key == expected_key.as_str())
                );
                assert_eq!(data["price_amount"], "12.34");
                assert_eq!(data["price_currency"], "usd");
                assert!(
                    data["order_id"]
                        .as_str()
                        .is_some_and(|s| Uuid::parse_str(s).is_ok())
                );
                assert_eq!(
                    data["ipn_callback_url"],
                    "https://api.example.org/billing/turmite"
                );
                assert_eq!(
                    data["success_url"],
                    "https://example.org/app?checkout=done#billing"
                );
                assert_eq!(data["cancel_url"], "https://example.org/app#billing");
                Json(
                    json!({"id":"4231","invoice_url":"https://pay.example.org/i/test",
                    "expiration_estimate_date":Utc::now()+Duration::hours(1)}),
                )
            },
        ),
    );
    let task = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async { stopped.await.unwrap() })
            .await
            .unwrap()
    });
    let state = AppState {
        db,
        key: [2; 32],
        site_url: "https://example.org".into(),
        api_url: "https://api.example.org".into(),
        http: reqwest::Client::builder().no_proxy().build().unwrap(),
        login_slots: Arc::new(Semaphore::new(1)),
    };
    let config = Config {
        stripe: None,
        turmite: Some(Turmite {
            base,
            credentials: Credentials {
                api_key: fake_key,
                secret: crate::token(),
            },
        }),
        plans: vec![Plan {
            id: "sample".into(),
            name: "Example".into(),
            amount: 1234,
            days: 30,
            max_programs: 1,
            stripe_price: None,
        }],
    };
    let input = Selection {
        provider: "turmite".into(),
        plan: "sample".into(),
    };
    let Json(first) = start(&state, workspace, &config, &input).await?;
    stop.send(()).unwrap();
    task.await.unwrap();
    assert_eq!(first["url"], "https://pay.example.org/i/test");
    let Json(resumed) = start(&state, workspace, &config, &input).await?;
    assert_eq!(resumed, first);
    let orders: Vec<(String, Vec<u8>)> =
        sqlx::query_as("SELECT checkout_id,sealed_url FROM billing_orders WHERE workspace_id=$1")
            .bind(workspace)
            .fetch_all(&state.db)
            .await?;
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].0, "4231");
    assert!(!orders[0].1.windows(5).any(|s| s == b"https"));
    Ok(())
}
