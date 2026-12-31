//! Whether a request may follow redirects (T1142).
//!
//! `ureq` drops `Authorization` when a redirect leaves the origin and forwards
//! every other header. A request may name a secret in any header of its own,
//! so only one that carries nothing but headers known to hold no secret
//! follows redirects.

#![cfg_attr(
    not(test),
    deny(
        clippy::arithmetic_side_effects,
        clippy::integer_division,
        clippy::modulo_arithmetic,
        clippy::as_conversions,
        clippy::indexing_slicing,
        clippy::string_slice
    )
)]

/// Header names, in lower case, that may go wherever a redirect points.
const FORWARDABLE: [&str; 15] = [
    "accept",
    "accept-charset",
    "accept-encoding",
    "accept-language",
    // `ureq` drops it itself across origins.
    "authorization",
    "cache-control",
    "content-type",
    "if-match",
    "if-modified-since",
    "if-none-match",
    "if-unmodified-since",
    "pragma",
    "prefer",
    "range",
    "user-agent",
];

/// Whether a request with `headers` may follow redirects.
pub(crate) fn may_follow(headers: &[(String, String)]) -> bool {
    headers
        .iter()
        .all(|(name, _)| FORWARDABLE.contains(&name.to_ascii_lowercase().as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(names: &[&str]) -> Vec<(String, String)> {
        names
            .iter()
            .map(|n| ((*n).to_string(), "v".to_string()))
            .collect()
    }

    #[test]
    fn only_requests_without_headers_of_their_own_follow_redirects() {
        assert!(may_follow(&[]));
        assert!(may_follow(&headers(&[
            "Accept",
            "AUTHORIZATION",
            "User-Agent"
        ])));
        for name in [
            "Cookie",
            "X-API-Key",
            "PRIVATE-TOKEN",
            "X-Amz-Security-Token",
        ] {
            assert!(!may_follow(&headers(&["Accept", name])), "{name}");
        }
    }
}
