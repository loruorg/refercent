use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{Html, IntoResponse, Response},
};
use serde_json::json;
use url::Url;

use super::directory::{Listing, get_public};
use crate::{AppState, Error, connectors::minor_units};

pub(super) async fn page(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Result<Response, Error> {
    let Some(program) = get_public(&state.db, slug).await? else {
        return Ok((StatusCode::NOT_FOUND, Html(include_str!("closed.html"))).into_response());
    };
    Ok(Html(render(&program, &state.site_url)?).into_response())
}

pub(super) fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn days(n: i32) -> String {
    if n == 1 {
        "1 day".into()
    } else {
        format!("{n} days")
    }
}

fn money(amount: i64, unit: i64, currency: &str) -> String {
    if unit == 1 {
        return format!("{amount} {currency}");
    }
    let digits = unit.ilog10() as usize;
    format!("{}.{:0digits$} {currency}", amount / unit, amount % unit)
}

fn percent(bps: i32) -> String {
    let rate = format!("{}.{:02}", bps / 100, bps % 100);
    format!("{}%", rate.trim_end_matches('0').trim_end_matches('.'))
}

fn render(program: &Listing, site: &str) -> Result<String, Error> {
    let invalid = || Error::internal("Invalid public program.");
    let website = Url::parse(&program.website).map_err(|_| invalid())?;
    if website.scheme() != "https"
        || !website.username().is_empty()
        || website.password().is_some()
        || website.host_str().is_none()
        || !program
            .slug
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        || !program.currency.bytes().all(|c| c.is_ascii_uppercase())
    {
        return Err(invalid());
    }
    let canonical = format!("{site}/programs/{}", program.slug);
    let title = format!("{} affiliate program", program.name);
    let unit = minor_units(&json!(1), &program.currency).ok_or_else(invalid)?;
    let cash = |n| money(n, unit, &program.currency);
    let rate = if program.flat_amount > 0 {
        cash(program.flat_amount)
    } else {
        percent(program.commission_bps)
    };
    let tiers = program
        .tiers
        .iter()
        .map(|tier| {
            let noun = if tier.sales == 1 { "sale" } else { "sales" };
            format!(
                "<div><dt>After {} qualifying {noun}</dt><dd>{}</dd></div>",
                tier.sales,
                percent(tier.commission_bps)
            )
        })
        .collect::<String>();
    let referral = days(program.cookie_days);
    let duration = match program.recurrence_months {
        None => "All payments".to_owned(),
        Some(0) => "First payment only".to_owned(),
        Some(1) => "First month".to_owned(),
        Some(n) => format!("First {n} months"),
    };
    let credit = if program.attribution == "first" {
        "First click"
    } else {
        "Last click"
    };
    let meta = format!(
        "{title}. The commission is {rate}. The referral window is {referral}. Read the terms and apply."
    );
    let schema = json!({
        "@context":"https://schema.org",
        "@graph":[
            {"@type":"Organization","@id":format!("{site}/#organization"),"name":"Refercent","url":site},
            {"@type":"WebSite","@id":format!("{site}/#site"),"name":"Refercent","url":site,
                "publisher":{"@id":format!("{site}/#organization")}},
            {"@type":"WebPage","name":title,"description":meta,"url":canonical,
                "isPartOf":{"@id":format!("{site}/#site")}},
            {"@type":"BreadcrumbList","itemListElement":[
                {"@type":"ListItem","position":1,"name":"Refercent","item":site},
                {"@type":"ListItem","position":2,"name":"Affiliate programs","item":format!("{site}/programs")},
                {"@type":"ListItem","position":3,"name":title,"item":canonical}
            ]}
        ]
    }).to_string().replace('<',"\\u003c");
    Ok(format!(
        include_str!("program.html"),
        title = escape(&title),
        meta = escape(&meta),
        canonical = escape(&canonical),
        site = escape(site),
        schema = schema,
        website = escape(website.as_str()),
        host = escape(website.host_str().ok_or_else(invalid)?),
        description = escape(&program.description),
        terms = escape(&program.terms),
        slug = escape(&program.slug),
        rate = escape(&rate),
        tiers = tiers,
        referral = referral,
        credit = credit,
        duration = duration,
        hold = days(program.hold_days),
        minimum_order = cash(program.min_order),
        minimum_payout = cash(program.min_payout),
        application = if program.auto_approve {
            "Join program"
        } else {
            "Apply to program"
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing() -> Listing {
        Listing {
            workspace_id: uuid::Uuid::nil(),
            name: "Ink & paper </script><script>bad()</script>".into(),
            slug: "ink".into(),
            website: "https://example.test".into(),
            description: "<img src=x>".into(),
            currency: "USD".into(),
            commission_bps: 1225,
            tiers: Vec::new(),
            flat_amount: 0,
            recurrence_months: Some(0),
            cookie_days: 1,
            hold_days: 5,
            min_order: 555,
            min_payout: 2000,
            attribution: "last".into(),
            auto_approve: false,
            terms: "<a href='bad'>Read</a>".into(),
        }
    }

    #[test]
    fn public_html_is_readable_without_scripts_and_escapes_merchant_text() {
        let html = render(&listing(), "https://site.test").unwrap();
        assert_eq!(html.matches("<h1>").count(), 1);
        assert!(!html.contains("<script>bad()"));
        assert!(!html.contains("<img src=x>"));
        assert!(!html.contains("<a href='bad'>"));
        assert!(html.contains("Ink &amp; paper"));
        assert!(html.contains("12.25%"));
        assert!(html.contains("5.55 USD"));
        assert!(html.contains("https://site.test/programs/ink"));
        assert!(html.contains("/programs?program=ink"));
        assert!(html.contains("1 day</dd>"));
    }

    #[test]
    fn tier_thresholds_show_the_rate_on_later_sales() {
        let mut p = listing();
        p.tiers = serde_json::from_value(json!([
            {"sales":1,"commission_bps":1500},{"sales":20,"commission_bps":2075}
        ]))
        .unwrap();
        let html = render(&p, "https://site.test").unwrap();
        assert!(html.contains("After 1 qualifying sale</dt><dd>15%"));
        assert!(html.contains("After 20 qualifying sales</dt><dd>20.75%"));
    }

    #[test]
    fn cents_are_not_assumed_for_all_programs() {
        let mut p = listing();
        p.currency = "JPY".into();
        p.flat_amount = 150;
        assert!(render(&p, "https://site.test").unwrap().contains("150 JPY"));
        p.currency = "KWD".into();
        assert!(
            render(&p, "https://site.test")
                .unwrap()
                .contains("0.150 KWD")
        );
        p.website = "javascript:alert(1)".into();
        assert!(render(&p, "https://site.test").is_err());
    }
}
