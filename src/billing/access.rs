use super::config::Config;
use crate::Error;
use chrono::{DateTime, Duration, Utc};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use uuid::Uuid;

#[derive(sqlx::FromRow)]
struct Receipt {
    workspace_id: Uuid,
    active_programs: i64,
    provider: String,
    plan: String,
    max_programs: i32,
    amount: i64,
    refunded: i64,
    starts_at: DateTime<Utc>,
    ends_at: DateTime<Utc>,
}

pub(super) struct Access {
    pub provider: String,
    pub plan: String,
    pub max_programs: i32,
    pub expires_at: DateTime<Utc>,
}

impl Receipt {
    fn seconds(&self) -> i64 {
        (self.ends_at - self.starts_at).num_seconds()
    }

    fn paid_seconds(&self) -> i64 {
        let paid = (self.amount - self.refunded).max(0);
        (i128::from(self.seconds()) * i128::from(paid) / i128::from(self.amount)) as i64
    }

    fn access(&self, expires_at: DateTime<Utc>) -> Access {
        Access {
            provider: self.provider.clone(),
            plan: self.plan.clone(),
            max_programs: self.max_programs,
            expires_at,
        }
    }
}

// A late crypto payment waits through any period already covered by a card.
fn uncovered(receipts: &[Receipt], mut from: DateTime<Utc>, until: DateTime<Utc>) -> i64 {
    let mut available = 0;
    for receipt in receipts.iter().filter(|r| r.provider == "stripe") {
        let end = (receipt.starts_at + Duration::seconds(receipt.paid_seconds())).min(until);
        if end > from && receipt.starts_at < end {
            available += (receipt.starts_at - from).num_seconds().max(0);
            from = end;
        }
    }
    available + (until - from).num_seconds().max(0)
}

fn active(receipts: &[Receipt], now: DateTime<Utc>) -> Option<Access> {
    let mut prepaid: Option<(&Receipt, i64)> = None;
    for receipt in receipts.iter().filter(|r| r.starts_at <= now) {
        let duration = receipt.paid_seconds();
        if duration == 0 {
            continue;
        }
        if receipt.provider == "stripe" {
            let end = receipt.starts_at + Duration::seconds(duration);
            if end > now {
                return Some(receipt.access(end));
            }
            continue;
        }
        let extra = if let Some((prev, previous)) = prepaid {
            let used = uncovered(receipts, prev.starts_at, receipt.starts_at);
            let remaining = (previous - used).max(0);
            // Convert the balance at the rates charged on the two orders.
            let value =
                i128::from(remaining) * i128::from(prev.amount) * i128::from(receipt.seconds());
            let cost = i128::from(receipt.amount) * i128::from(prev.seconds());
            i64::try_from(value / cost).ok()?
        } else {
            0
        };
        prepaid = Some((receipt, duration.checked_add(extra)?));
    }
    let (receipt, seconds) = prepaid?;
    let left = seconds - uncovered(receipts, receipt.starts_at, now);
    if left <= 0 {
        return None;
    }
    Some(receipt.access(now.checked_add_signed(Duration::try_seconds(left)?)?))
}

async fn receipts(conn: &mut PgConnection, workspaces: &[Uuid]) -> Result<Vec<Receipt>, Error> {
    Ok(sqlx::query_as::<_, Receipt>(
        "SELECT o.workspace_id, COALESCE(p.total,0) AS active_programs,
                r.provider, r.plan, r.max_programs, r.amount, r.starts_at, r.ends_at,
                COALESCE((SELECT SUM(f.amount)::bigint FROM billing_refunds f
                          WHERE f.provider = r.provider AND (
                              f.payment_id = r.payment_id OR (
                                  r.provider = 'stripe' AND f.payment_id IN (
                                      SELECT p.payment_id FROM billing_card_payments p
                                      WHERE p.invoice_id = r.invoice_id
                                  )
                              )
                          )), 0) AS refunded
         FROM billing_receipts r JOIN billing_orders o ON o.id = r.order_id
         LEFT JOIN (SELECT workspace_id, COUNT(*) AS total FROM programs
                    WHERE active AND workspace_id=ANY($1) GROUP BY workspace_id) p
           ON p.workspace_id=o.workspace_id
         WHERE o.workspace_id = ANY($1) ORDER BY o.workspace_id, r.starts_at, r.id",
    )
    .bind(workspaces)
    .fetch_all(conn)
    .await?)
}

