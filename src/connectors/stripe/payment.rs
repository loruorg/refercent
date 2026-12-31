use serde_json::Value;
use uuid::Uuid;

use super::{id, malformed};
use crate::{Error, ledger::Sale};

pub(super) struct Payment {
    pub sale: Sale,
    pub subscription: Option<String>,
    pub references: Vec<String>,
}

pub(super) fn reference(payment: &Value) -> Option<&str> {
    id(&payment["payment_intent"]).or_else(|| id(&payment["charge"]))
}

pub(super) fn amount_in_minor_units(data: &Value, field: &str) -> Result<i64, Error> {
    let amount = data[field]
        .as_i64()
        .filter(|v| *v >= 0)
        .ok_or_else(malformed)?;
    // Stripe retains two decimal places for these zero-decimal currencies.
    if data["currency"]
        .as_str()
        .is_some_and(|code| code.eq_ignore_ascii_case("ISK") || code.eq_ignore_ascii_case("UGX"))
    {
        if amount % 100 != 0 {
            return Err(malformed());
        }
        return Ok(amount / 100);
    }
    Ok(amount)
}

fn metadata<'a>(data: &'a Value, field: &str) -> Option<&'a str> {
    [
        &data["metadata"],
        &data["parent"]["subscription_details"]["metadata"],
        &data["subscription_details"]["metadata"],
    ]
    .into_iter()
    .filter_map(|m| m[field].as_str())
    .find(|v| !v.trim().is_empty())
}

fn coupon(data: &Value) -> Option<&str> {
    if let Some(code) = metadata(data, "refercent_coupon") {
        return Some(code);
    }
    let discount = &data["discounts"][0];
    let promotion = &discount["promotion_code"];
    promotion["code"]
        .as_str()
        .or_else(|| id(promotion))
        .or_else(|| id(&discount["coupon"]))
        .or_else(|| id(&discount["source"]["coupon"]))
        .or_else(|| id(&data["discount"]["coupon"]))
}

