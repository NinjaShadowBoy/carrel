// Offline contract tests for the second (phone/LAN) listener gate.

use carrel_rs::{api, remote};
mod support;

use axum::{Router, http::StatusCode, middleware};
use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
};
use support::*;

use carrel_rs::api::listener::{LanHosts, ListenerMode, listener_gate};
use carrel_rs::remote::{
    InterfaceAddress, OsSnapshot, RemoteState, RuntimeUpdate, TailscaleProbe,
    parse_tailscale_status, rank_addresses,
};

type Shared = Arc<RemoteState>;

const LAN_HOST: &str = "192.168.1.10:4580";
const LAN_ORIGIN: &str = "http://192.168.1.10:4580";
const LAN_PEER_IP: &str = "192.168.1.20";
const JSON: (&str, &str) = ("Content-Type", "application/json");
const X_CARREL: (&str, &str) = ("X-Carrel", "1");

fn peer(ip: &str) -> SocketAddr {
    format!("{ip}:51000").parse().unwrap()
}

struct Harness {
    _lib: tempfile::TempDir,
    _web: tempfile::TempDir,
    owner: Router,
    lan: Router,
    remote: Shared,
}

fn gated(router: Router, mode: ListenerMode, hosts: LanHosts, remote: Shared) -> Router {
    router.layer(middleware::from_fn(move |request, next| {
        listener_gate(mode, hosts.clone(), remote.clone(), request, next)
    }))
}

fn harness() -> Harness {
    let (lib, _) = build_library();
    let web = tempfile::tempdir().unwrap();
    std::fs::write(web.path().join("index.html"), "<html></html>").unwrap();

    let state = app_state(lib.path());
    let events = Arc::new(api::event_hub::EventHub::default());
    let remote = Arc::new(RemoteState::default());
    remote
        .set_runtime(RuntimeUpdate {
            enabled: Some(true),
            hosts: Some(vec!["pc.local".to_owned()]),
            ..Default::default()
        })
        .unwrap();
    let base = api::app_with_shared(state, web.path().to_path_buf(), events, remote.clone());
    let hosts = LanHosts::with_primary_ip("192.168.1.10");

    Harness {
        _lib: lib,
        _web: web,
        owner: gated(
            base.clone(),
            ListenerMode::Owner,
            hosts.clone(),
            remote.clone(),
        ),
        lan: gated(base, ListenerMode::Lan, hosts, remote.clone()),
        remote,
    }
}

