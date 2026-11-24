// Go's pure trust chain: peerIP → viaProxy → fromInternet/clientIP/secure.
#![allow(dead_code)]

#[path = "../src/api/mod.rs"]
mod api;
#[path = "../src/app.rs"]
mod app;
#[path = "../src/config.rs"]
mod config;
#[path = "../src/fsutil.rs"]
mod fsutil;
#[path = "../src/library.rs"]
mod library;
#[path = "../src/model.rs"]
mod model;

use api::listener::RequestTrust;
use axum::http::HeaderMap;
use std::net::SocketAddr;

fn peer(ip: &str) -> SocketAddr {
    format!("{ip}:51000").parse().unwrap()
}

fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (name, value) in pairs {
        map.append(
            axum::http::HeaderName::from_bytes(name.as_bytes()).unwrap(),
            axum::http::HeaderValue::from_str(value).unwrap(),
        );
    }
    map
}

const PROXY: [(&str, &str); 2] = [
    ("x-forwarded-for", "100.64.0.9"),
    ("x-forwarded-proto", "https"),
];

#[test]
fn forwarded_headers_need_loopback_peer() {
    let lan = RequestTrust::from_peer_and_headers(peer("192.168.1.30"), &headers(&PROXY));
    assert!(!lan.via_proxy);
    assert!(!lan.from_internet);
    assert!(!lan.secure);
    assert_eq!(lan.client_ip, "192.168.1.30");

    let local = RequestTrust::from_peer_and_headers(peer("127.0.0.1"), &headers(&PROXY));
    assert!(local.via_proxy);
    assert_eq!(local.client_ip, "100.64.0.9");
    assert!(local.secure);
}

#[test]
fn funnel_header_without_proxy_headers_is_ignored() {
    let trust = RequestTrust::from_peer_and_headers(
        peer("127.0.0.1"),
        &headers(&[("tailscale-funnel-request", "?1")]),
    );
    assert!(!trust.via_proxy);
    assert!(!trust.from_internet);
    assert!(!trust.secure);
    assert_eq!(trust.client_ip, "127.0.0.1");
}

#[test]
fn funnel_header_must_match_exactly() {
    for value in ["1", "?2", "?1 ", " ?1"] {
        let forwarded = [
            ("x-forwarded-for", "100.64.0.7"),
            ("tailscale-funnel-request", value),
        ];
        let trust = RequestTrust::from_peer_and_headers(peer("127.0.0.1"), &headers(&forwarded));
        assert!(!trust.from_internet, "accepted {value:?}");
    }
    let forwarded = [
        ("x-forwarded-for", "100.64.0.7"),
        ("tailscale-funnel-request", "?1"),
    ];
    let trust = RequestTrust::from_peer_and_headers(peer("127.0.0.1"), &headers(&forwarded));
    assert!(trust.from_internet);
}

#[test]
fn client_ip_uses_first_forwarded_hop() {
    let forwarded = [
        ("x-forwarded-for", " 203.0.113.9 , 10.0.0.1"),
        ("x-forwarded-proto", "http"),
    ];
    let trust = RequestTrust::from_peer_and_headers(peer("[::1]"), &headers(&forwarded));
    assert_eq!(trust.client_ip, "203.0.113.9");
    assert!(!trust.secure);

    // An empty first hop falls back to the TCP peer, like Go's clientIP.
    let forwarded = [
        ("x-forwarded-for", " , 10.0.0.1"),
        ("x-forwarded-proto", "http"),
    ];
    let trust = RequestTrust::from_peer_and_headers(peer("127.0.0.1"), &headers(&forwarded));
    assert_eq!(trust.client_ip, "127.0.0.1");
}

#[test]
fn secure_requires_trusted_forwarded_https() {
    let https = [
        ("x-forwarded-for", "100.64.0.9"),
        ("x-forwarded-proto", "HTTPS"),
    ];
    assert!(RequestTrust::from_peer_and_headers(peer("[::1]"), &headers(&https)).secure);
    let http = [
        ("x-forwarded-for", "100.64.0.9"),
        ("x-forwarded-proto", "http"),
    ];
    assert!(!RequestTrust::from_peer_and_headers(peer("127.0.0.1"), &headers(&http)).secure);
    assert!(!RequestTrust::from_peer_and_headers(peer("192.168.1.30"), &headers(&https)).secure);
}