pub(super) async fn current(
    conn: &mut PgConnection,
    workspace: Uuid,
) -> Result<Option<Access>, Error> {
    Ok(active(&receipts(conn, &[workspace]).await?, Utc::now()))
}

#[cfg(test)]
tokio::task_local! { pub(crate) static HOSTED: (); }

fn hosted() -> Result<bool, Error> {
    #[cfg(test)]
    if HOSTED.try_with(|_| ()).is_ok() {
        return Ok(true);
    }
    Ok(Config::read()?.is_some())
}

pub(crate) async fn available(
    conn: &mut PgConnection,
    workspaces: &[Uuid],
) -> Result<Vec<Uuid>, Error> {
    if workspaces.is_empty() || !hosted()? {
        return Ok(workspaces.to_vec());
    }
    let rows = receipts(conn, workspaces).await?;
    let now = Utc::now();
    // A late payment or a refund can change the plan after checkout.
    Ok(rows
        .chunk_by(|a, b| a.workspace_id == b.workspace_id)
        .filter_map(|group| {
            let access = active(group, now)?;
            (group[0].active_programs <= i64::from(access.max_programs))
                .then_some(group[0].workspace_id)
        })
        .collect())
}

pub(crate) async fn can_track(conn: &mut PgConnection, workspace: Uuid) -> Result<bool, Error> {
    Ok(!available(conn, &[workspace]).await?.is_empty())
}

pub(super) async fn lock(conn: &mut PgConnection, workspace: Uuid) -> Result<(), Error> {
    sqlx::query("SELECT id FROM workspaces WHERE id=$1 FOR UPDATE")
        .bind(workspace)
        .fetch_one(conn)
        .await?;
    Ok(())
}

fn inactive() -> Error {
    Error::forbidden("Select a plan in Billing to continue.")
}

pub(crate) async fn require_access(db: &PgPool, workspace: Uuid) -> Result<(), Error> {
    if hosted()?
        && current(&mut *db.acquire().await?, workspace)
            .await?
            .is_none()
    {
        return Err(inactive());
    }
    Ok(())
}

