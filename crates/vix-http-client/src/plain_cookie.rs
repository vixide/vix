//! Cookies over plain `http://` (T930): the policy that refuses a `Cookie`
//! header on a plain-HTTP request unless the user opted in and the host is
//! this machine.

use crate::Request;

/// Whether a `Cookie` header may travel over plain `http://` (T930).
///
/// A cookie is usually a session credential, and plain HTTP shows it to
/// everything on the path. HTTPS is never affected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PlainCookiePolicy {
    /// Refuse every plain-`http://` request that carries a `Cookie` header:
    /// the default, and what [`send_response_with`](crate::send_response_with) and
    /// [`send_response_capped`](crate::send_response_capped) use.
    #[default]
    Refuse,
    /// Allow one when the host is explicitly local: `localhost`, an address
    /// in `127.0.0.0/8`, or `::1` (see [`is_loopback_host`]). The user's
    /// explicit opt-in (`[http] allow_local_cookie` in Vix's settings).
    AllowLoopback,
}

/// Why a plain-`http://` request with a `Cookie` header is refused (T930).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PlainCookieRefusal {
    /// The opt-in is off ([`PlainCookiePolicy::Refuse`]).
    NotOptedIn,
    /// The opt-in is on, but the host is not loopback; holds the host as the
    /// URL names it (empty when the URL has none).
    NotLoopback(String),
}

impl std::fmt::Display for PlainCookieRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotOptedIn => f.write_str(
                "not sent: a Cookie header over plain http:// is off; to send one to this \
                 machine, set allow_local_cookie = true in the [http] settings, or use https://",
            ),
            Self::NotLoopback(host) => write!(
                f,
                "not sent: a Cookie header over plain http:// may go only to this machine \
                 (localhost, 127.0.0.0/8 or ::1), not '{host}'; use https://"
            ),
        }
    }
}

/// Whether `host` (a URL's host, IPv6 in brackets or not) is explicitly
/// local: `localhost` (any case), an IPv4 address in `127.0.0.0/8`, or the
/// IPv6 `::1` (T930). Nothing else counts: not a `*.localhost` or `.local`
/// name, a private (RFC 1918) or link-local address, or an IPv4-mapped
/// loopback, since each of those can reach another machine.
///
/// # Examples
///
/// ```
/// use vix_http_client::is_loopback_host;
/// assert!(is_loopback_host("localhost"));
/// assert!(is_loopback_host("127.0.0.1"));
/// assert!(is_loopback_host("[::1]"));
/// assert!(!is_loopback_host("192.168.1.2"));
/// assert!(!is_loopback_host("localhost.example.com"));
/// ```
#[must_use]
pub fn is_loopback_host(host: &str) -> bool {
    let bare = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    bare.eq_ignore_ascii_case("localhost")
        || bare
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// Why `req` may not be sent under `policy`, or `None` when it may (T930):
/// a request that carries a `Cookie` header (any case) to a plain
/// `http://` URL is refused unless `policy` is
/// [`PlainCookiePolicy::AllowLoopback`] and the URL's host is loopback
/// ([`is_loopback_host`]). A request without a `Cookie` header, or to an
/// `https://` URL, is never refused here.
///
/// # Examples
///
/// ```
/// use vix_http_client::{PlainCookiePolicy, PlainCookieRefusal, parse_request, plain_cookie_refusal};
/// let local = parse_request("GET http://127.0.0.1:8080/\nCookie: s=1\n").unwrap();
/// assert_eq!(plain_cookie_refusal(&local, PlainCookiePolicy::Refuse), Some(PlainCookieRefusal::NotOptedIn));
/// assert_eq!(plain_cookie_refusal(&local, PlainCookiePolicy::AllowLoopback), None);
/// let tls = parse_request("GET https://example.com/\nCookie: s=1\n").unwrap();
/// assert_eq!(plain_cookie_refusal(&tls, PlainCookiePolicy::Refuse), None);
/// ```
#[must_use]
pub fn plain_cookie_refusal(
    req: &Request,
    policy: PlainCookiePolicy,
) -> Option<PlainCookieRefusal> {
    let has_cookie = req
        .headers
        .iter()
        .any(|(name, _)| name.trim().eq_ignore_ascii_case("cookie"));
    let url = req.url.trim_start();
    let plain = url
        .get(..7)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("http://"));
    if !has_cookie || !plain {
        return None;
    }
    if policy == PlainCookiePolicy::Refuse {
        return Some(PlainCookieRefusal::NotOptedIn);
    }
    let host = url
        .parse::<ureq::http::Uri>()
        .ok()
        .and_then(|uri| uri.host().map(str::to_owned))
        .unwrap_or_default();
    if is_loopback_host(&host) {
        None
    } else {
        Some(PlainCookieRefusal::NotLoopback(host))
    }
}

