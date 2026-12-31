use super::config::Config;
use crate::Error;
use chrono::{DateTime, Duration, Utc};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use uuid::Uuid;

#[derive(sqlx::FromRow)]
struct Receipt {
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

pub(super) async fn current(
    conn: &mut PgConnection,
    workspace: Uuid,
) -> Result<Option<Access>, Error> {
    let receipts = sqlx::query_as::<_, Receipt>(
        "SELECT r.provider, r.plan, r.max_programs, r.amount, r.starts_at, r.ends_at,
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
         WHERE o.workspace_id = $1 ORDER BY r.starts_at, r.id",
    )
    .bind(workspace)
    .fetch_all(conn)
    .await?;
    Ok(active(&receipts, Utc::now()))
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
    if Config::read()?.is_some()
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
    if Config::read()?.is_none() {
        return Ok(());
    }
    lock(tx, workspace).await?;
    let access = current(tx, workspace).await?.ok_or_else(inactive)?;
    let count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM programs WHERE workspace_id = $1 AND active",
    )
    .bind(workspace)
    .fetch_one(&mut **tx)
    .await?;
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
            provider: "turmite".into(),
            plan: amount.to_string(),
            max_programs: 1,
            amount,
            refunded: 0,
            starts_at: date(day),
            ends_at: date(day + 30),
        }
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
