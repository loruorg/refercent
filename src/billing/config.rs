use crate::Error;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, env};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plan {
    pub id: String,
    pub name: String,
    pub amount: i64,
    pub days: i32,
    pub max_programs: i32,
    #[serde(default, skip_serializing)]
    pub stripe_price: Option<String>,
}

pub(super) struct Credentials {
    pub api_key: String,
    pub secret: String,
}

pub(super) struct Turmite {
    pub base: String,
    pub credentials: Credentials,
}

pub(super) struct Config {
    pub plans: Vec<Plan>,
    pub stripe: Option<Credentials>,
    pub turmite: Option<Turmite>,
}

fn variable(name: &str) -> Result<Option<String>, Error> {
    match env::var(name) {
        Ok(value) if !value.trim().is_empty() => Ok(Some(value)),
        Ok(_) | Err(env::VarError::NotPresent) => Ok(None),
        Err(_) => Err(invalid()),
    }
}

fn invalid() -> Error {
    Error::internal("Check the hosted billing credentials and plan settings.")
}

fn credentials(key: &str, webhook: &str) -> Result<Option<Credentials>, Error> {
    match (variable(key)?, variable(webhook)?) {
        (Some(api_key), Some(secret)) => Ok(Some(Credentials { api_key, secret })),
        (None, None) => Ok(None),
        _ => Err(invalid()),
    }
}

fn plans(raw: &str, stripe: bool) -> Result<Vec<Plan>, Error> {
    let plans: Vec<Plan> = serde_json::from_str(raw).map_err(|_| invalid())?;
    let mut ids = HashSet::new();
    let mut prices = HashSet::new();
    if plans.is_empty() {
        return Err(invalid());
    }
    for plan in &plans {
        if plan.id.is_empty()
            || plan.id.len() > 80
            || !plan
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            || !ids.insert(&plan.id)
            || plan.name.trim().is_empty()
            || !(1..=99_999_999).contains(&plan.amount)
            || !(30..=360).contains(&plan.days)
            || plan.days % 30 != 0
            || plan.max_programs < 1
        {
            return Err(invalid());
        }
        if stripe {
            let price = plan.stripe_price.as_deref().ok_or_else(invalid)?;
            if !price.starts_with("price_") || price.len() <= 6 || !prices.insert(price) {
                return Err(invalid());
            }
        }
    }
    Ok(plans)
}

impl Config {
    pub(super) fn read() -> Result<Option<Self>, Error> {
        let Some(raw) = variable("BILLING_PLANS")? else {
            return Ok(None);
        };
        let stripe = credentials("STRIPE_API_KEY", "STRIPE_WEBHOOK_SECRET")?;
        let turmite = match (
            variable("TURMITE_URL")?,
            credentials("TURMITE_API_KEY", "TURMITE_IPN_SECRET")?,
        ) {
            (Some(base), Some(credentials)) => {
                let url = url::Url::parse(&base).map_err(|_| invalid())?;
                if !(url.scheme() == "https"
                    || (url.scheme() == "http"
                        && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))))
                    || !url.username().is_empty()
                    || url.password().is_some()
                    || url.query().is_some()
                    || url.fragment().is_some()
                {
                    return Err(invalid());
                }
                Some(Turmite {
                    base: base.trim_end_matches('/').to_owned(),
                    credentials,
                })
            }
            (None, None) => None,
            _ => return Err(invalid()),
        };
        if stripe.is_none() && turmite.is_none() {
            return Err(invalid());
        }
        Ok(Some(Self {
            plans: plans(&raw, stripe.is_some())?,
            stripe,
            turmite,
        }))
    }

    pub(super) fn required() -> Result<Self, Error> {
        Self::read()?.ok_or_else(|| Error::not_found("Hosted billing is off."))
    }
}

pub(crate) fn validate_config() -> Result<(), Error> {
    Config::read().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_and_plan_ids_are_unambiguous() {
        let item = r#"{"id":"example","name":"Example","amount":1234,"days":30,"max_programs":1,"stripe_price":"price_example"}"#;
        let raw = format!("[{item}]");
        assert!(plans(&raw, true).is_ok());
        assert!(plans(&format!("[{item},{item}]"), false).is_err());
        assert!(
            plans(
                &format!("[{item},{}]", item.replace("price_example", "price_b")),
                true
            )
            .is_err()
        );
        assert!(
            plans(
                &format!("[{item},{}]", item.replace("\"example\"", "\"other\"")),
                true
            )
            .is_err()
        );
        for invalid in [
            raw.replace("1234", "12.34"),
            raw.replace("1234", "0"),
            raw.replace("30", "31"),
            raw.replace("price_example", ""),
        ] {
            assert!(plans(&invalid, true).is_err());
        }
        assert!(plans("[]", false).is_err());
    }
}