pub(super) fn payment(data: &Value, kind: &str) -> Result<Option<Payment>, Error> {
    let amount = match kind {
        "invoice.paid" => amount_in_minor_units(data, "amount_paid")?,
        // A subscription also creates a PaymentIntent. Only settle direct orders here.
        "payment_intent.succeeded"
            if data["metadata"]["refercent_direct"] == "true" && id(&data["invoice"]).is_none() =>
        {
            amount_in_minor_units(data, "amount_received")?
        }
        "checkout.session.completed" | "checkout.session.async_payment_succeeded"
            if data["mode"] != "setup" =>
        {
            match data["payment_status"].as_str() {
                Some("paid") => amount_in_minor_units(data, "amount_total")?,
                Some("no_payment_required") if data["amount_total"].as_i64() == Some(0) => 0,
                _ => return Ok(None),
            }
        }
        _ => return Ok(None),
    };
    let object_id = id(data).ok_or_else(malformed)?;
    let currency = data["currency"]
        .as_str()
        .ok_or_else(malformed)?
        .to_ascii_uppercase();
    let subscription = id(&data["parent"]["subscription_details"]["subscription"])
        .or_else(|| id(&data["subscription"]))
        .map(str::to_owned);
    // If checkout creates an invoice, its session and invoice represent one sale.
    let order_id = if kind.starts_with("checkout.") {
        match id(&data["invoice"]) {
            Some(invoice) => invoice,
            None if data["mode"] == "subscription" && amount > 0 => return Ok(None),
            None => reference(data).unwrap_or(object_id),
        }
    } else {
        object_id
    };
    let references = reference(data)
        .into_iter()
        .chain((kind == "payment_intent.succeeded").then_some(object_id))
        .chain(
            data["payments"]["data"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| reference(&p["payment"])),
        )
        .map(str::to_owned)
        .collect();
    let click_id = metadata(data, "refercent_click")
        .or_else(|| data["client_reference_id"].as_str())
        .and_then(|s| Uuid::parse_str(s).ok());
    let email = data["customer_details"]["email"]
        .as_str()
        .or_else(|| data["customer_email"].as_str())
        .or_else(|| data["receipt_email"].as_str())
        .or_else(|| data["customer"]["email"].as_str());
    Ok(Some(Payment {
        sale: Sale {
            provider: "stripe".into(),
            order_id: order_id.to_owned(),
            amount,
            currency,
            customer_id: id(&data["customer"]).map(str::to_owned),
            email: email.map(str::to_owned),
            click_id,
            code: metadata(data, "refercent_code").map(str::to_owned),
            coupon: coupon(data).map(str::to_owned),
        },
        subscription,
        references,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn backwards_compatible_amounts_match_the_ledger_unit() {
        let data = json!({"amount":2500,"currency":"isk","amount_refunded":500});
        assert_eq!(amount_in_minor_units(&data, "amount").unwrap(), 25);
        assert_eq!(amount_in_minor_units(&data, "amount_refunded").unwrap(), 5);
        let invalid = json!({"amount":2451,"currency":"UGX"});
        assert!(amount_in_minor_units(&invalid, "amount").is_err());
    }

    #[test]
    fn paid_checkout_and_invoice_share_one_order_id() {
        let click = Uuid::now_v7();
        let checkout = json!({
            "id":"cs_1","invoice":"in_1","mode":"subscription","subscription":"sub_1",
            "payment_status":"paid","amount_total":900,"client_reference_id":click,
            "currency":"usd","customer":{"id":"cus_1"},"discounts":[{"promotion_code":{"code":"SAVE"}}]
        });
        let invoice = json!({
            "id":"in_1","parent":{"subscription_details":{
                "subscription":"sub_1","metadata":{"refercent_click":click,"refercent_coupon":"SAVE"}
            }},
            "amount_paid":900,"currency":"usd","customer":"cus_1",
            "payments":{"data":[{"payment":{"payment_intent":"pi_1"}}]}
        });
        let session = payment(&checkout, "checkout.session.completed")
            .unwrap()
            .unwrap();
        let paid = payment(&invoice, "invoice.paid").unwrap().unwrap();
        assert_eq!(paid.sale.order_id, session.sale.order_id);
        assert_eq!(paid.subscription, session.subscription);
        assert_eq!(paid.sale.customer_id, session.sale.customer_id);
        assert_eq!(paid.sale.coupon, session.sale.coupon);
        assert_eq!(paid.sale.click_id, Some(click));
        assert_eq!(session.sale.click_id, Some(click));
        assert_eq!(paid.references, ["pi_1"]);
    }

    #[test]
    fn delayed_payment_waits_for_confirmation() {
        let mut event = json!({
            "id":"cs_a", "mode":"payment","payment_status":"unpaid",
            "payment_intent":"pi_a","currency":"eur","amount_total":2300
        });
        assert!(
            payment(&event, "checkout.session.completed")
                .unwrap()
                .is_none()
        );
        event["payment_status"] = json!("paid");
        let sale = payment(&event, "checkout.session.async_payment_succeeded")
            .unwrap()
            .unwrap()
            .sale;
        assert_eq!(sale.order_id, "pi_a");
        assert_eq!(sale.currency, "EUR");
        assert_eq!(sale.amount, 2300);
    }

    #[test]
    fn direct_payment_intents_require_a_merchant_marker() {
        let mut event = json!({
            "id":"pi_a","amount_received":1700,"currency":"usd","metadata":{"refercent_code":"alex"}
        });
        let kind = "payment_intent.succeeded";
        assert!(payment(&event, kind).unwrap().is_none());
        event["metadata"]["refercent_direct"] = json!("true");
        let direct = payment(&event, kind).unwrap().unwrap();
        assert_eq!(direct.sale.amount, 1700);
        assert_eq!(direct.references, ["pi_a"]);
        event["invoice"] = json!("in_a");
        assert!(payment(&event, kind).unwrap().is_none());
    }
}