fn lan_headers<'a>(extra: &'a [(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut headers = vec![("Host", LAN_HOST), ("Origin", LAN_ORIGIN)];
    headers.extend_from_slice(extra);
    headers
}

/// Create one owner-side pairing or invite and return its one-time code.
async fn owner_code(h: &Harness, route: &str, body: &str) -> String {
    let (status, body, _) = request(&h.owner, "POST", route, &[JSON], body).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    value(&body)["code"].as_str().unwrap().to_owned()
}

fn cookie(headers: &axum::http::HeaderMap) -> String {
    headers
        .get(axum::http::header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned()
}

async fn pair(h: &Harness, scope: &str, code: &str) -> String {
    h.remote.set_codes([code]);
    let body = format!(r#"{{"scope":"{scope}"}}"#);
    let (status, body, _) = request(&h.owner, "POST", "/api/remote/pairing", &[JSON], &body).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));

    let body = format!(r#"{{"code":"{code}","name":"Phone"}}"#);
    let extra = [JSON, X_CARREL];
    let (status, body, headers) = request(
        &h.lan,
        "POST",
        "/api/remote/pair",
        &lan_headers(&extra),
        &body,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    cookie(&headers)
}

/// Pair a guest with a fixed learner, returning the device cookie.
async fn pair_guest(h: &Harness, learner: &str, code: &str) -> String {
    h.remote.set_codes([code]);
    let body = format!(r#"{{"scope":"guest","learner":"{learner}"}}"#);
    let (status, body, _) = request(&h.owner, "POST", "/api/remote/pairing", &[JSON], &body).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));

    let body = format!(r#"{{"code":"{code}","name":"Phone"}}"#);
    let extra = [JSON, X_CARREL];
    let (status, body, headers) = request(
        &h.lan,
        "POST",
        "/api/remote/pair",
        &lan_headers(&extra),
        &body,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    cookie(&headers)
}

async fn post_job_for(h: &Harness, learner: &str) -> String {
    let body =
        format!(r#"{{"type":"lesson.create","course":"C","params":{{"learner":"{learner}"}}}}"#);
    let (status, body, _) = request(&h.owner, "POST", "/api/jobs", &[JSON], &body).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let job: serde_json::Value = serde_json::from_slice(&body).unwrap();
    job["id"].as_str().unwrap().to_owned()
}

fn value(body: &[u8]) -> serde_json::Value {
    serde_json::from_slice(body).unwrap()
}

#[tokio::test]
async fn unpaired_lan_serves_spa_but_guards_api() {
    let h = harness();

    let (status, _, headers) = request(&h.lan, "GET", "/", &lan_headers(&[]), "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["referrer-policy"], "no-referrer");
    assert_eq!(headers["x-frame-options"], "DENY");

    let (status, body, _) = request(&h.lan, "GET", "/api/app", &lan_headers(&[]), "").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(String::from_utf8_lossy(&body).contains("not paired"));

    let (status, _, _) = request(
        &h.lan,
        "POST",
        "/api/remote/pair",
        &lan_headers(&[JSON, X_CARREL]),
        r#"{"code":"guess"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _, _) = request(
        &h.lan,
        "POST",
        "/api/remote/pair",
        &lan_headers(&[JSON, ("X-Carrel", "")]),
        r#"{"code":"guess"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // The PC cannot pair itself; the owner gate short-circuits before routing.
    let (status, body, _) = request(
        &h.owner,
        "POST",
        "/api/remote/pair",
        &[JSON],
        r#"{"code":"guess"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(String::from_utf8_lossy(&body).contains("not the PC"));
}

#[tokio::test]
async fn paired_study_device_can_study_but_not_own() {
    let h = harness();
    let device_cookie = pair(&h, "study", "lan-study-code").await;

    let read = [("Cookie", device_cookie.as_str())];
    let (status, body, _) = request(&h.lan, "GET", "/api/app", &lan_headers(&read), "").await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));

    let owner_calls: [(&str, &str, &str); 6] = [
        ("GET", "/api/remote", ""),
        ("PUT", "/api/app/settings", "{}"),
        ("POST", "/api/app/library", "{}"),
        ("GET", "/api/fs/dirs", ""),
        ("POST", "/api/tools/opencode/install", "{}"),
        ("GET", "/api/courses/C/exam/export", ""),
    ];
    for (method, uri, body) in owner_calls {
        let extra = [("Cookie", device_cookie.as_str()), JSON, X_CARREL];
        let (status, _, _) = request(&h.lan, method, uri, &lan_headers(&extra), body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
    }

    for uri in [
        "/api/courses",
        "/api/courses/C/lessons/0001-a",
        "/api/courses/C/glossary",
        "/api/changelog",
    ] {
        let extra = [("Cookie", device_cookie.as_str())];
        let (status, body, _) = request(&h.lan, "GET", uri, &lan_headers(&extra), "").await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{uri}: {}",
            String::from_utf8_lossy(&body)
        );
    }
    let extra = [("Cookie", device_cookie.as_str()), JSON, X_CARREL];
    let (status, body, _) = request(
        &h.lan,
        "POST",
        "/api/courses/C/exam/attempts",
        &lan_headers(&extra),
        r#"{"count":2}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));

    // Go's deviceJobs whitelist, not every job type.
    let (status, _, _) = request(
        &h.lan,
        "POST",
        "/api/jobs",
        &lan_headers(&extra),
        r#"{"type":"course.plan","course":"C"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, body, _) = request(
        &h.lan,
        "POST",
        "/api/jobs",
        &lan_headers(&extra),
        r#"{"type":"lesson.create","course":"nope"}"#,
    )
    .await;
    assert_ne!(
        status,
        StatusCode::FORBIDDEN,
        "{}",
        String::from_utf8_lossy(&body)
    );
}

#[tokio::test]
async fn host_origin_and_configured_names_are_checked() {
    let h = harness();
    let device_cookie = pair(&h, "study", "lan-host-code").await;

    // Configured extra name is accepted.
    let headers = [
        ("Host", "pc.local:4580"),
        ("Origin", "http://pc.local:4580"),
        ("Cookie", device_cookie.as_str()),
    ];
    let (status, _, _) = request(&h.lan, "GET", "/api/app", &headers, "").await;
    assert_eq!(status, StatusCode::OK);

    // The removed stub tailnet name is no longer implicitly allowed.
    let headers = [
        ("Host", "pc.tail1234.ts.net:4580"),
        ("Origin", "http://pc.tail1234.ts.net:4580"),
    ];
    let (status, body, _) = request(&h.lan, "GET", "/", &headers, "").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(&body[..], b"forbidden host");

    let cases: [(&str, &str); 3] = [
        ("evil.example:4580", "http://evil.example:4580"),
        (LAN_HOST, "http://evil.example"),
        ("pc.tail9999.ts.net:4580", "http://pc.tail9999.ts.net:4580"),
    ];
    for (host, origin) in cases {
        let headers = [("Host", host), ("Origin", origin)];
        let (status, body, _) = request(&h.lan, "GET", "/api/app", &headers, "").await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body == b"forbidden host" || body == b"forbidden origin");
    }
}

#[test]
fn host_allowlist_normalizes_bare_ipv6() {
    let hosts = LanHosts::with_primary_ip("192.168.1.10");
    let configured = vec!["2001:db8::1".to_owned(), "pc.local".to_owned()];
    for host in [
        "::1",
        "2001:db8::1",
        "[::1]:4580",
        "PC.LOCAL",
        "192.168.1.10:4580",
    ] {
        assert!(hosts.allowed(host, &configured), "{host}");
    }
    for host in ["", "evil.example"] {
        assert!(!hosts.allowed(host, &configured), "{host}");
    }
}

#[test]
fn bracketed_ipv6_is_a_valid_tailscale_proxy_target() {
    let status = r#"{
        "BackendState": "Running",
        "Self": {"HostName": "pc-desk", "DNSName": "PC.tail1234.ts.net.", "UserID": 1},
        "User": {},
        "Peer": {}
    }"#;
    let serve = r#"{
        "Web": {
            "pc.tail1234.ts.net:443": {"Handlers": {"/": {"Proxy": "http://[::1]:4580"}}}
        },
        "AllowFunnel": {}
    }"#;
    let parsed = parse_tailscale_status(status.as_bytes(), serve.as_bytes(), 4580);
    assert!(parsed.serving, "{parsed:?}");
    assert_eq!(parsed.url.as_deref(), Some("https://pc.tail1234.ts.net/"));

    let hosts = LanHosts::with_primary_ip("192.168.1.10");
    assert!(hosts.allowed("[::1]:4580", &[]));
}

#[tokio::test]
async fn bracketed_ipv6_host_and_origin_are_accepted() {
    let h = harness();
    let headers = [("Host", "[::1]:4580"), ("Origin", "http://[::1]:4580")];
    let (status, body, _) = request(&h.lan, "GET", "/", &headers, "").await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
}

#[tokio::test]
async fn lan_hosts_follow_runtime_updates_without_restart() {
    let h = harness();
    let headers = [
        ("Host", "new-name.local:4580"),
        ("Origin", "http://new-name.local:4580"),
    ];
    let (status, body, _) = request(&h.lan, "GET", "/", &headers, "").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(&body[..], b"forbidden host");

    let (status, body, _) = request(
        &h.owner,
        "PUT",
        "/api/remote",
        &[JSON],
        r#"{"hosts":["new-name.local"]}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));

    let (status, body, _) = request(&h.lan, "GET", "/", &headers, "").await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
}

#[tokio::test]
async fn spoofed_forwarded_headers_from_lan_peer_are_ignored() {
    let h = harness();
    let code = owner_code(&h, "/api/remote/pairing", r#"{"scope":"study"}"#).await;
    let extra = [
        JSON,
        X_CARREL,
        ("tailscale-funnel-request", "?1"),
        ("x-forwarded-proto", "https"),
        ("x-forwarded-for", "203.0.113.9"),
    ];
    let body = format!(r#"{{"code":"{code}","name":"Phone"}}"#);
    let (status, body, headers) = request_from(
        peer(LAN_PEER_IP),
        &h.lan,
        "POST",
        "/api/remote/pair",
        &lan_headers(&extra),
        &body,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let device = value(&body);
    assert_eq!(device["scope"], "study");
    assert_eq!(device["last_ip"], LAN_PEER_IP);
    let set_cookie = headers[axum::http::header::SET_COOKIE].to_str().unwrap();
    assert!(!set_cookie.contains("Secure"));
}

#[tokio::test]
async fn funnel_from_loopback_peer_is_guest_only() {
    let h = harness();
    let study_code = owner_code(&h, "/api/remote/pairing", r#"{"scope":"study"}"#).await;
    let guest_code = owner_code(&h, "/api/remote/invites", r#"{"scope":"guest"}"#).await;
    let extra = [
        JSON,
        X_CARREL,
        ("x-forwarded-for", "100.64.0.7"),
        ("x-forwarded-proto", "https"),
        ("tailscale-funnel-request", "?1"),
    ];

    let body = format!(r#"{{"code":"{study_code}","name":"Study"}}"#);
    let (status, body, _) = request_from(
        peer("127.0.0.1"),
        &h.lan,
        "POST",
        "/api/remote/pair",
        &lan_headers(&extra),
        &body,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "{}",
        String::from_utf8_lossy(&body)
    );
    // PairAs rejects a non-guest code in the guest bucket, leaving the guest
    // invite below usable.
    assert!(String::from_utf8_lossy(&body).contains("pairing code"));

    let body = format!(r#"{{"code":"{guest_code}","name":"Guest"}}"#);
    let (status, body, headers) = request_from(
        peer("127.0.0.1"),
        &h.lan,
        "POST",
        "/api/remote/pair",
        &lan_headers(&extra),
        &body,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let device = value(&body);
    assert_eq!(device["scope"], "guest");
    assert_eq!(device["last_ip"], "100.64.0.7");
    assert!(
        headers[axum::http::header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Secure")
    );
}

#[tokio::test]
async fn non_guest_device_cannot_use_funnel_address() {
    let h = harness();
    let device_cookie = pair(&h, "study", "lan-private-code").await;
    let extra = [
        ("Cookie", device_cookie.as_str()),
        ("x-forwarded-for", "100.64.0.7"),
        ("tailscale-funnel-request", "?1"),
    ];
    let (status, body, _) = request_from(
        peer("127.0.0.1"),
        &h.lan,
        "GET",
        "/api/app",
        &lan_headers(&extra),
        "",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "{}",
        String::from_utf8_lossy(&body)
    );
    assert!(String::from_utf8_lossy(&body).contains("guests"));

    // The same device still works from its private address.
    let extra = [("Cookie", device_cookie.as_str())];
    let (status, _, _) = request_from(
        peer(LAN_PEER_IP),
        &h.lan,
        "GET",
        "/api/app",
        &lan_headers(&extra),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn trusted_forwarded_ip_is_recorded_as_last_ip() {
    let h = harness();
    let code = owner_code(&h, "/api/remote/pairing", r#"{"scope":"study"}"#).await;
    let extra = [
        JSON,
        X_CARREL,
        ("x-forwarded-for", " 100.64.0.7 , 10.0.0.1"),
    ];
    let body = format!(r#"{{"code":"{code}","name":"Phone"}}"#);
    let (status, body, headers) = request_from(
        peer("127.0.0.1"),
        &h.lan,
        "POST",
        "/api/remote/pair",
        &lan_headers(&extra),
        &body,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert_eq!(value(&body)["last_ip"], "100.64.0.7");

    // Authenticated calls refresh last_ip from the same trusted chain.
    let cookie = cookie(&headers);
    let extra = [
        ("Cookie", cookie.as_str()),
        ("x-forwarded-for", "198.51.100.2"),
    ];
    let (status, body, _) = request_from(
        peer("127.0.0.1"),
        &h.lan,
        "GET",
        "/api/app",
        &lan_headers(&extra),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert_eq!(value(&body)["device"]["last_ip"], "198.51.100.2");
}

#[tokio::test]
async fn secure_cookie_only_with_trusted_forwarded_https() {
    let h = harness();
    let mut codes = Vec::new();
    for _ in 0..3 {
        codes.push(owner_code(&h, "/api/remote/invites", r#"{"scope":"guest"}"#).await);
    }
    let https = [
        JSON,
        X_CARREL,
        ("x-forwarded-for", "100.64.0.9"),
        ("x-forwarded-proto", "https"),
    ];
    let pair = |code: &str| format!(r#"{{"code":"{code}","name":"Guest"}}"#);

    let (status, body, headers) = request_from(
        peer("127.0.0.1"),
        &h.lan,
        "POST",
        "/api/remote/pair",
        &lan_headers(&https),
        &pair(&codes[0]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert!(
        headers[axum::http::header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Secure")
    );

    let (status, body, headers) = request_from(
        peer(LAN_PEER_IP),
        &h.lan,
        "POST",
        "/api/remote/pair",
        &lan_headers(&https),
        &pair(&codes[1]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert!(
        !headers[axum::http::header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Secure")
    );

    let http = [
        JSON,
        X_CARREL,
        ("x-forwarded-for", "100.64.0.9"),
        ("x-forwarded-proto", "http"),
    ];
    let (status, body, headers) = request_from(
        peer("127.0.0.1"),
        &h.lan,
        "POST",
        "/api/remote/pair",
        &lan_headers(&http),
        &pair(&codes[2]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert!(
        !headers[axum::http::header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Secure")
    );
}

#[tokio::test]
async fn sliding_app_cookie_is_secure_only_for_trusted_forwarded_https() {
    let h = harness();
    let device_cookie = pair(&h, "study", "app-slide-code").await;
    for (peer_ip, expect_secure) in [("127.0.0.1", true), (LAN_PEER_IP, false)] {
        let extra = [
            ("Cookie", device_cookie.as_str()),
            ("x-forwarded-for", "100.64.0.9"),
            ("x-forwarded-proto", "https"),
        ];
        let (status, _, headers) = request_from(
            peer(peer_ip),
            &h.lan,
            "GET",
            "/api/app",
            &lan_headers(&extra),
            "",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let set_cookie = headers[axum::http::header::SET_COOKIE].to_str().unwrap();
        assert_eq!(set_cookie.contains("; Secure"), expect_secure, "{peer_ip}");
    }
}

#[tokio::test]
async fn read_scope_device_cannot_write() {
    let h = harness();
    let device_cookie = pair(&h, "read", "lan-read-code").await;
    let extra = [("Cookie", device_cookie.as_str())];
    let (status, _, _) = request(
        &h.lan,
        "GET",
        "/api/courses/C/glossary",
        &lan_headers(&extra),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let extra = [("Cookie", device_cookie.as_str()), JSON, X_CARREL];
    let (status, _, _) = request(
        &h.lan,
        "POST",
        "/api/courses/C/exam/attempts",
        &lan_headers(&extra),
        r#"{}"#,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[test]
fn effective_bind_and_saved_runtime_resolve() {
    use carrel_rs::remote::{effective_bind_for, listen_host, parse_saved_runtime};

    assert_eq!(effective_bind_for("", true), "127.0.0.1");
    assert_eq!(effective_bind_for("", false), "");
    assert_eq!(effective_bind_for("0.0.0.0", false), "");
    assert_eq!(effective_bind_for("::", false), "");
    assert_eq!(effective_bind_for("192.168.1.10", true), "192.168.1.10");
    assert_eq!(listen_host(""), "0.0.0.0");
    assert_eq!(listen_host("::"), "[::]");
    assert_eq!(listen_host("192.168.1.10"), "192.168.1.10");

    let saved = parse_saved_runtime(
        br#"{"remote":{"enabled":true,"port":5000,"hosts":[" pc.local ",""],"local_only":false}}"#,
    );
    assert!(saved.enabled);
    assert_eq!(saved.port, 5000);
    assert_eq!(saved.hosts, vec!["pc.local"]);
    assert!(!saved.local_only);
    let fallback = parse_saved_runtime(br#"{"remote":{"port":80}}"#);
    assert_eq!(fallback.port, 4580);

    let hosts = LanHosts::with_primary_ip("192.168.1.10");
    let configured = vec![" pc.local:4580 ".to_owned()];
    assert!(hosts.allowed("PC.LOCAL", &configured));
    assert!(hosts.allowed("192.168.1.10:4580", &configured));
    assert!(hosts.allowed("[::1]:4580", &configured));
    assert!(!hosts.allowed("evil.example", &configured));
    assert!(!hosts.allowed("", &configured));
}

#[tokio::test]
async fn owner_router_stays_owner_only() {
    let h = harness();

    let (status, _, headers) = request(&h.owner, "GET", "/api/courses", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert!(headers.get("referrer-policy").is_none());

    let (status, body, _) = request(
        &h.owner,
        "GET",
        "/api/courses",
        &[("Host", "evil.example:4517")],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(&body[..], b"forbidden host");
}

#[tokio::test]
async fn guest_job_list_is_scoped_to_own_learner() {
    let h = harness();
    let alice = pair_guest(&h, "alice", "alice-job-code").await;
    let bob = pair_guest(&h, "bob", "bob-job-code").await;
    post_job_for(&h, "alice").await;
    post_job_for(&h, "bob").await;

    for (cookie, learner) in [(&alice, "alice"), (&bob, "bob")] {
        let extra = [("Cookie", cookie.as_str())];
        let (status, body, _) = request(&h.lan, "GET", "/api/jobs", &lan_headers(&extra), "").await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
        let jobs = value(&body);
        let listed = jobs.as_array().expect("job list is an array");
        assert_eq!(listed.len(), 1, "guest {learner} sees only their own job");
        assert_eq!(listed[0]["params"]["learner"], learner);
    }

    let (status, body, _) = request(&h.owner, "GET", "/api/jobs", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body).as_array().map(Vec::len), Some(2));
}

#[tokio::test]
async fn guest_job_detail_of_other_learner_is_404() {
    let h = harness();
    let alice = pair_guest(&h, "alice", "alice-detail-code").await;
    let _ = pair_guest(&h, "bob", "bob-detail-code").await;
    let alice_id = post_job_for(&h, "alice").await;
    let bob_id = post_job_for(&h, "bob").await;

    let alice_headers = [("Cookie", alice.as_str())];

    // Alice cannot read Bob's job: 404 with an error body.
    let (status, body, _) = request(
        &h.lan,
        "GET",
        &format!("/api/jobs/{bob_id}"),
        &lan_headers(&alice_headers),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(String::from_utf8_lossy(&body).contains("error"));

    // The owner and the job's own learner can still read it.
    let (status, _, _) = request(&h.owner, "GET", &format!("/api/jobs/{bob_id}"), &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let (status, body, _) = request(
        &h.lan,
        "GET",
        &format!("/api/jobs/{alice_id}"),
        &lan_headers(&alice_headers),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
}

#[tokio::test]
async fn lan_job_detail_and_cancel_use_real_paths_for_scope() {
    let h = harness();
    let study = pair(&h, "study", "lan-job-scope-code").await;
    let id = post_job_for(&h, "alice").await;

    let extra = [("Cookie", study.as_str())];
    let (status, body, _) = request(
        &h.lan,
        "GET",
        &format!("/api/jobs/{id}"),
        &lan_headers(&extra),
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert_eq!(value(&body)["id"], id);

    let extra = [("Cookie", study.as_str()), JSON, X_CARREL];
    let (status, body, _) = request(
        &h.lan,
        "POST",
        &format!("/api/jobs/{id}/cancel"),
        &lan_headers(&extra),
        "{}",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert_eq!(value(&body)["status"], "cancelled");
}

#[tokio::test]
async fn study_device_job_list_stays_unfiltered() {
    let h = harness();
    let _ = pair_guest(&h, "alice", "alice-study-code").await;
    let _ = pair_guest(&h, "bob", "bob-study-code").await;
    post_job_for(&h, "alice").await;
    post_job_for(&h, "bob").await;
    let study = pair(&h, "study", "study-job-code").await;

    let extra = [("Cookie", study.as_str())];
    let (status, body, _) = request(&h.lan, "GET", "/api/jobs", &lan_headers(&extra), "").await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let jobs = value(&body);
    let listed = jobs.as_array().expect("job list is an array");
    assert_eq!(listed.len(), 2, "study devices see every learner's job");
}

fn snapshot() -> OsSnapshot {
    OsSnapshot {
        interfaces: vec![
            InterfaceAddress {
                interface: "vEthernet (WSL)".to_owned(),
                ip: "10.10.0.2".to_owned(),
                physical_hint: false,
            },
            InterfaceAddress {
                interface: "Wi-Fi".to_owned(),
                ip: "192.168.1.10".to_owned(),
                physical_hint: true,
            },
            InterfaceAddress {
                interface: "Ethernet 2".to_owned(),
                ip: "10.0.0.5".to_owned(),
                physical_hint: true,
            },
            InterfaceAddress {
                interface: "Tailscale".to_owned(),
                ip: "100.101.102.103".to_owned(),
                physical_hint: false,
            },
        ],
        hostname: "pc-desk".to_owned(),
        tailscale_name: "PC.tail1234.ts.net.".to_owned(),
    }
}

#[test]
fn injected_snapshot_ranks_addresses_and_accepts_local_names() {
    let configured = vec!["pc.local".to_owned()];
    let addresses = rank_addresses(4580, &snapshot(), &configured);
    let observed: Vec<(&str, &str)> = addresses
        .iter()
        .map(|address| (address.ip.as_str(), address.kind.as_str()))
        .collect();
    assert_eq!(
        observed,
        vec![
            ("192.168.1.10", "lan"),
            ("10.0.0.5", "lan"),
            ("100.101.102.103", "tailscale"),
            ("10.10.0.2", "virtual"),
            ("", "name"),
        ]
    );
    assert_eq!(addresses[0].url, "http://192.168.1.10:4580/");
    assert_eq!(addresses[4].url, "http://pc.local:4580/");

    let hosts = LanHosts::with_snapshot(snapshot());
    for host in [
        "127.0.0.1:4580",
        "[::1]:4580",
        "PC-DESK:4580",
        "pc-desk.local:4580",
        "192.168.1.10:4580",
        "10.0.0.5:4580",
        "pc.tail1234.ts.net:4580",
        "pc.local:4580",
    ] {
        assert!(hosts.allowed(host, &configured), "{host}");
    }
    assert!(!hosts.allowed("evil.example:4580", &configured));
}

#[derive(Debug)]
struct JsonTailscaleProbe {
    status: &'static str,
    serve: &'static str,
    calls: Mutex<usize>,
}

impl TailscaleProbe for JsonTailscaleProbe {
    fn detect(&self, port: u16) -> remote::TailscaleStatus {
        *self.calls.lock().unwrap() += 1;
        parse_tailscale_status(self.status.as_bytes(), self.serve.as_bytes(), port)
    }
}

#[tokio::test]
async fn tailscale_fixture_feeds_status_addresses_and_host_gate() {
    let h = harness();
    let probe = Arc::new(JsonTailscaleProbe {
        status: r#"{
            "BackendState": "Running",
            "Self": {"HostName": "pc-desk", "DNSName": "PC.tail1234.ts.net.", "UserID": 1},
            "User": {"1": {"LoginName": "alice@example.com"}},
            "Peer": {
                "phone": {"HostName": "alice-phone", "OS": "android", "Online": true},
                "tablet": {"HostName": "bob-ipad", "OS": "ios", "Online": false},
                "laptop": {"HostName": "laptop", "OS": "linux", "Online": true}
            }
        }"#,
        serve: r#"{
            "TCP": {"443": {"HTTPS": true}},
            "Web": {
                "pc.tail1234.ts.net:443": {"Handlers": {"/": {"Proxy": "127.0.0.1:4580"}}},
                "pc.tail1234.ts.net:8443": {"Handlers": {"/": {"Proxy": "http://localhost:4580"}}}
            },
            "AllowFunnel": {"pc.tail1234.ts.net:8443": true}
        }"#,
        calls: Mutex::new(0),
    });
    h.remote.set_tailscale_probe(probe.clone());

    let (status, body, _) = request(&h.owner, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let body = value(&body);
    let ts = &body["tailscale"];
    assert_eq!(ts["installed"], true);
    assert_eq!(ts["running"], true);
    assert_eq!(ts["state"], "Running");
    assert_eq!(ts["account"], "alice@example.com");
    assert_eq!(ts["dns_name"], "pc.tail1234.ts.net");
    assert_eq!(ts["serving"], true);
    assert_eq!(ts["url"], "https://pc.tail1234.ts.net/");
    assert_eq!(ts["funnel"], true);
    assert_eq!(ts["funnel_url"], "https://pc.tail1234.ts.net:8443/");
    assert_eq!(ts["phones"][0]["name"], "alice-phone");
    assert_eq!(ts["phones"][1]["name"], "bob-ipad");
    assert_eq!(ts["phones"].as_array().unwrap().len(), 2);
    assert_eq!(body["addresses"][0]["kind"], "tailscale-https");
    assert_eq!(body["addresses"][0]["url"], "https://pc.tail1234.ts.net/");
    assert_eq!(*probe.calls.lock().unwrap(), 1);

    // The MagicDNS name is accepted by the LAN gate without a configured host.
    let headers = [
        ("Host", "pc.tail1234.ts.net:4580"),
        ("Origin", "https://pc.tail1234.ts.net:4580"),
    ];
    let (status, body, _) = request(&h.lan, "GET", "/", &headers, "").await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert_eq!(
        *probe.calls.lock().unwrap(),
        1,
        "host gate reused the cache"
    );
}

#[tokio::test]
async fn paired_guest_cannot_read_study_files_via_course_file_route() {
    let h = harness();
    let code = owner_code(
        &h,
        "/api/remote/invites",
        r#"{"scope":"guest","learner":"alice"}"#,
    )
    .await;
    let pair_headers = lan_headers(&[JSON, X_CARREL]);
    let (status, _, resp_headers) = request_from(
        peer(LAN_PEER_IP),
        &h.lan,
        "POST",
        "/api/remote/pair",
        &pair_headers,
        &format!(r#"{{"code":"{code}","name":"Phone"}}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let device_cookie = cookie(&resp_headers);
    let cookie_hdr = [("Cookie", device_cookie.as_str())];
    let auth_headers = lan_headers(&cookie_hdr);

    let (status, body, _) = request_from(
        peer(LAN_PEER_IP),
        &h.lan,
        "GET",
        "/api/courses/C/file?path=study/exam/bank.json",
        &auth_headers,
        "",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(!String::from_utf8_lossy(&body).contains("model_answer"));

    // Regular course files outside study/ still work for guests.
    let (status, body, _) = request_from(
        peer(LAN_PEER_IP),
        &h.lan,
        "GET",
        "/api/courses/C/file?path=notes.pdf",
        &auth_headers,
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"%PDF");
}

#[test]
fn tailscale_probe_does_not_block_remote_state_and_is_single_flight() {
    use std::sync::{
        Barrier,
        atomic::{AtomicUsize, Ordering},
    };

    #[derive(Debug)]
    struct BlockingProbe {
        entered: Arc<Barrier>,
        release: Arc<Barrier>,
        calls: Arc<AtomicUsize>,
    }

    impl TailscaleProbe for BlockingProbe {
        fn detect(&self, _port: u16) -> remote::TailscaleStatus {
            let n = self.calls.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                self.entered.wait();
                self.release.wait();
            }
            remote::TailscaleStatus {
                installed: true,
                running: true,
                dns_name: Some("pc.tail9999.ts.net".to_owned()),
                ..remote::TailscaleStatus::default()
            }
        }
    }

    let remote = Arc::new(RemoteState::default());
    remote
        .set_runtime(RuntimeUpdate {
            enabled: Some(true),
            ..Default::default()
        })
        .unwrap();
    remote.set_codes(["probe-test"]);
    remote.new_pairing("study", "").unwrap();
    let (device, raw_cookie) = remote
        .pair("probe-test", "Phone", "ua", "127.0.0.1", None)
        .unwrap();

    let entered = Arc::new(Barrier::new(2));
    let release = Arc::new(Barrier::new(2));
    let calls = Arc::new(AtomicUsize::new(0));
    remote.set_tailscale_probe(Arc::new(BlockingProbe {
        entered: Arc::clone(&entered),
        release: Arc::clone(&release),
        calls: Arc::clone(&calls),
    }));

    let r1 = Arc::clone(&remote);
    let h1 = std::thread::spawn(move || r1.tailscale_dns_name());

    // Wait until thread 1 is actively blocked inside `probe.detect()`.
    entered.wait();

    // Launch a second concurrent cache-miss caller; it must coalesce behind `ts_probe_lock`.
    let r2 = Arc::clone(&remote);
    let h2 = std::thread::spawn(move || r2.tailscale_dns_name());

    // While `probe.detect()` is blocked, RemoteState operations must NOT deadlock or block.
    assert!(remote.runtime().enabled);
    assert!(remote.authenticate(&raw_cookie, "127.0.0.1").is_some());
    assert!(remote.has_device(&device.id));

    release.wait();
    assert_eq!(h1.join().unwrap(), "pc.tail9999.ts.net");
    assert_eq!(h2.join().unwrap(), "pc.tail9999.ts.net");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "concurrent cache-miss callers must invoke probe.detect only once"
    );
}