#[cfg(test)]
mod plain_cookie_tests {
    use super::*;
    use crate::{HttpError, Timeouts, send_response, send_response_with_policy};

    fn req(url: &str, headers: &[(&str, &str)]) -> Request {
        Request {
            method: "GET".into(),
            url: url.into(),
            headers: headers
                .iter()
                .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
                .collect(),
            body: String::new(),
        }
    }

    #[test]
    fn loopback_hosts_are_localhost_127_slash_8_and_ipv6_one() {
        for host in [
            "localhost",
            "LocalHost",
            "127.0.0.1",
            "127.9.9.9",
            "[::1]",
            "::1",
        ] {
            assert!(is_loopback_host(host), "{host}");
        }
        for host in [
            "",
            "localhost.",
            "app.localhost",
            "printer.local",
            "localhost.example.com",
            "10.0.0.1",
            "192.168.1.2",
            "169.254.1.1",
            "0.0.0.0",
            "[::]",
            "[::ffff:127.0.0.1]",
            "[fe80::1]",
            "example.com",
            "127.1",
        ] {
            assert!(!is_loopback_host(host), "{host}");
        }
    }

    #[test]
    fn a_plain_http_cookie_needs_the_opt_in() {
        let r = req("http://127.0.0.1:8080/x", &[("Cookie", "s=1")]);
        assert_eq!(
            plain_cookie_refusal(&r, PlainCookiePolicy::Refuse),
            Some(PlainCookieRefusal::NotOptedIn)
        );
        assert_eq!(
            plain_cookie_refusal(&r, PlainCookiePolicy::AllowLoopback),
            None
        );
        assert_eq!(PlainCookiePolicy::default(), PlainCookiePolicy::Refuse);
    }

    #[test]
    fn the_opt_in_covers_loopback_hosts_only() {
        for url in [
            "http://localhost:3000/",
            "HTTP://[::1]:8080/",
            "http://user@127.0.0.2/",
        ] {
            let r = req(url, &[("cookie", "s=1")]);
            assert_eq!(
                plain_cookie_refusal(&r, PlainCookiePolicy::AllowLoopback),
                None,
                "{url}"
            );
        }
        for (url, host) in [
            ("http://192.168.1.2/", "192.168.1.2"),
            ("http://app.localhost/", "app.localhost"),
            ("http://example.com/", "example.com"),
            ("http://localhost@example.com/", "example.com"),
        ] {
            let r = req(url, &[("COOKIE", "s=1")]);
            assert_eq!(
                plain_cookie_refusal(&r, PlainCookiePolicy::AllowLoopback),
                Some(PlainCookieRefusal::NotLoopback(host.to_owned())),
                "{url}"
            );
        }
    }

    #[test]
    fn https_and_cookieless_requests_are_never_refused() {
        let tls = req("https://example.com/", &[("Cookie", "s=1")]);
        assert_eq!(plain_cookie_refusal(&tls, PlainCookiePolicy::Refuse), None);
        let plain = req("http://example.com/", &[("Authorization", "Bearer x")]);
        assert_eq!(
            plain_cookie_refusal(&plain, PlainCookiePolicy::Refuse),
            None
        );
        // A header that merely contains the word is not a cookie.
        let other = req(
            "http://example.com/",
            &[("Set-Cookie", "s=1"), ("X-Cookie-Note", "1")],
        );
        assert_eq!(
            plain_cookie_refusal(&other, PlainCookiePolicy::Refuse),
            None
        );
    }

    #[test]
    fn a_refused_request_is_an_error_that_was_not_sent() {
        let r = req("http://example.com/", &[("Cookie", "s=1")]);
        let err =
            send_response_with_policy(&r, Timeouts::DEFAULT, PlainCookiePolicy::AllowLoopback)
                .expect_err("refused before connecting");
        assert!(matches!(
            err,
            HttpError::PlainHttpCookie(PlainCookieRefusal::NotLoopback(_))
        ));
        assert!(err.not_sent());
        assert!(err.to_string().contains("only to this machine"), "{err}");
        let err = send_response(&r).expect_err("refused without the opt-in");
        assert!(matches!(
            err,
            HttpError::PlainHttpCookie(PlainCookieRefusal::NotOptedIn)
        ));
        assert!(err.to_string().contains("allow_local_cookie"), "{err}");
    }
}
