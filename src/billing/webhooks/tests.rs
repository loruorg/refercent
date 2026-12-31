use super::{access, receive_card, receive_crypto};
use crate::{
    Error,
    billing::{card_account, config::Credentials, open_subscription},
};
use axum::http::{HeaderMap, StatusCode};
use chrono::{Duration, Utc};
use hmac::{Hmac, Mac};
use serde_json::{Value, json};
use sha2::Sha256;
use sqlx::PgPool;
use uuid::Uuid;

async fn order(db: &PgPool, provider: &str, checkout: &str) -> (Uuid, Uuid) {
    let workspace = Uuid::now_v7();
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO workspaces (id,name) VALUES ($1,'merchant')")
        .bind(workspace)
        .execute(db)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO billing_orders (id,workspace_id,provider,plan,amount,days,max_programs,
         stripe_price,checkout_id,checkout_expires) VALUES ($1,$2,$3,'sample',1200,30,2,$4,$5,now())"
    ).bind(id).bind(workspace).bind(provider)
        .bind((provider == "stripe").then_some("price_test")).bind(checkout).execute(db).await.unwrap();
    (workspace, id)
}

fn sign(event: Value, secret: &str, stripe: bool) -> (HeaderMap, Vec<u8>) {
    signed_at(event, secret, stripe, Utc::now().timestamp())
}

fn signed_at(event: Value, secret: &str, stripe: bool, ts: i64) -> (HeaderMap, Vec<u8>) {
    let bytes = serde_json::to_vec(&event).unwrap();
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(format!("{ts}.").as_bytes());
    mac.update(&bytes);
    let digest = hex::encode(mac.finalize().into_bytes());
    let mut headers = HeaderMap::new();
    if stripe {
        headers.insert(
            "stripe-signature",
            format!("t={ts},v1={digest}").parse().unwrap(),
        );
    } else {
        headers.insert("x-turmite-timestamp", ts.to_string().parse().unwrap());
        headers.insert(
            "x-turmite-signature",
            format!("v1={digest}").parse().unwrap(),
        );
    }
    (headers, bytes)
}

async fn card(db: &PgPool, kind: &str, data: Value) -> Result<StatusCode, Error> {
    let keys = Credentials {
        api_key: crate::token(),
        secret: crate::token(),
    };
    let event = json!({"type":kind,"data":{"object":data},"livemode":false});
    let (headers, bytes) = sign(event, &keys.secret, true);
    receive_card(db, &keys, &headers, &bytes).await
}

#[sqlx::test(migrations = "./migrations")]
async fn signed_card_events_apply_once_in_any_order(db: PgPool) -> Result<(), Error> {
    let (workspace, id) = order(&db, "stripe", "cs_test").await;
    let mut conn = db.acquire().await?;
    let completed = json!({"customer":"cus_test","subscription":"sub_test",
        "id":"cs_test","client_reference_id":id});
    card(&db, "checkout.session.completed", completed.clone()).await?;
    assert!(access::current(&mut conn, workspace).await?.is_none());
    assert!(open_subscription(&mut conn, workspace).await?);
    assert_eq!(
        card_account(&mut conn, workspace).await?.as_deref(),
        Some("cus_test")
    );

    let now = Utc::now().timestamp();
    let invoice = |id_invoice: &str, start: i64, end: i64| {
        json!({
            "id":id_invoice, "customer":"cus_test","status":"paid","amount_paid":1200,
            "amount_remaining":0,"currency":"usd",
            "lines":{"data":[{"pricing":{"price_details":{"price":"price_test"}},
                "quantity":1,"amount":1200,"period":{"start":start,"end":end}}]},
            "parent":{"subscription_details":{"subscription":"sub_test","metadata":{"refercent_order_id":id}}}
        })
    };
    let current = invoice("in_current", now - 60, now + 2591940);
    let (a, b) = tokio::join!(
        card(&db, "invoice.paid", current.clone()),
        card(&db, "invoice.paid", current.clone())
    );
    assert_eq!(a?, StatusCode::NO_CONTENT);
    assert_eq!(b?, StatusCode::NO_CONTENT);
    card(
        &db,
        "invoice.paid",
        invoice("in_prior", now - 2592060, now - 60),
    )
    .await?;
    let access = access::current(&mut conn, workspace).await?.unwrap();
    assert_eq!(access.provider, "stripe");
    assert_eq!(access.expires_at.timestamp(), now + 2591940);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM billing_receipts WHERE order_id=$1")
        .bind(id)
        .fetch_one(&db)
        .await?;
    assert_eq!(count, 2);
    for amount in [1200, 200] {
        card(
            &db,
            "charge.refunded",
            json!({"payment_intent":"pi_current","amount_refunded":amount}),
        )
        .await?;
    }
    card(
        &db,
        "invoice_payment.paid",
        json!({
            "invoice":"in_current","payment":{"payment_intent":"pi_current"}
        }),
    )
    .await?;
    card(&db, "invoice.paid", current).await?;
    assert!(access::current(&mut conn, workspace).await?.is_none());
    card(
        &db,
        "customer.subscription.deleted",
        json!({
            "id":"sub_test","customer":"cus_test","metadata":{"refercent_order_id":id}
        }),
    )
    .await?;
    card(&db, "checkout.session.completed", completed).await?;
    assert!(!open_subscription(&mut conn, workspace).await?);
    Ok(())
}

