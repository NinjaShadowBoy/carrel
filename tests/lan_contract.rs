// Offline contract tests for the second (phone/LAN) listener gate.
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

mod support;

use axum::{Router, http::StatusCode, middleware};
use std::sync::Arc;
use support::*;

use api::listener::{LanHosts, ListenerMode, listener_gate};
use api::remote_domain::{RemoteState, RuntimeUpdate};

type Shared = Arc<RemoteState>;

const LAN_HOST: &str = "192.168.1.10:4580";
const LAN_ORIGIN: &str = "http://192.168.1.10:4580";
const JSON: (&str, &str) = ("Content-Type", "application/json");
const X_CARREL: (&str, &str) = ("X-Carrel", "1");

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
            ..Default::default()
        })
        .unwrap();
    let base = api::app_with_shared(state, web.path().to_path_buf(), events, remote.clone());
    let hosts = LanHosts::with_primary_ip(vec!["pc.local".to_owned()], "192.168.1.10");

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
async fn host_origin_and_tailnet_name_are_checked() {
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

    // The stub tailnet name stands in for Tailscale detection.
    let stub_host = format!("{}:4580", api::listener::STUB_TAILNET_NAME);
    let headers = [
        ("Host", stub_host.as_str()),
        ("Origin", "http://pc.tail1234.ts.net:4580"),
    ];
    let (status, _, _) = request(&h.lan, "GET", "/", &headers, "").await;
    assert_eq!(status, StatusCode::OK);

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

#[tokio::test]
async fn forwarded_headers_are_not_trusted() {
    let h = harness();
    // A guest invite behind a claimed funnel must still redeem normally: only
    // the trusted listener gate decides where a request came from.
    h.remote.set_codes(["lan-guest-invite"]);
    let (status, body, _) = request(
        &h.owner,
        "POST",
        "/api/remote/invites",
        &[JSON],
        r#"{"scope":"guest"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));

    let extra = [
        JSON,
        X_CARREL,
        ("tailscale-funnel-request", "?1"),
        ("x-forwarded-proto", "https"),
        ("x-forwarded-for", "203.0.113.9"),
    ];
    let (status, body, headers) = request(
        &h.lan,
        "POST",
        "/api/remote/pair",
        &lan_headers(&extra),
        r#"{"code":"lan-guest-invite","name":"Guest"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let set_cookie = headers[axum::http::header::SET_COOKIE].to_str().unwrap();
    assert!(!set_cookie.contains("Secure"));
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
    use api::remote_domain::{effective_bind_for, listen_host, parse_saved_runtime};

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

    let hosts = LanHosts::with_primary_ip(vec![" pc.local:4580 ".to_owned()], "192.168.1.10");
    assert!(hosts.allowed("PC.LOCAL"));
    assert!(hosts.allowed("192.168.1.10:4580"));
    assert!(hosts.allowed("[::1]:4580"));
    assert!(hosts.allowed(&format!("{}:4580", api::listener::STUB_TAILNET_NAME)));
    assert!(!hosts.allowed("evil.example"));
    assert!(!hosts.allowed(""));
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
