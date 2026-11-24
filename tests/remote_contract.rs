// Source modules are included wholesale by #[path]; unused helpers are expected here.
// remote.rs is deliberately loaded twice: once through api/mod.rs for the
// router, once as the direct domain shim used by the last test.
#![allow(dead_code, clippy::duplicate_mod)]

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
#[path = "../src/remote.rs"]
mod remote;

mod support;

use axum::{
    Router,
    extract::{Extension, Request},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::Response,
};
use std::{net::SocketAddr, sync::Arc};
use support::*;

type Shared = Arc<api::remote_domain::RemoteState>;

const FIXED_NOW_MS: u64 = 1_769_400_000_000;

fn trusted_peer() -> SocketAddr {
    "127.0.0.1:51000".parse().unwrap()
}

/// The listener gate inserts this in production; the direct test router must
/// do the same so ConnectInfo and forwarded headers drive the trust decision.
async fn inject_trust(mut request: Request, next: Next) -> Response {
    let trust = api::listener::RequestTrust::from_request(&request);
    request.extensions_mut().insert(trust);
    next.run(request).await
}

fn value(body: &[u8]) -> serde_json::Value {
    serde_json::from_slice(body).unwrap()
}

fn text(body: &[u8]) -> String {
    String::from_utf8_lossy(body).into_owned()
}

fn harness() -> (tempfile::TempDir, Router, Shared) {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let shared = Arc::new(api::remote_domain::RemoteState::default());
    let router = Router::new()
        .nest("/api", api::remote_routes::router())
        .layer(Extension(shared.clone()))
        .layer(Extension(Arc::new(api::event_hub::EventHub::default())))
        .layer(middleware::from_fn(inject_trust))
        .with_state(state);
    (dir, router, shared)
}

async fn post(
    router: &Router,
    uri: &str,
    body: &str,
    extra: &[(&str, &str)],
) -> (StatusCode, Vec<u8>, HeaderMap) {
    let mut headers = vec![("Content-Type", "application/json")];
    headers.extend_from_slice(extra);
    request(router, "POST", uri, &headers, body).await
}

async fn post_from(
    router: &Router,
    peer: SocketAddr,
    uri: &str,
    body: &str,
    extra: &[(&str, &str)],
) -> (StatusCode, Vec<u8>, HeaderMap) {
    let mut headers = vec![("Content-Type", "application/json")];
    headers.extend_from_slice(extra);
    request_from(peer, router, "POST", uri, &headers, body).await
}