#[sqlx::test(migrations = "./migrations")]
async fn one_prepaid_grant_per_invoice_and_only_its_refund(db: PgPool) -> Result<(), Error> {
    let (workspace, id) = order(&db, "turmite", "5001").await;
    let (other, _) = order(&db, "turmite", "5002").await;
    let secret = crate::token();
    let payment = |status: &str, number: i64| {
        sign(
            json!({
                "order_id":id,"invoice_id":5001,"payment_id":number,"payment_status":status,
                "price_currency":"usd","price_amount":12
            }),
            &secret,
            false,
        )
    };
    let (headers, bytes) = payment("finished", 12);
    assert!(
        receive_crypto(&db, &crate::token(), &headers, &bytes)
            .await
            .is_err()
    );
    let (future, future_body) = signed_at(
        serde_json::from_slice(&bytes).unwrap(),
        &secret,
        false,
        Utc::now().timestamp() + 3600,
    );
    assert!(
        receive_crypto(&db, &secret, &future, &future_body)
            .await
            .is_err()
    );
    let mut wrong: Value = serde_json::from_slice(&bytes).unwrap();
    wrong["price_amount"] = json!(999);
    let (bad, bad_body) = sign(wrong, &secret, false);
    assert!(receive_crypto(&db, &secret, &bad, &bad_body).await.is_err());
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM billing_receipts WHERE order_id=$1")
        .bind(id)
        .fetch_one(&db)
        .await?;
    assert_eq!(count, 0);
    let mut finished: Value = serde_json::from_slice(&bytes).unwrap();
    finished["payment_id"] = json!(99);
    let (mismatch, body) = sign(
        json!({"event":"payment.expired","data":finished}),
        &secret,
        false,
    );
    assert!(
        receive_crypto(&db, &secret, &mismatch, &body)
            .await
            .is_err()
    );
    // One coin was refunded before delivery of its original confirmation.
    for status in ["refunded", "finished"] {
        let (headers, bytes) = payment(status, 99);
        receive_crypto(&db, &secret, &headers, &bytes).await?;
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM billing_receipts WHERE order_id=$1")
        .bind(id)
        .fetch_one(&db)
        .await?;
    assert_eq!(count, 0);
    let (a, b) = tokio::join!(
        receive_crypto(&db, &secret, &headers, &bytes),
        receive_crypto(&db, &secret, &headers, &bytes)
    );
    assert_eq!(a?, StatusCode::NO_CONTENT);
    assert_eq!(b?, StatusCode::NO_CONTENT);
    let mut conn = db.acquire().await?;
    for (status, number) in [
        ("expired", 13),
        ("confirming", 12),
        ("refunded", 13),
        ("finished", 13),
    ] {
        let (headers, bytes) = payment(status, number);
        receive_crypto(&db, &secret, &headers, &bytes).await?;
    }
    assert!(access::current(&mut conn, other).await?.is_none());
    let access = access::current(&mut conn, workspace).await?.unwrap();
    assert_eq!(access.provider, "turmite");
    assert!(
        (access.expires_at - Utc::now() - Duration::days(30))
            .num_seconds()
            .abs()
            < 5
    );
    let (refund, body) = payment("refunded", 12);
    receive_crypto(&db, &secret, &refund, &body).await?;
    receive_crypto(&db, &secret, &headers, &bytes).await?;
    assert!(access::current(&mut conn, workspace).await?.is_none());
    Ok(())
}

#[sqlx::test(migrations = "./migrations")]
async fn stripe_requires_the_signed_mode_and_matching_session(db: PgPool) -> Result<(), Error> {
    let (workspace, id) = order(&db, "stripe", "cs_expected").await;
    let keys = Credentials {
        api_key: crate::token(),
        secret: crate::token(),
    };
    let mut event = json!({
        "type":"checkout.session.completed","livemode":true,
        "data":{"object":{"id":"cs_expected","client_reference_id":id,
            "customer":"cus_test","subscription":"sub_test"}}
    });
    let (headers, raw) = sign(event.clone(), &keys.secret, true);
    assert!(receive_card(&db, &keys, &headers, &raw).await.is_err());
    event["livemode"] = json!(false);
    let (_, unsigned) = sign(event.clone(), &keys.secret, true);
    assert!(receive_card(&db, &keys, &headers, &unsigned).await.is_err());
    event["data"]["object"]["id"] = json!("cs_wrong");
    let (headers, raw) = sign(event, &keys.secret, true);
    assert!(receive_card(&db, &keys, &headers, &raw).await.is_err());
    let mut conn = db.acquire().await?;
    assert!(!open_subscription(&mut conn, workspace).await?);
    assert!(card_account(&mut conn, workspace).await?.is_none());
    Ok(())
}
