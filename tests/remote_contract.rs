// remote.rs is deliberately loaded twice: once through api/mod.rs for the
// router, once as the direct domain shim used by the last test.

use carrel_rs::{api, remote};
mod support;

use axum::{
    Router,
    extract::{Extension, Request},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::Response,
};
use carrel_rs::remote::{
    CliRunner, CliTailscaleProbe, ListenerController, LiveListenerController, TailscaleProbe,
};
use std::{
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use support::*;

type Shared = Arc<remote::RemoteState>;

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

fn pinned_state(now: u64) -> remote::RemoteState {
    let state = remote::RemoteState::default();
    state
        .set_runtime(remote::RuntimeUpdate {
            enabled: Some(true),
            ..Default::default()
        })
        .unwrap();
    state.set_clock_ms(Some(now));
    state
}

fn harness() -> (tempfile::TempDir, Router, Shared) {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let shared = Arc::new(remote::RemoteState::default());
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
async fn runtime_off_blocks_pairing_and_status_is_zero_valued() {
    let (_dir, router, shared) = harness();

    let (status, body, _) = post(&router, "/api/remote/pairing", r#"{"scope":"study"}"#, &[]).await;
    assert_eq!(status, StatusCode::CONFLICT, "{}", text(&body));
    let (status, _, _) = post(&router, "/api/remote/invites", r#"{"scope":"guest"}"#, &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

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
    assert!(status.get("invites").is_none());
    assert_eq!(status["tailscale"]["installed"], false);
    assert_eq!(status["tailscale"]["serving"], false);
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
async fn status_never_returns_a_created_code() {
    let (_dir, router, shared) = harness();
    enable(&router).await;
    shared.set_codes(["visibilitypair"]);

    let (status, body, _) = post(&router, "/api/remote/pairing", r#"{"scope":"study"}"#, &[]).await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(value(&body)["code"], "visibilitypair");

    let (status, body, _) = request(&router, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let snapshot = text(&body);
    assert!(!snapshot.contains("visibilitypair"));

    let (status, body, headers) = post(
        &router,
        "/api/remote/pair",
        r#"{"code":"visibilitypair"}"#,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let issued = cookie(&headers);
    let secret = issued.split_once('=').unwrap().1.split_once('.').unwrap().1;
    let (status, body, _) = request(&router, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let snapshot = text(&body);
    assert!(!snapshot.contains("visibilitypair"));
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
fn generated_codes_and_tokens_use_os_randomness() {
    let state = remote::RemoteState::default();
    state
        .set_runtime(remote::RuntimeUpdate {
            enabled: Some(true),
            ..Default::default()
        })
        .unwrap();
    // A pinned clock must not make generated codes repeat.
    state.set_clock_ms(Some(FIXED_NOW_MS));

    let mut codes = Vec::new();
    for _ in 0..24 {
        let pairing = state.new_pairing("study").unwrap();
        assert_eq!(pairing.code.len(), 26, "{}", pairing.code);
        assert!(
            pairing
                .code
                .bytes()
                .all(|byte| b"abcdefghijklmnopqrstuvwxyz234567".contains(&byte)),
            "non-base32 pairing code: {}",
            pairing.code
        );
        codes.push(pairing.code);
    }
    let unique: std::collections::BTreeSet<_> = codes.iter().collect();
    assert_eq!(unique.len(), codes.len(), "generated codes repeated");

    // set_codes() stays the test-only override, even with a pinned clock.
    state.set_codes(["pinnedcode"]);
    assert_eq!(state.new_pairing("study").unwrap().code, "pinnedcode");

    let (_, issued) = state.pair("pinnedcode", "Phone", "", "").unwrap();
    let (id, secret) = issued.split_once('.').unwrap();
    let url_safe = |value: &str| {
        !value.is_empty()
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    };
    assert_eq!(id.len(), 16, "{id}");
    assert_eq!(secret.len(), 86, "{secret}");
    assert!(url_safe(id), "{id}");
    assert!(url_safe(secret), "{secret}");
    assert!(!issued.contains('='));
}

// Offline listener: no socket is opened, only lifecycle calls are recorded.
#[derive(Clone, Debug, Default)]
struct FakeListenerState {
    running: bool,
    port: u16,
    bind: String,
    starts: usize,
    stops: usize,
    error: Option<String>,
    fail_bind: Option<String>,
}

#[derive(Debug, Default)]
struct FakeListener {
    state: Mutex<FakeListenerState>,
}

impl FakeListener {
    fn snapshot(&self) -> FakeListenerState {
        self.state.lock().unwrap().clone()
    }
}

impl ListenerController for FakeListener {
    fn start(&self, port: u16, bind: &str) {
        let mut state = self.state.lock().unwrap();
        if state.fail_bind.as_deref() == Some(bind) {
            state.running = false;
            state.error = Some(format!("cannot listen on {bind}:{port}"));
            return;
        }
        if !state.running || state.port != port || state.bind != bind {
            state.starts += 1;
        }
        state.running = true;
        state.port = port;
        state.bind = bind.to_owned();
        state.error = None;
    }

    fn stop(&self) {
        let mut state = self.state.lock().unwrap();
        if state.running {
            state.stops += 1;
        }
        state.running = false;
    }

    fn running(&self) -> bool {
        self.state.lock().unwrap().running
    }

    fn address(&self) -> Option<String> {
        let state = self.state.lock().unwrap();
        state
            .running
            .then(|| format!("{}:{}", state.bind, state.port))
    }

    fn error(&self) -> Option<String> {
        self.state.lock().unwrap().error.clone()
    }
}

async fn put_remote(router: &Router, body: &str) -> (StatusCode, Vec<u8>) {
    let (status, body, _) = request(
        router,
        "PUT",
        "/api/remote",
        &[("Content-Type", "application/json")],
        body,
    )
    .await;
    (status, body)
}

#[tokio::test]
async fn injected_controller_follows_enable_disable_and_restarts() {
    let (_dir, router, shared) = harness();
    let listener = Arc::new(FakeListener::default());
    shared.set_controller(listener.clone());

    let (status, body) = put_remote(&router, r#"{"enabled":true}"#).await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let state = listener.snapshot();
    assert!(state.running);
    assert_eq!(state.starts, 1);
    assert_eq!(state.port, 4580);
    assert_eq!(state.bind, "127.0.0.1");
    assert_eq!(value(&body)["running"], true, "{}", text(&body));

    // An unrelated update keeps the same port and bind: no restart.
    let (status, body) = put_remote(&router, r#"{"hosts":["pc.local"]}"#).await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    assert_eq!(listener.snapshot().starts, 1);

    // Port and bind changes restart the listener.
    let (status, body) = put_remote(&router, r#"{"port":5001}"#).await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let state = listener.snapshot();
    assert_eq!(state.starts, 2);
    assert_eq!(state.port, 5001);
    assert_eq!(state.bind, "127.0.0.1");

    let (status, body) = put_remote(&router, r#"{"local_only":false}"#).await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let state = listener.snapshot();
    assert_eq!(state.starts, 3);
    assert_eq!(state.bind, "");
    assert_eq!(value(&body)["running"], true);

    // Disabling stops the controller and status reports its state.
    let (status, body) = put_remote(&router, r#"{"enabled":false}"#).await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let state = listener.snapshot();
    assert!(!state.running);
    assert_eq!(state.stops, 1);
    let (status, body, _) = request(&router, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body)["enabled"], false);
    assert_eq!(value(&body)["running"], false);
}

#[tokio::test]
async fn injected_controller_bind_error_shows_in_status() {
    let (_dir, router, shared) = harness();
    let listener = Arc::new(FakeListener::default());
    listener.state.lock().unwrap().fail_bind = Some("127.0.0.1".to_owned());
    shared.set_controller(listener.clone());

    let (status, body) = put_remote(&router, r#"{"enabled":true}"#).await;
    assert_eq!(status, StatusCode::OK, "{}", text(&body));
    let body = value(&body);
    assert_eq!(body["enabled"], true);
    assert_eq!(body["running"], false);
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("cannot listen on 127.0.0.1"),
        "{}",
        body
    );
    assert_eq!(listener.snapshot().error.as_deref(), body["error"].as_str());
}

#[test]
fn future_timestamps_follow_go_positive_age_math() {
    const DAY_MS: u64 = 24 * 60 * 60 * 1000;
    let future = FIXED_NOW_MS + 31 * DAY_MS;

    let state = pinned_state(future);
    state.set_codes(["futuredecode"]);
    let pairing = state.new_pairing("study").unwrap();
    let (device, cookie) = state.pair(&pairing.code, "Phone", "", "").unwrap();

    // Go's now.Sub(last_seen) is negative here: a future device is not idle.
    state.set_clock_ms(Some(FIXED_NOW_MS));
    let authenticated = state
        .authenticate(&cookie, "127.0.0.1")
        .expect("future last_seen must not expire");
    assert_eq!(authenticated.id, device.id);

    // The same clock reversal must keep failure timestamps inside the window.
    let locked = pinned_state(future);
    for _ in 0..10 {
        assert!(matches!(
            locked.pair("wrongcode", "Phone", "", ""),
            Err(remote::RemoteError::BadCode)
        ));
    }
    locked.set_clock_ms(Some(FIXED_NOW_MS));
    locked.set_codes(["validfuture"]);
    let pairing = locked.new_pairing("study").unwrap();
    assert!(matches!(
        locked.pair(&pairing.code, "Phone", "", ""),
        Err(remote::RemoteError::Locked)
    ));
}

#[derive(Debug, Default)]
struct CountingProbe {
    calls: Mutex<usize>,
}

impl remote::TailscaleProbe for CountingProbe {
    fn detect(&self, _port: u16) -> remote::TailscaleStatus {
        *self.calls.lock().unwrap() += 1;
        remote::TailscaleStatus {
            installed: true,
            running: true,
            dns_name: Some("pc.tail1234.ts.net".to_owned()),
            ..Default::default()
        }
    }
}

#[tokio::test]
async fn tailscale_probe_is_cached_for_thirty_seconds() {
    let (_dir, router, shared) = harness();
    shared.set_clock_ms(Some(FIXED_NOW_MS));
    let probe = Arc::new(CountingProbe::default());
    shared.set_tailscale_probe(probe.clone());

    for _ in 0..2 {
        let (status, body, _) = request(&router, "GET", "/api/remote", &[], "").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value(&body)["tailscale"]["dns_name"], "pc.tail1234.ts.net");
    }
    assert_eq!(*probe.calls.lock().unwrap(), 1);

    shared.advance_clock_ms(31_000);
    let (status, _, _) = request(&router, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(*probe.calls.lock().unwrap(), 2);
}

#[tokio::test]
async fn refresh_query_forces_tailscale_redetection() {
    let (_dir, router, shared) = harness();
    shared.set_clock_ms(Some(FIXED_NOW_MS));
    let probe = Arc::new(CountingProbe::default());
    shared.set_tailscale_probe(probe.clone());

    let (status, body, _) = request(&router, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body)["tailscale"]["dns_name"], "pc.tail1234.ts.net");
    assert_eq!(*probe.calls.lock().unwrap(), 1);

    // Go's Query().Get("refresh") == "": an empty value stays cached, even
    // when a later duplicate is non-empty.
    let (status, _, _) = request(&router, "GET", "/api/remote?refresh=", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(*probe.calls.lock().unwrap(), 1);
    let (status, _, _) = request(&router, "GET", "/api/remote?refresh=&refresh=1", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(*probe.calls.lock().unwrap(), 1);

    let (status, body, _) = request(&router, "GET", "/api/remote?refresh=1", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body)["tailscale"]["dns_name"], "pc.tail1234.ts.net");
    assert_eq!(*probe.calls.lock().unwrap(), 2);

    // Any non-empty value refreshes, including "0".
    let (status, _, _) = request(&router, "GET", "/api/remote?refresh=0", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(*probe.calls.lock().unwrap(), 3);
}

fn ts_status_json(running: bool) -> String {
    let state = if running { "Running" } else { "NeedsLogin" };
    format!(
        r#"{{"BackendState":"{state}","Self":{{"HostName":"pc","DNSName":"pc.tail1234.ts.net.","OS":"linux","UserID":1}},"User":{{"1":{{"LoginName":"alice@example.com"}}}},"Peer":{{}}}}"#
    )
}

fn ts_serve_json(ready: bool) -> String {
    let handlers = if ready {
        r#"{"pc.tail1234.ts.net:443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:4580"}}},"pc.tail1234.ts.net:8443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:4580"}}}}"#
    } else {
        "{}"
    };
    let funnel = if ready {
        r#""pc.tail1234.ts.net:8443":true"#
    } else {
        ""
    };
    format!(r#"{{"Web":{handlers},"AllowFunnel":{{{funnel}}}}}"#)
}

#[test]
fn cli_probe_parses_injected_json_without_spawning() {
    let runner: CliRunner = Arc::new(|_binary, args| match args {
        ["status", "--json"] => Ok(ts_status_json(true).into_bytes()),
        ["serve", "status", "--json"] => Ok(ts_serve_json(true).into_bytes()),
        other => panic!("unexpected CLI args: {other:?}"),
    });
    let probe = CliTailscaleProbe::with_runner(Some(PathBuf::from("tailscale")), runner);
    let status = probe.detect(4580);
    assert!(status.installed && status.running && status.serving);
    assert_eq!(status.dns_name.as_deref(), Some("pc.tail1234.ts.net"));
    assert_eq!(status.account.as_deref(), Some("alice@example.com"));
}

#[tokio::test]
async fn live_listener_controller_binds_and_stops_locally() {
    let controller = LiveListenerController::with_factory(axum::Router::new);
    controller.start(0, "127.0.0.1");
    assert!(controller.running());
    assert!(controller.error().is_none());
    let address = controller.address().unwrap();
    let port: u16 = address.rsplit(':').next().unwrap().parse().unwrap();
    assert!(address.starts_with("127.0.0.1:") && port != 0);
    controller.stop();
    assert!(!controller.running());
    assert!(controller.address().is_none());
}

#[tokio::test]
async fn future_tailscale_cache_stays_fresh() {
    let (_dir, router, shared) = harness();
    shared.set_clock_ms(Some(FIXED_NOW_MS));
    let probe = Arc::new(CountingProbe::default());
    shared.set_tailscale_probe(probe.clone());

    let (status, _, _) = request(&router, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(*probe.calls.lock().unwrap(), 1);

    // now.Sub(cached_at) is negative: Go still treats the cache as fresh.
    shared.set_clock_ms(Some(FIXED_NOW_MS - 60_000));
    let (status, _, _) = request(&router, "GET", "/api/remote", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(*probe.calls.lock().unwrap(), 1);
}

#[test]
fn pair_rejects_when_disabled_and_clears_pairing_on_disable() {
    let state = pinned_state(FIXED_NOW_MS);
    state
        .set_runtime(remote::RuntimeUpdate {
            enabled: Some(true),
            ..Default::default()
        })
        .unwrap();
    state.set_codes(["disableme"]);
    let pairing = state.new_pairing("study").unwrap();
    assert_eq!(pairing.code, "disableme");

    state
        .set_runtime(remote::RuntimeUpdate {
            enabled: Some(false),
            ..Default::default()
        })
        .unwrap();
    assert!(matches!(
        state.pair("disableme", "Phone", "", ""),
        Err(remote::RemoteError::Off)
    ));

    // Re-enabling must not resurrect the old pairing code.
    state
        .set_runtime(remote::RuntimeUpdate {
            enabled: Some(true),
            ..Default::default()
        })
        .unwrap();
    assert!(matches!(
        state.pair("disableme", "Phone", "", ""),
        Err(remote::RemoteError::BadCode)
    ));
}
