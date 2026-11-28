// Owner/device GET /api/app shape and course file response header contracts.

use carrel_rs::api;
mod support;

use axum::{Router, http::HeaderMap, http::header};
use std::sync::{Arc, OnceLock};
use support::*;

use carrel_rs::remote::{RemoteState, RuntimeUpdate};

type Shared = Arc<RemoteState>;

static CONFIG_DIR: OnceLock<tempfile::TempDir> = OnceLock::new();

fn value(body: &[u8]) -> serde_json::Value {
    serde_json::from_slice(body).unwrap()
}

fn text(body: &[u8]) -> String {
    String::from_utf8_lossy(body).into_owned()
}

/// Go `model.RoutingInfo`: tiers, job tiers, tier models, Codex effort and
/// the derived cross-provider fallback chains (`internal/model/routing.go`).
fn expected_routing() -> serde_json::Value {
    serde_json::json!({
        "tiers": ["fast", "balanced", "deep"],
        "job_tiers": {
            "course.plan": "deep",
            "lesson.create": "deep",
            "lesson.translate": "fast",
            "thread.answer": "fast",
            "bank.build": "balanced",
            "bank.extend": "balanced",
            "exam.grade": "fast",
            "reference.create": "balanced",
            "resources.find": "balanced",
            "materials.digest": "fast",
            "materials.classify": "fast",
            "diagram.redraw": "balanced"
        },
        "tier_models": {
            "claude": {"fast": "haiku", "balanced": "sonnet", "deep": "opus"},
            "codex": {"fast": "", "balanced": "", "deep": ""},
            "copilot": {"fast": "", "balanced": "", "deep": ""},
            "antigravity": {"fast": "", "balanced": "", "deep": ""},
            "opencode": {
                "fast": "opencode/deepseek-v4.1-flash-free",
                "balanced": "opencode/glm-5.3-flash-free",
                "deep": "opencode/minimax-m3.1-flash-free"
            },
            "kilo": {
                "fast": "kilo/kilo-auto/free",
                "balanced": "kilo/kilo-auto/free",
                "deep": "kilo/kilo-auto/free"
            },
            "cursor": {"fast": "", "balanced": "", "deep": ""},
            "cline": {"fast": "", "balanced": "", "deep": ""},
            "kiro": {"fast": "", "balanced": "", "deep": ""}
        },
        "codex_effort": {"fast": "low", "balanced": "medium", "deep": "high"},
        "default_fallbacks": {
            "fast": [
                {"provider": "claude", "model": "haiku"},
                {"provider": "codex", "model": ""},
                {"provider": "antigravity", "model": ""},
                {"provider": "cursor", "model": ""},
                {"provider": "copilot", "model": ""},
                {"provider": "kiro", "model": ""},
                {"provider": "cline", "model": ""},
                {"provider": "kilo", "model": "kilo/kilo-auto/free"},
                {"provider": "opencode", "model": "opencode/deepseek-v4.1-flash-free"}
            ],
            "balanced": [
                {"provider": "claude", "model": "sonnet"},
                {"provider": "codex", "model": ""},
                {"provider": "antigravity", "model": ""},
                {"provider": "cursor", "model": ""},
                {"provider": "copilot", "model": ""},
                {"provider": "kiro", "model": ""},
                {"provider": "cline", "model": ""},
                {"provider": "kilo", "model": "kilo/kilo-auto/free"},
                {"provider": "opencode", "model": "opencode/glm-5.3-flash-free"}
            ],
            "deep": [
                {"provider": "claude", "model": "opus"},
                {"provider": "codex", "model": ""},
                {"provider": "antigravity", "model": ""},
                {"provider": "cursor", "model": ""},
                {"provider": "copilot", "model": ""},
                {"provider": "kiro", "model": ""},
                {"provider": "cline", "model": ""},
                {"provider": "kilo", "model": "kilo/kilo-auto/free"},
                {"provider": "opencode", "model": "opencode/minimax-m3.1-flash-free"}
            ]
        }
    })
}

fn harness() -> (tempfile::TempDir, Router, Shared) {
    let config = CONFIG_DIR.get_or_init(|| tempfile::tempdir().unwrap());
    unsafe {
        std::env::set_var("CARREL_CONFIG_DIR", config.path());
    }
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let web_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel")
        .join("web")
        .join("dist");
    let events = Arc::new(api::event_hub::EventHub::default());
    let remote = Arc::new(RemoteState::default());
    remote
        .set_runtime(RuntimeUpdate {
            enabled: Some(true),
            ..Default::default()
        })
        .unwrap();
    let router = api::app_with_shared(state, web_dir, events, remote.clone());
    (dir, router, remote)
}