pub(crate) async fn authorize_program(
    tx: &mut Transaction<'_, Postgres>,
    workspace: Uuid,
) -> Result<(), Error> {
    if !hosted()? {
        return Ok(());
    }
    lock(tx, workspace).await?;
    let access = current(tx, workspace).await?.ok_or_else(inactive)?;
    let (count, pending) = sqlx::query_as::<_, (i64, Option<i32>)>(
        "SELECT COUNT(*), (SELECT MIN(max_programs) FROM billing_orders
                            WHERE workspace_id=$1 AND checkout_expires>now())
         FROM programs WHERE workspace_id = $1 AND active",
    )
    .bind(workspace)
    .fetch_one(&mut **tx)
    .await?;
    if pending.is_some_and(|limit| count >= i64::from(limit) && limit < access.max_programs) {
        return Err(Error::forbidden(
            "Pause a program or wait for the pending checkout to expire.",
        ));
    }
    if count >= i64::from(access.max_programs) {
        return Err(Error::forbidden(
            "Pause a program before you activate another one.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(day: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(day * 86400, 0).unwrap()
    }

    fn prepaid(day: i64, amount: i64) -> Receipt {
        Receipt {
            workspace_id: Uuid::nil(),
            active_programs: 0,
            provider: "turmite".into(),
            plan: amount.to_string(),
            max_programs: 1,
            amount,
            refunded: 0,
            starts_at: date(day),
            ends_at: date(day + 30),
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    async fn a_smaller_pending_order_limits_only_new_activations(db: PgPool) -> Result<(), Error> {
        let workspace = Uuid::now_v7();
        let pending = Uuid::now_v7();
        sqlx::query(
            "WITH w AS (INSERT INTO workspaces(id,name) VALUES ($1,'Store')),
             p AS (INSERT INTO programs(id,workspace_id,name,slug,website,currency,commission_bps)
                   VALUES ($2,$1,'Shop','shop','https://example.org','USD',1000)),
             o AS (INSERT INTO billing_orders(id,workspace_id,provider,plan,amount,days,max_programs,checkout_expires)
                   VALUES ($3,$1,'turmite','large',200,30,2,now()),
                          ($4,$1,'turmite','small',100,30,1,now()+interval '1 hour'))
             INSERT INTO billing_receipts(id,order_id,provider,invoice_id,plan,max_programs,amount,starts_at,ends_at)
             VALUES ($5,$3,'turmite','one','large',2,200,now()-interval '1 day',now()+interval '29 days')",
        )
        .bind(workspace)
        .bind(Uuid::now_v7())
        .bind(Uuid::now_v7())
        .bind(pending)
        .bind(Uuid::now_v7())
        .execute(&db)
        .await?;
        HOSTED.scope((), async {
            let mut tx = db.begin().await?;
            assert!(can_track(&mut tx, workspace).await?);
            assert_eq!(authorize_program(&mut tx, workspace).await.unwrap_err().0,
                       axum::http::StatusCode::FORBIDDEN);
            sqlx::query("UPDATE billing_orders SET checkout_expires=now() WHERE id=$1")
                .bind(pending).execute(&mut *tx).await?;
            authorize_program(&mut tx, workspace).await?;
            sqlx::query("INSERT INTO programs(id,workspace_id,name,slug,website,currency,commission_bps)
                         VALUES ($1,$2,'Plus','plus','https://example.org','USD',1000)")
                .bind(Uuid::now_v7()).bind(workspace).execute(&mut *tx).await?;
            sqlx::query("INSERT INTO billing_receipts(id,order_id,provider,invoice_id,plan,max_programs,amount,starts_at,ends_at)
                         VALUES ($1,$2,'turmite','two','small',1,100,now(),now()+interval '30 days')")
                .bind(Uuid::now_v7()).bind(pending).execute(&mut *tx).await?;
            assert!(!can_track(&mut tx, workspace).await?);
            sqlx::query("UPDATE programs SET active=false WHERE workspace_id=$1 AND slug='plus'")
                .bind(workspace).execute(&mut *tx).await?;
            assert!(can_track(&mut tx, workspace).await?);
            Ok(())
        }).await
    }

    #[test]
    fn prepaid_renewal_extends_only_the_unused_balance() {
        let mut receipts = [prepaid(0, 100), prepaid(10, 100)];
        assert_eq!(active(&receipts, date(20)).unwrap().expires_at, date(60));
        receipts[1] = prepaid(10, 200);
        let access = active(&receipts, date(20)).unwrap();
        assert_eq!(access.plan, "200");
        assert_eq!(access.expires_at, date(50));
        assert!(active(&receipts, date(50)).is_none());
        receipts[1].refunded = 200;
        assert_eq!(active(&receipts, date(20)).unwrap().expires_at, date(30));
    }

    #[test]
    fn expired_time_does_not_count_toward_a_new_order() {
        let mut receipts = [prepaid(0, 500), prepaid(33, 500)];
        assert!(active(&receipts, date(32)).is_none());
        assert_eq!(active(&receipts, date(34)).unwrap().expires_at, date(63));
        receipts[1].refunded = 250;
        assert_eq!(active(&receipts, date(34)).unwrap().expires_at, date(48));
    }

    #[test]
    fn late_crypto_payment_waits_through_card_renewal() {
        let mut receipts = [prepaid(0, 500), prepaid(2, 500), prepaid(30, 500)];
        receipts[0].provider = "stripe".into();
        receipts[2].provider = "stripe".into();
        assert_eq!(active(&receipts, date(33)).unwrap().provider, "stripe");
        assert_eq!(active(&receipts, date(60)).unwrap().expires_at, date(90));
        receipts[2].refunded = 500;
        assert_eq!(active(&receipts, date(31)).unwrap().expires_at, date(60));
        receipts[1].refunded = 500;
        assert!(active(&receipts, date(31)).is_none());
    }
}