async fn enable(router: &Router) {
    let (status, body, _) = request(
        router,
        "PUT",
        "/api/remote",
        &[("Content-Type", "application/json")],
        r#"{"enabled":true}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
}

async fn new_pairing(
    router: &Router,
    shared: &Shared,
    code: &str,
    scope: &str,
) -> serde_json::Value {
    shared.set_codes([code]);
    let body = format!(r#"{{"scope":"{scope}"}}"#);
    let (status, body, _) = post(router, "/api/remote/pairing", &body, &[]).await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    value(&body)
}

fn cookie(headers: &HeaderMap) -> String {
    headers
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn wired_app_exposes_remote_status() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let (status, body, _) = request(&router, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let status = value(&body);
    assert_eq!(status["enabled"], false);
    assert_eq!(status["running"], false);
    assert_eq!(status["port"], 4580);
    assert_eq!(status["hosts"], serde_json::json!([]));
    assert_eq!(status["tailscale"]["funnel"], false);
}

#[tokio::test]
async fn pair_authenticate_and_revoke() {
    let (_dir, router, shared) = harness();
    enable(&router).await;
    let pairing = new_pairing(&router, &shared, "paircodeone", "study").await;
    assert_eq!(pairing["scope"], "study");
    assert_eq!(pairing["code"], "paircodeone");

    let (status, body, headers) = post(
        &router,
        "/api/remote/pair",
        r#"{"code":"PAIRCODEONE","name":"  Phone\u0000  "}"#,
        &[("user-agent", "Mozilla/5.0 (iPhone)")],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let device = value(&body);
    assert_eq!(device["scope"], "study");
    assert_eq!(device["name"], "Phone");
    assert!(device.get("learner").is_none());
    let set_cookie = headers.get(header::SET_COOKIE).unwrap().to_str().unwrap();
    assert!(set_cookie.starts_with("carrel_device="));
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("SameSite=Strict"));
    assert!(set_cookie.contains("Max-Age=2592000"));
    assert!(!set_cookie.contains("Secure"));
    let device_cookie = cookie(&headers);

    // Single use, including different casing.
    let (status, body, _) = post(
        &router,
        "/api/remote/pair",
        r#"{"code":"paircodeone"}"#,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{}", text(&body));

    // Only hashes are kept; the cookie secret never appears in a hash.
    let secret = device_cookie.split_once('.').unwrap().1;
    let hashes = shared.device_hashes();
    assert_eq!(hashes.len(), 1);
    assert!(hashes[0].len() == 64 && hashes[0].bytes().all(|b| b.is_ascii_hexdigit()));
    assert!(!hashes[0].contains(secret));

    let (status, body, _) = request(&router, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body)["devices"].as_array().unwrap().len(), 1);

    // Owner routes default-deny a paired device.
    let device_headers = [("Cookie", device_cookie.as_str())];
    let (status, body, _) = request(&router, "GET", "/api/remote", &device_headers, "").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{}", text(&body));

    let (status, _, headers) = request(
        &router,
        "DELETE",
        "/api/remote/session",
        &device_headers,
        "",
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let cleared = headers.get(header::SET_COOKIE).unwrap().to_str().unwrap();
    assert!(cleared.contains("Max-Age=0"));

    let (status, body, _) = request(&router, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body)["devices"].as_array().unwrap().len(), 0);

    // A stale or forged cookie cannot unpair again.
    let wrong = format!("{}.wrong", device["id"].as_str().unwrap());
    let (status, _, _) = request(
        &router,
        "DELETE",
        "/api/remote/session",
        &[("Cookie", wrong.as_str())],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _, _) = request(
        &router,
        "DELETE",
        "/api/remote/session",
        &device_headers,
        "",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn pairing_expiry_and_lockout() {
    let (_dir, router, shared) = harness();
    shared.set_clock_ms(Some(FIXED_NOW_MS));
    enable(&router).await;

    let pairing = new_pairing(&router, &shared, "expirecode", "study").await;
    assert!(pairing["expires"].as_str().unwrap().contains('T'));
    shared.advance_clock_ms(5 * 60 * 1000 + 1000);
    let (status, body, _) =
        post(&router, "/api/remote/pair", r#"{"code":"expirecode"}"#, &[]).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{}", text(&body));

    new_pairing(&router, &shared, "validcode", "read").await;
    // The expired attempt above already counted as one wrong code.
    for _ in 0..9 {
        let (status, _, _) = post(&router, "/api/remote/pair", r#"{"code":"nope"}"#, &[]).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    let (status, body, _) = post(&router, "/api/remote/pair", r#"{"code":"nope"}"#, &[]).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{}", text(&body));
    let (status, _, _) = post(&router, "/api/remote/pair", r#"{"code":"validcode"}"#, &[]).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);

    // The home lockout burned the code on screen.
    shared.advance_clock_ms(10 * 60 * 1000 + 1000);
    let (status, _, _) = post(&router, "/api/remote/pair", r#"{"code":"validcode"}"#, &[]).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    new_pairing(&router, &shared, "afterlock", "study").await;
    let (status, body, _) = post(&router, "/api/remote/pair", r#"{"code":"afterlock"}"#, &[]).await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(value(&body)["scope"], "study");
}

#[tokio::test]
async fn invite_single_use_expiry_and_cap() {
    let (_dir, router, shared) = harness();
    shared.set_clock_ms(Some(FIXED_NOW_MS));
    enable(&router).await;

    let codes: Vec<String> = (0..21).map(|i| format!("invitecode{i:02}")).collect();
    shared.set_codes(codes.iter().cloned());
    let mut invites = Vec::new();
    for _ in 0..20 {
        let (status, body, _) =
            post(&router, "/api/remote/invites", r#"{"scope":"study"}"#, &[]).await;
        assert_eq!(status, StatusCode::OK, "{}", text(&body));
        invites.push(value(&body));
    }
    let (status, body, _) = post(&router, "/api/remote/invites", r#"{"scope":"study"}"#, &[]).await;
    assert_eq!(status, StatusCode::CONFLICT, "{}", text(&body));

    let (status, body, _) = request(&router, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let snapshot = text(&body);
    let listed = value(&body);
    assert_eq!(listed["invites"].as_array().unwrap().len(), 20);
    for code in &codes {
        assert!(!snapshot.contains(code), "cleartext invite code in status");
    }
    for hash in shared.invite_hashes() {
        assert_eq!(hash.len(), 64);
        for code in &codes {
            assert!(!hash.contains(code));
        }
    }

    let first = invites[0]["code"].as_str().unwrap();
    let (status, body, _) = post(
        &router,
        "/api/remote/pair",
        &format!(r#"{{"code":"{first}","name":"Laptop"}}"#),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let (status, _, _) = post(
        &router,
        "/api/remote/pair",
        &format!(r#"{{"code":"{first}"}}"#),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, body, _) = request(&router, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body)["invites"].as_array().unwrap().len(), 19);

    let second_id = invites[1]["id"].as_str().unwrap();
    let (status, _, _) = request(
        &router,
        "DELETE",
        &format!("/api/remote/invites/{second_id}"),
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = request(
        &router,
        "DELETE",
        &format!("/api/remote/invites/{second_id}"),
        &[],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let survivor = invites[2]["code"].as_str().unwrap();
    shared.advance_clock_ms(7 * 24 * 60 * 60 * 1000 + 60 * 1000);
    let (status, _, _) = post(
        &router,
        "/api/remote/pair",
        &format!(r#"{{"code":"{survivor}"}}"#),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, body, _) = request(&router, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body)["invites"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn internet_lockout_is_separate_and_guest_only() {
    let (_dir, router, shared) = harness();
    enable(&router).await;
    new_pairing(&router, &shared, "homecode", "study").await;
    // An invite coexists with the active QR code; a second QR would replace it.
    shared.set_codes(["guestinvite"]);
    let (status, body, _) = post(&router, "/api/remote/invites", r#"{"scope":"guest"}"#, &[]).await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));

    // tailscaled supplies X-Forwarded-For on funnel traffic; only a loopback
    // TCP peer makes that header (and the funnel marker) trustworthy.
    let funnel = [
        ("x-forwarded-for", "100.64.0.7"),
        ("tailscale-funnel-request", "?1"),
    ];
    let (status, body, _) = post_from(
        &router,
        trusted_peer(),
        "/api/remote/pair",
        r#"{"code":"homecode"}"#,
        &funnel,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{}", text(&body));

    // The wrong-scope attempt above already counted in the guest bucket.
    for _ in 0..9 {
        let (status, _, _) = post_from(
            &router,
            trusted_peer(),
            "/api/remote/pair",
            r#"{"code":"nope"}"#,
            &funnel,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    let (status, _, _) = post_from(
        &router,
        trusted_peer(),
        "/api/remote/pair",
        r#"{"code":"nope"}"#,
        &funnel,
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let (status, _, _) = post_from(
        &router,
        trusted_peer(),
        "/api/remote/pair",
        r#"{"code":"guestinvite"}"#,
        &funnel,
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);

    // Strangers on the public address cannot lock the owner's home pairing.
    let (status, body, _) = post(&router, "/api/remote/pair", r#"{"code":"homecode"}"#, &[]).await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
}

#[tokio::test]
async fn owner_ignores_spoofed_funnel_headers() {
    let (_dir, router, shared) = harness();
    enable(&router).await;
    new_pairing(&router, &shared, "ownercode", "study").await;

    // Without a local proxy header the funnel marker is just a spoofed header,
    // even when the TCP peer itself is loopback.
    let (status, body, headers) = post_from(
        &router,
        trusted_peer(),
        "/api/remote/pair",
        r#"{"code":"ownercode","name":"PC"}"#,
        &[("tailscale-funnel-request", "?1")],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(value(&body)["scope"], "study");
    assert!(
        !headers
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .contains("Secure")
    );
}

#[tokio::test]
async fn runtime_off_blocks_pairing_and_status_is_zero_valued() {
    let (_dir, router, shared) = harness();

    let (status, body, _) = post(&router, "/api/remote/pairing", r#"{"scope":"study"}"#, &[]).await;
    assert_eq!(status, StatusCode::CONFLICT, "{}", text(&body));
    let (status, body, _) = post(&router, "/api/remote/invites", r#"{"scope":"guest"}"#, &[]).await;
    assert_eq!(status, StatusCode::CONFLICT, "{}", text(&body));

    let (status, body, _) = request(&router, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let status = value(&body);
    assert_eq!(status["enabled"], false);
    assert_eq!(status["running"], false);
    assert_eq!(status["port"], 4580);
    assert!(status["local_only"].as_bool().unwrap());
    assert!(!status["lan"].as_bool().unwrap());
    assert_eq!(status["addresses"], serde_json::json!([]));
    assert_eq!(status["devices"], serde_json::json!([]));
    assert_eq!(status["invites"], serde_json::json!([]));
    assert_eq!(status["tailscale"]["installed"], false);
    assert_eq!(status["tailscale"]["serving"], false);
    assert_eq!(status["tailscale"]["funnel"], false);
    assert_eq!(status["tailscale"]["phones"], serde_json::json!([]));

    let (status, _, _) = request(
        &router,
        "PUT",
        "/api/remote",
        &[("Content-Type", "application/json")],
        r#"{"port":80}"#,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, body, _) = request(
        &router,
        "PUT",
        "/api/remote",
        &[("Content-Type", "application/json")],
        r#"{"enabled":true,"port":5000,"hosts":[" pc.local ",""],"local_only":false}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let status = value(&body);
    assert_eq!(status["enabled"], true);
    assert_eq!(status["running"], true);
    assert_eq!(status["port"], 5000);
    assert_eq!(status["hosts"], serde_json::json!(["pc.local"]));
    assert!(status["lan"].as_bool().unwrap());
    assert!(shared.runtime().enabled);

    let (status, _, _) = request(&router, "DELETE", "/api/remote/pairing", &[], "").await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn tailscale_routes_are_stubbed() {
    let (_dir, router, _) = harness();
    let (status, body, _) = post(&router, "/api/remote/tailscale/setup", "", &[]).await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let job = value(&body);
    assert_eq!(job["type"], "tools.tailscale");
    assert_eq!(job["status"], "done");
    assert!(job["title"].as_str().unwrap().contains("stub"));

    let (status, body, _) = post(
        &router,
        "/api/remote/tailscale/funnel",
        r#"{"on":true}"#,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(value(&body)["type"], "tools.funnel");

    let (status, body, _) = post(
        &router,
        "/api/remote/tailscale/funnel",
        r#"{"on":false}"#,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(value(&body)["enabled"], false);

    // A second call is stable: no CLI, no job queue, no changing id.
    let (_, again, _) = post(&router, "/api/remote/tailscale/setup", "", &[]).await;
    assert_eq!(value(&again)["id"], job["id"]);
}

#[tokio::test]
async fn guest_profiles_list_and_delete() {
    let (_dir, router, shared) = harness();
    enable(&router).await;

    shared.set_codes(["guestreuse"]);
    let (status, body, _) = post(
        &router,
        "/api/remote/pairing",
        r#"{"scope":"guest","learner":"alice"}"#,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(value(&body)["learner"], "alice");

    let (status, body, _) = post(
        &router,
        "/api/remote/pair",
        r#"{"code":"guestreuse","name":"Alice"}"#,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(value(&body)["learner"], "alice");
    assert_eq!(value(&body)["scope"], "guest");

    // A new QR code replaces the previous one; pair Bob with the new code.
    new_pairing(&router, &shared, "guestcode", "guest").await;
    let (status, body, _) = post(
        &router,
        "/api/remote/pair",
        r#"{"code":"guestcode","name":"Bob"}"#,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let generated = value(&body)["learner"].as_str().unwrap().to_owned();
    assert!(generated.starts_with("g-"));

    let (status, body, _) = request(&router, "GET", "/api/remote/guests", &[], "").await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let guests = value(&body);
    assert_eq!(guests["daily_ai"], 20);
    let list = guests["guests"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["learner"], "alice");
    assert_eq!(list[0]["devices"].as_array().unwrap().len(), 1);
    assert_eq!(list[0]["ai_used_today"], 0);
    assert_eq!(list[0]["has_data"], false);
    assert_eq!(list[1]["learner"], generated);

    let (status, _, _) = post(
        &router,
        "/api/remote/pairing",
        r#"{"scope":"guest","learner":"Bad_Name"}"#,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _, _) = request(&router, "DELETE", "/api/remote/guests/Bad_Name", &[], "").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _, _) = request(&router, "DELETE", "/api/remote/guests/unknown", &[], "").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, body, _) = request(&router, "DELETE", "/api/remote/guests/alice", &[], "").await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(value(&body)["ok"], true);

    let (status, body, _) = request(&router, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body)["devices"].as_array().unwrap().len(), 1);
    let (status, body, _) = request(&router, "GET", "/api/remote/guests", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body)["guests"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn status_never_returns_a_created_code() {
    let (_dir, router, shared) = harness();
    enable(&router).await;
    shared.set_codes(["visibilitypair", "visibilityinvite"]);

    let (status, body, _) = post(&router, "/api/remote/pairing", r#"{"scope":"study"}"#, &[]).await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(value(&body)["code"], "visibilitypair");
    let (status, body, _) = post(&router, "/api/remote/invites", r#"{"scope":"guest"}"#, &[]).await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(value(&body)["code"], "visibilityinvite");

    let (status, body, _) = request(&router, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let snapshot = text(&body);
    assert!(!snapshot.contains("visibilitypair"));
    assert!(!snapshot.contains("visibilityinvite"));

    // Cancelling the QR code keeps the invite; both stay out of status.
    let (status, _, _) = request(&router, "DELETE", "/api/remote/pairing", &[], "").await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body, headers) = post(
        &router,
        "/api/remote/pair",
        r#"{"code":"visibilityinvite"}"#,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let issued = cookie(&headers);
    let secret = issued.split_once('=').unwrap().1.split_once('.').unwrap().1;
    let (status, body, _) = request(&router, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let snapshot = text(&body);
    assert!(!snapshot.contains("visibilityinvite"));
    assert!(!snapshot.contains(secret));
}

#[tokio::test]
async fn session_clear_cookie_uses_trusted_forwarded_secure() {
    let (_dir, router, shared) = harness();
    enable(&router).await;

    new_pairing(&router, &shared, "clearcodesecure", "study").await;
    let forward = [
        ("x-forwarded-for", "100.64.0.9"),
        ("x-forwarded-proto", "https"),
    ];
    let (status, body, headers) = post_from(
        &router,
        trusted_peer(),
        "/api/remote/pair",
        r#"{"code":"clearcodesecure","name":"Phone"}"#,
        &forward,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let paired = cookie(&headers);
    let extra = [
        ("Cookie", paired.as_str()),
        ("x-forwarded-for", "100.64.0.9"),
        ("x-forwarded-proto", "https"),
    ];
    let (status, _, headers) = request_from(
        trusted_peer(),
        &router,
        "DELETE",
        "/api/remote/session",
        &extra,
        "",
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let cleared = headers.get(header::SET_COOKIE).unwrap().to_str().unwrap();
    assert!(cleared.contains("Max-Age=0"));
    assert!(cleared.contains("; Secure"));

    new_pairing(&router, &shared, "clearcodeplain", "study").await;
    let (status, body, headers) = post(
        &router,
        "/api/remote/pair",
        r#"{"code":"clearcodeplain","name":"Laptop"}"#,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let paired = cookie(&headers);
    let extra = [
        ("Cookie", paired.as_str()),
        ("x-forwarded-for", "100.64.0.9"),
        ("x-forwarded-proto", "https"),
    ];
    let (status, _, headers) = request_from(
        "192.168.1.20:51001".parse().unwrap(),
        &router,
        "DELETE",
        "/api/remote/session",
        &extra,
        "",
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let cleared = headers.get(header::SET_COOKIE).unwrap().to_str().unwrap();
    assert!(!cleared.contains("Secure"));
}

#[test]
fn domain_hashes_secrets_and_validates_learners() {
    let state = remote::RemoteState::default();
    state
        .set_runtime(remote::RuntimeUpdate {
            enabled: Some(true),
            ..Default::default()
        })
        .unwrap();
    state.set_codes(["domaincode"]);
    let pairing = state.new_pairing("study", "").unwrap();
    let (device, issued) = state.pair(&pairing.code, "P", "", "", None).unwrap();
    let secret = issued.split_once('.').unwrap().1;
    let hashes = state.device_hashes();
    assert_eq!(hashes.len(), 1);
    assert_eq!(hashes[0].len(), 64);
    assert!(!hashes[0].contains(secret));
    assert_eq!(device.scope, "study");
    assert!(state.authenticate(&issued, "192.168.1.20").is_some());
    assert!(remote::valid_learner("alice"));
    assert!(remote::valid_learner("a"));
    assert!(remote::valid_learner("g-abc123"));
    assert!(!remote::valid_learner("Bad"));
    assert!(!remote::valid_learner("-alice"));
    assert!(!remote::valid_learner(&"a".repeat(65)));
}