fn pair_study(remote: &RemoteState) -> (serde_json::Value, String) {
    remote.set_codes(["studycode"]);
    let pairing = remote.new_pairing("study", "").unwrap();
    assert_eq!(pairing.code, "studycode");
    let (device, cookie) = remote
        .pair("studycode", "Phone", "test-agent", "", None)
        .unwrap();
    (serde_json::to_value(device).unwrap(), cookie)
}

fn pair_guest(remote: &RemoteState, learner: &str) -> (serde_json::Value, String) {
    remote.set_codes(["guestcode"]);
    let invite = remote.new_invite("guest", learner).unwrap();
    assert_eq!(invite.code, "guestcode");
    let (device, cookie) = remote
        .pair("guestcode", "Phone", "test-agent", "", Some("guest"))
        .unwrap();
    (serde_json::to_value(device).unwrap(), cookie)
}

fn cookie_header(cookie: &str) -> String {
    format!("{}={}", api::remote_routes::DEVICE_COOKIE, cookie)
}

fn set_cookie(headers: &HeaderMap) -> String {
    headers
        .get(header::SET_COOKIE)
        .expect("device load must slide the cookie")
        .to_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn owner_app_shape_without_cookie() {
    let (_dir, router, _) = harness();
    let (status, body, headers) = request(&router, "GET", "/api/app", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let got = value(&body);
    assert!(got.get("version").is_some_and(serde_json::Value::is_string));
    assert!(
        got["library"]["path"]
            .as_str()
            .is_some_and(|p| !p.is_empty())
    );
    assert!(
        got["library"]["name"]
            .as_str()
            .is_some_and(|n| !n.is_empty())
    );
    assert_eq!(got["recent_libraries"], serde_json::json!([]));
    assert!(got.get("device").is_none());
    assert!(got.get("guest_ai_left").is_none());
    assert!(headers.get(header::SET_COOKIE).is_none());
}

#[tokio::test]
async fn owner_app_routing_defaults_match_go_tables() {
    let (_dir, router, _) = harness();
    let (status, body, _) = request(&router, "GET", "/api/app", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(value(&body)["routing"], expected_routing());
}

#[tokio::test]
async fn owner_app_accepts_refresh_query_without_device_shape() {
    let (_dir, router, _) = harness();
    let (status, body, headers) = request(&router, "GET", "/api/app?refresh=1", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let got = value(&body);
    // Offline re-detection is a no-op in this port; the query stays owner-only.
    assert_eq!(got["routing"], expected_routing());
    assert!(
        got["library"]["path"]
            .as_str()
            .is_some_and(|p| !p.is_empty())
    );
    assert!(got.get("device").is_none());
    assert!(got.get("guest_ai_left").is_none());
    assert!(headers.get(header::SET_COOKIE).is_none());
}

#[tokio::test]
async fn study_device_app_shape_and_refreshed_cookie() {
    let (_dir, router, remote) = harness();
    let (device, cookie) = pair_study(&remote);
    let header = cookie_header(&cookie);
    let hdrs = [("Cookie", header.as_str())];
    let (status, body, headers) = request(&router, "GET", "/api/app?refresh=1", &hdrs, "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let got = value(&body);

    assert_eq!(got["device"]["id"], device["id"]);
    assert_eq!(got["device"]["name"], device["name"]);
    assert_eq!(got["device"]["scope"], "study");
    assert!(got["device"].get("hash").is_none());
    assert_eq!(got["library"]["path"], "");
    assert!(!got["library"]["name"].as_str().unwrap().is_empty());
    assert_eq!(got["recent_libraries"], serde_json::json!([]));
    assert_eq!(got["routing"], expected_routing());
    assert!(got.get("guest_ai_left").is_none());
    assert!(
        got["providers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p.get("path").is_none())
    );
    assert!(!text(&body).contains(&cookie));
    assert!(!text(&body).contains("hash"));

    let refreshed = set_cookie(&headers);
    assert!(refreshed.starts_with("carrel_device="));
    assert!(refreshed.contains(&cookie));
    assert!(refreshed.contains("Path=/"));
    assert!(refreshed.contains("HttpOnly"));
    assert!(refreshed.contains("SameSite=Strict"));
    assert!(refreshed.contains("Max-Age=2592000"));
    assert!(!refreshed.contains("Secure"), "no trusted peer, no Secure");
}

#[tokio::test]
async fn guest_device_app_shape_and_ai_left() {
    let (_dir, router, remote) = harness();
    let (device, cookie) = pair_guest(&remote, "alice");
    let header = cookie_header(&cookie);
    let hdrs = [("Cookie", header.as_str())];
    let (status, body, headers) = request(&router, "GET", "/api/app", &hdrs, "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let got = value(&body);
    assert_eq!(got["device"]["id"], device["id"]);
    assert_eq!(got["device"]["scope"], "guest");
    assert_eq!(got["device"]["learner"], "alice");
    assert_eq!(got["guest_ai_left"], 20);
    assert_eq!(got["routing"], expected_routing());
    assert_eq!(got["library"]["path"], "");
    assert_eq!(got["recent_libraries"], serde_json::json!([]));
    assert!(set_cookie(&headers).contains(&cookie));
    assert!(!text(&body).contains(&cookie));
}

#[tokio::test]
async fn invalid_device_cookie_keeps_owner_shape() {
    let (_dir, router, _) = harness();
    let cookie = cookie_header("unknown.secret");
    let hdrs = [("Cookie", cookie.as_str())];
    let (status, body, headers) = request(&router, "GET", "/api/app", &hdrs, "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let got = value(&body);
    assert!(got.get("device").is_none());
    assert!(
        got["library"]["path"]
            .as_str()
            .is_some_and(|p| !p.is_empty())
    );
    assert!(headers.get(header::SET_COOKIE).is_none());
}

fn write_course_file(root: &std::path::Path, name: &str, bytes: &[u8]) {
    std::fs::write(root.join("C").join(name), bytes).unwrap();
}

async fn file_request(router: &Router, path: &str) -> (axum::http::StatusCode, Vec<u8>, HeaderMap) {
    let uri = format!("/api/courses/C/file?path={path}");
    request(router, "GET", &uri, &[], "").await
}

#[tokio::test]
async fn file_headers_svg() {
    let (dir, router, _) = harness();
    write_course_file(dir.path(), "my file.svg", b"<svg/>");
    let (status, body, headers) = file_request(&router, "my%20file.svg").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(body, b"<svg/>");
    assert_eq!(headers[header::CONTENT_TYPE], "image/svg+xml");
    assert_eq!(
        headers[header::CONTENT_SECURITY_POLICY],
        "default-src 'none'; style-src 'unsafe-inline'; img-src data:"
    );
    assert_eq!(
        headers[header::CONTENT_DISPOSITION],
        "inline; filename*=UTF-8''my%20file.svg"
    );
}

#[tokio::test]
async fn file_headers_html_is_text_plain() {
    let (dir, router, _) = harness();
    write_course_file(dir.path(), "page.html", b"<p>hi</p>");
    let (status, _, headers) = file_request(&router, "page.html").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "text/plain; charset=utf-8");
    assert_eq!(
        headers[header::CONTENT_DISPOSITION],
        "inline; filename*=UTF-8''page.html"
    );
}

#[tokio::test]
async fn file_headers_pdf() {
    let (_dir, router, _) = harness();
    let (status, body, headers) = file_request(&router, "notes.pdf").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(body, b"%PDF");
    assert_eq!(headers[header::CONTENT_TYPE], "application/pdf");
    assert_eq!(
        headers[header::CONTENT_DISPOSITION],
        "inline; filename*=UTF-8''notes.pdf"
    );
}

#[tokio::test]
async fn file_headers_json() {
    let (dir, router, _) = harness();
    write_course_file(dir.path(), "data.json", b"{}");
    let (status, _, headers) = file_request(&router, "data.json").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(
        headers[header::CONTENT_TYPE],
        "application/json; charset=utf-8"
    );
    assert_eq!(
        headers[header::CONTENT_DISPOSITION],
        "inline; filename*=UTF-8''data.json"
    );
}

#[tokio::test]
async fn file_headers_markdown() {
    let (dir, router, _) = harness();
    write_course_file(dir.path(), "readme.md", b"# A");
    let (status, _, headers) = file_request(&router, "readme.md").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "text/plain; charset=utf-8");
    assert_eq!(
        headers[header::CONTENT_DISPOSITION],
        "inline; filename*=UTF-8''readme.md"
    );
}

#[tokio::test]
async fn file_headers_xml_sets_restrictive_csp() {
    let (dir, router, _) = harness();
    write_course_file(dir.path(), "feed.xml", b"<root/>");
    let (status, body, headers) = file_request(&router, "feed.xml").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(body, b"<root/>");
    assert_eq!(headers[header::CONTENT_TYPE], "text/xml; charset=utf-8");
    let csp = headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
    assert!(csp.contains("default-src 'none'"), "got {csp}");
    assert!(csp.contains("sandbox"), "got {csp}");
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
}
