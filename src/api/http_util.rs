//! Shared HTTP cookie and origin helpers for API and phone/LAN handlers.

use axum::http::{HeaderMap, HeaderValue, header};
use cookie::{Cookie, SameSite, time::Duration as CookieDuration};

/// Cookie carrying a paired remote device's opaque session secret.
pub const DEVICE_COOKIE: &str = "carrel_device";

/// Default sliding lifetime for a remote device cookie (30 days in seconds).
pub const DEVICE_COOKIE_MAX_AGE: u64 = 30 * 24 * 60 * 60;

/// Extracts a named cookie value from an HTTP `Cookie` header string.
pub fn cookie_from_str(raw: &str, name: &str) -> Option<String> {
    Cookie::split_parse(raw)
        .flatten()
        .find(|c| c.name() == name)
        .map(|c| c.value_trimmed().to_owned())
}

/// Extracts a named cookie value from request `Cookie` headers.
pub fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|raw| cookie_from_str(raw, name))
}

/// Appends a `Set-Cookie` header for `DEVICE_COOKIE`.
pub fn set_device_cookie(headers: &mut HeaderMap, value: &str, max_age_secs: u64, secure: bool) {
    let max_age = i64::try_from(max_age_secs).unwrap_or(i64::MAX);
    let cookie = Cookie::build((DEVICE_COOKIE, value))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Strict)
        .secure(secure)
        .max_age(CookieDuration::seconds(max_age))
        .build();
    if let Ok(header_value) = HeaderValue::from_str(&cookie.to_string()) {
        headers.append(header::SET_COOKIE, header_value);
    }
}

/// Extracts the normalized `host[:port]` authority from an `http` or `https` `Origin` header.
pub fn origin_authority(origin: &str) -> Option<String> {
    let parsed = url::Url::parse(origin.trim()).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    let host = parsed.host_str()?;
    if host.is_empty() {
        return None;
    }
    Some(match parsed.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    })
}

/// Extract the lowercase hostname from a `Host` header or `host[:port]` authority.
/// Handles bare IPv6 literals (`::1`), bracketed IPv6 (`[::1]:4517`), and IPv4/hostnames;
/// rejects malformed unclosed brackets (`[::1`).
pub(crate) fn host_name(raw: &str) -> String {
    let raw = raw.trim();
    if raw.parse::<std::net::Ipv6Addr>().is_ok() {
        return raw.to_ascii_lowercase();
    }
    let host = if let Some(rest) = raw.strip_prefix('[') {
        match rest.split_once(']') {
            Some((host, tail)) if tail.is_empty() || tail.starts_with(':') => host,
            _ => "",
        }
    } else {
        raw.split_once(':').map_or(raw, |(host, _)| host)
    };
    host.to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_name_handles_bare_and_bracketed_ipv6_and_rejects_unclosed() {
        assert_eq!(host_name("::1"), "::1");
        assert_eq!(host_name("[::1]"), "::1");
        assert_eq!(host_name("[::1]:4517"), "::1");
        assert_eq!(host_name("[::1"), "");
        assert_eq!(host_name("[::1]extra"), "");
        assert_eq!(host_name("localhost:4517"), "localhost");
        assert_eq!(host_name("LOCALHOST"), "localhost");
        assert_eq!(host_name("127.0.0.1:4517"), "127.0.0.1");
        assert_eq!(host_name("2001:DB8::1"), "2001:db8::1");
    }

    #[test]
    fn cookie_from_str_extracts_named_cookie() {
        assert_eq!(
            cookie_from_str("foo=bar; carrel_device=tok123; baz=qux", DEVICE_COOKIE).as_deref(),
            Some("tok123")
        );
        assert_eq!(
            cookie_from_str("foo=bar; carrel_device=\"quoted\"", DEVICE_COOKIE).as_deref(),
            Some("quoted")
        );
        assert_eq!(cookie_from_str("foo=bar", DEVICE_COOKIE), None);
    }

    #[test]
    fn cookie_value_reads_all_cookie_headers() {
        let mut headers = HeaderMap::new();
        headers.append(header::COOKIE, HeaderValue::from_static("a=1"));
        headers.append(
            header::COOKIE,
            HeaderValue::from_static("carrel_device=abc; b=2"),
        );
        assert_eq!(
            cookie_value(&headers, DEVICE_COOKIE).as_deref(),
            Some("abc")
        );
    }

    #[test]
    fn set_device_cookie_formats_expected_attributes() {
        let mut headers = HeaderMap::new();
        set_device_cookie(&mut headers, "tok", 3600, true);
        let raw = headers
            .get(header::SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .unwrap();
        assert!(raw.starts_with("carrel_device=tok;"), "got {raw}");
        assert!(raw.contains("HttpOnly"), "got {raw}");
        assert!(raw.contains("SameSite=Strict"), "got {raw}");
        assert!(raw.contains("Secure"), "got {raw}");
        assert!(raw.contains("Path=/"), "got {raw}");
        assert!(raw.contains("Max-Age=3600"), "got {raw}");

        let mut cleared = HeaderMap::new();
        set_device_cookie(&mut cleared, "", 0, false);
        let raw_cleared = cleared
            .get(header::SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .unwrap();
        assert!(!raw_cleared.contains("Secure"), "got {raw_cleared}");
        assert!(raw_cleared.contains("Max-Age=0"), "got {raw_cleared}");
    }

    #[test]
    fn origin_authority_parses_http_and_https_with_ipv6_and_ports() {
        assert_eq!(
            origin_authority("http://localhost:4200").as_deref(),
            Some("localhost:4200")
        );
        assert_eq!(
            origin_authority("https://[::1]:8443/path").as_deref(),
            Some("[::1]:8443")
        );
        assert_eq!(
            origin_authority("https://my-host.ts.net").as_deref(),
            Some("my-host.ts.net")
        );
        assert_eq!(origin_authority("null"), None);
        assert_eq!(origin_authority("evil.com"), None);
        assert_eq!(origin_authority("ftp://localhost:21"), None);
        assert_eq!(origin_authority("http://user@localhost:4200"), None);
    }
}
