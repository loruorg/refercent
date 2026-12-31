use axum::http::HeaderMap;
use chrono::Utc;
use hmac::{Hmac, Mac};
use sha2::Sha256;

pub(crate) fn verify_stripe(headers: &HeaderMap, raw: &[u8], secret: &[u8]) -> bool {
    let Some(header) = header(headers, "stripe-signature") else {
        return false;
    };
    let mut timestamps = header
        .split(',')
        .filter_map(|s| s.trim().strip_prefix("t="));
    let Some(timestamp) = timestamps.next() else {
        return false;
    };
    timestamps.next().is_none() && verify(timestamp, header, raw, secret, Utc::now().timestamp())
}

pub(crate) fn verify_turmite(headers: &HeaderMap, raw: &[u8], secret: &[u8]) -> bool {
    match (
        header(headers, "x-turmite-timestamp"),
        header(headers, "x-turmite-signature"),
    ) {
        (Some(timestamp), Some(signature)) => {
            verify(timestamp, signature, raw, secret, Utc::now().timestamp())
        }
        _ => false,
    }
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

fn verify(timestamp: &str, signatures: &str, raw: &[u8], secret: &[u8], now: i64) -> bool {
    let Ok(time) = timestamp.parse::<i64>() else {
        return false;
    };
    if now.abs_diff(time) > 300 || secret.is_empty() {
        return false;
    }
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret) else {
        return false;
    };
    mac.update(timestamp.as_bytes());
    mac.update(b".");
    mac.update(raw);
    // Stripe can sign with two active keys during rotation.
    signatures.split(',').any(|item| {
        let Some(signature) = item.trim().strip_prefix("v1=") else {
            return false;
        };
        let mut bytes = [0; 32];
        hex::decode_to_slice(signature, &mut bytes).is_ok()
            && mac.clone().verify_slice(&bytes).is_ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signed(time: i64) -> String {
        let mut mac = Hmac::<Sha256>::new_from_slice(b"test").unwrap();
        mac.update(format!("{time}.{{}}").as_bytes());
        format!("v1={}", hex::encode(mac.finalize().into_bytes()))
    }

    #[test]
    fn signed_bytes_and_timestamp_are_required() {
        let now = Utc::now().timestamp();
        let signature = signed(now);
        let mut headers = HeaderMap::new();
        headers.insert(
            "stripe-signature",
            format!("t={now},v1=00, {signature}").parse().unwrap(),
        );
        assert!(verify_stripe(&headers, b"{}", b"test"));
        assert!(!verify_stripe(&headers, b"{ }", b"test"));
        assert!(!verify_stripe(&headers, b"{}", b"wrong secret"));
        headers.insert("x-turmite-signature", signature.parse().unwrap());
        assert!(!verify_turmite(&headers, b"{}", b"test"));
        headers.insert("x-turmite-timestamp", now.to_string().parse().unwrap());
        assert!(verify_turmite(&headers, b"{}", b"test"));
        assert!(!verify_turmite(&headers, b"[]", b"test"));
        for delta in [-301, 301] {
            let time = now + delta;
            assert!(!verify(
                &time.to_string(),
                &signed(time),
                b"{}",
                b"test",
                now
            ));
        }
    }
}
