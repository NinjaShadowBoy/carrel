//! Offline `tower::ServiceExt::oneshot` contract tests for owner-only scenario
//! and interactive workspace HTTP routes plus exam secret stripping.

mod support;

use axum::{Router, http::StatusCode, middleware};
use carrel_rs::api::{
    self,
    listener::{LanHosts, ListenerMode, listener_gate},
};
use carrel_rs::exam::types::{Attempt, AttemptStatus, Item, SECRET_FIELDS, public_attempt};
use carrel_rs::remote::{RemoteState, RuntimeUpdate};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use support::*;

const JSON_HDR: (&str, &str) = ("Content-Type", "application/json");
const LAN_HOST: &str = "192.168.1.10:4580";
const LAN_ORIGIN: &str = "http://192.168.1.10:4580";
const X_CARREL: (&str, &str) = ("X-Carrel", "1");

const SENTINEL_HIDDEN: &str = "SENTINEL_HIDDEN_TEST_LEAK_9f1a";
const SENTINEL_ORACLE: &str = "SENTINEL_ORACLE_PATCH_LEAK_8b2c";
const SENTINEL_GRADING: &str = "SENTINEL_GRADING_JSON_LEAK_7d3e";
const SENTINEL_NOTES: &str = "SENTINEL_SOLUTION_NOTES_LEAK_6e4f";

fn value(body: &[u8]) -> serde_json::Value {
    serde_json::from_slice(body).unwrap()
}

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

fn create_sample_scenario(lib_root: &Path, course_id: &str, sid: &str) -> PathBuf {
    let dir = lib_root
        .join(course_id)
        .join("study")
        .join("scenarios")
        .join(sid);
    write_file(
        &dir.join("scenario.json"),
        &format!(
            r#"{{
  "id": "{sid}",
  "title": {{"en": "Fix Sum", "fr": "Corriger somme"}},
  "preset": "python",
  "mode": "debug",
  "time_limit_min": 30,
  "preview": {{"command": ["python3", "app.py"], "port": 8080, "health_path": "/health"}},
  "stages": [{{"id": "s1", "title": "Fix bug", "required_tests": ["test_sum"]}}],
  "difficulty": "easy",
  "tags": ["python"]
}}"#
        ),
    );
    write_file(&dir.join("ticket.en.md"), "# Public Ticket\nFix sum().\n");
    write_file(
        &dir.join("repo/app.py"),
        "def add(a, b):\n    return a - b\n",
    );
    write_file(
        &dir.join("public_tests/test_pub.py"),
        "def test_pub():\n    assert True\n",
    );
    write_file(&dir.join("attachments/note.txt"), "public note\n");
    write_file(
        &dir.join("private/hidden_tests/test_hidden.py"),
        &format!("# {SENTINEL_HIDDEN}\ndef test_hidden(): assert add(1, 2) == 3\n"),
    );
    write_file(
        &dir.join("private/oracle.patch"),
        &format!(
            "--- a/app.py\n+++ b/app.py\n@@ -1,2 +1,2 @@\n def add(a, b):\n-    return a - b\n+    return a + b # {SENTINEL_ORACLE}\n"
        ),
    );
    write_file(
        &dir.join("private/grading.json"),
        &format!(r#"{{"fail_to_pass":["{SENTINEL_GRADING}"],"pass_to_pass":["test_pub"]}}"#),
    );
    write_file(
        &dir.join("private/solution_notes.md"),
        &format!("# Solution\n{SENTINEL_NOTES}\n"),
    );
    dir
}

struct Harness {
    lib: tempfile::TempDir,
    _web: tempfile::TempDir,
    owner: Router,
    lan: Router,
    _remote: Arc<RemoteState>,
}

fn gated(router: Router, mode: ListenerMode, hosts: LanHosts, remote: Arc<RemoteState>) -> Router {
    router.layer(middleware::from_fn(move |request, next| {
        listener_gate(mode, hosts.clone(), remote.clone(), request, next)
    }))
}

fn harness() -> Harness {
    let (lib, _) = build_library();
    let web = tempfile::tempdir().unwrap();
    fs::write(web.path().join("index.html"), "<html></html>").unwrap();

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
        lib,
        _web: web,
        owner: gated(
            base.clone(),
            ListenerMode::Owner,
            hosts.clone(),
            remote.clone(),
        ),
        lan: gated(base, ListenerMode::Lan, hosts, remote.clone()),
        _remote: remote,
    }
}

async fn pair_lan_cookie(h: &Harness) -> String {
    let (status, body, _) = request(
        &h.owner,
        "POST",
        "/api/remote/pairing",
        &[JSON_HDR],
        r#"{"scope":"study"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let code = value(&body)["code"].as_str().unwrap().to_owned();

    let (status, body, headers) = request_from(
        "192.168.1.20:51000".parse().unwrap(),
        &h.lan,
        "POST",
        "/api/remote/pair",
        &[
            ("Host", LAN_HOST),
            ("Origin", LAN_ORIGIN),
            JSON_HDR,
            X_CARREL,
        ],
        &format!(r#"{{"code":"{code}","name":"Phone"}}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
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

#[tokio::test]
async fn scenario_public_endpoint_lists_and_never_leaks_private_sentinels() {
    let h = harness();

    // Missing scenarios/ directory yields empty array [].
    let (status, body, _) = request(&h.owner, "GET", "/api/courses/C/scenarios", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body), json!([]));

    create_sample_scenario(h.lib.path(), "C", "fix-sum");

    let (status, body, _) = request(&h.owner, "GET", "/api/courses/C/scenarios", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let list = value(&body);
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["id"], "fix-sum");
    assert_eq!(list[0]["has_preview"], true);

    let (status, body, _) =
        request(&h.owner, "GET", "/api/courses/C/scenarios/fix-sum", &[], "").await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let raw = String::from_utf8(body.to_vec()).unwrap();
    let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(v["meta"]["id"], "fix-sum");
    assert!(
        v["tickets"]["en"]
            .as_str()
            .unwrap()
            .contains("Public Ticket")
    );
    for sentinel in [
        SENTINEL_HIDDEN,
        SENTINEL_ORACLE,
        SENTINEL_GRADING,
        SENTINEL_NOTES,
    ] {
        assert!(
            !raw.contains(sentinel),
            "private sentinel leaked in public response: {sentinel}"
        );
    }
}

#[tokio::test]
async fn scenario_and_workspace_endpoints_forbid_paired_lan_devices() {
    let h = harness();
    create_sample_scenario(h.lib.path(), "C", "fix-sum");
    let cookie = pair_lan_cookie(&h).await;
    let peer: std::net::SocketAddr = "192.168.1.20:51000".parse().unwrap();
    let get_hdrs = [
        ("Host", LAN_HOST),
        ("Origin", LAN_ORIGIN),
        ("Cookie", cookie.as_str()),
    ];
    let post_hdrs = [
        ("Host", LAN_HOST),
        ("Origin", LAN_ORIGIN),
        ("Cookie", cookie.as_str()),
        JSON_HDR,
        X_CARREL,
    ];

    for path in [
        "/api/workspace/editors",
        "/api/courses/C/scenarios",
        "/api/courses/C/scenarios/fix-sum",
    ] {
        let (status, _, _) = request_from(peer, &h.lan, "GET", path, &get_hdrs, "").await;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "GET {path} must be Owner-only"
        );
    }

    for (path, payload) in [
        ("/api/courses/C/scenarios/fix-sum/workspace", "{}"),
        (
            "/api/courses/C/scenarios/fix-sum/workspace/open",
            r#"{"session_id":"s1","editor":"vscode"}"#,
        ),
        (
            "/api/courses/C/scenarios/fix-sum/workspace/diff",
            r#"{"session_id":"s1"}"#,
        ),
    ] {
        let (status, _, _) = request_from(peer, &h.lan, "POST", path, &post_hdrs, payload).await;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "POST {path} must be Owner-only"
        );
    }
}

#[tokio::test]
async fn scenario_and_workspace_reject_traversal_ids() {
    let h = harness();
    create_sample_scenario(h.lib.path(), "C", "fix-sum");

    for path in [
        "/api/courses/..%2Fescape/scenarios",
        "/api/courses/C/scenarios/..%2Fescape",
        "/api/courses/C/scenarios/CON",
    ] {
        let (status, _, _) = request(&h.owner, "GET", path, &[], "").await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "GET {path}");
    }

    let (status, _, _) = request(
        &h.owner,
        "POST",
        "/api/courses/C/scenarios/fix-sum/workspace",
        &[JSON_HDR],
        r#"{"session_id":"../escape"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _, _) = request(
        &h.owner,
        "POST",
        "/api/courses/C/scenarios/fix-sum/workspace/diff",
        &[JSON_HDR],
        r#"{"session_id":"../escape"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn workspace_materialize_excludes_private_and_diff_detects_edits() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;

    let h = harness();
    create_sample_scenario(h.lib.path(), "C", "fix-sum");

    let (status, body, _) = request(&h.owner, "GET", "/api/workspace/editors", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert!(value(&body)["editors"].is_array());

    let (status, body, _) = request(
        &h.owner,
        "POST",
        "/api/courses/C/scenarios/fix-sum/workspace",
        &[JSON_HDR],
        r#"{"session_id":"ws-test-1","write_devcontainer":true,"host_port":18080}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let created = value(&body);
    assert_eq!(created["session_id"], "ws-test-1");
    assert_eq!(created["preview_url"], "http://127.0.0.1:18080");
    assert_eq!(created["devcontainer_written"], true);
    assert!(created["dev_args"].as_array().unwrap().len() > 2);
    assert!(created["attach_command"].as_array().unwrap().len() >= 3);
    assert!(created["editors"].is_array());

    let ws_path = PathBuf::from(created["path"].as_str().unwrap());
    let study_dir = h.lib.path().canonicalize().unwrap().join("C/study");
    let config_root = cfg.path().canonicalize().unwrap();
    assert!(
        !ws_path.starts_with(&study_dir),
        "workspace must live outside study/: {}",
        ws_path.display()
    );
    assert!(ws_path.starts_with(config_root.join("carrel-workspaces")));
    assert!(ws_path.join("repo/app.py").is_file());
    assert!(ws_path.join("public_tests/test_pub.py").is_file());
    assert!(ws_path.join(".devcontainer/devcontainer.json").is_file());
    assert!(!ws_path.join("private").exists());
    assert!(!ws_path.join("scenario.json").exists());

    // Edit repo file inside materialized workspace and verify diff endpoint.
    fs::write(
        ws_path.join("repo/app.py"),
        "def add(a, b):\n    return a + b\n",
    )
    .unwrap();

    let (status, body, _) = request(
        &h.owner,
        "POST",
        "/api/courses/C/scenarios/fix-sum/workspace/diff",
        &[JSON_HDR],
        r#"{"session_id":"ws-test-1"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let diff = value(&body);
    assert_eq!(diff["modified"], json!(["app.py"]));
    let summary = diff["summary"].as_str().unwrap();
    assert!(summary.contains("-    return a - b"));
    assert!(summary.contains("+    return a + b"));

    // Reject unknown/arbitrary editor command strings.
    let (status, _, _) = request(
        &h.owner,
        "POST",
        "/api/courses/C/scenarios/fix-sum/workspace/open",
        &[JSON_HDR],
        r#"{"session_id":"ws-test-1","editor":"/bin/sh -c id"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[test]
fn secret_fields_strip_scenario_secrets_while_in_progress() {
    for field in ["oracle_patch", "hidden_tests", "solution_notes", "grading"] {
        assert!(
            SECRET_FIELDS.contains(&field),
            "SECRET_FIELDS missing {field}"
        );
    }

    let attempt = Attempt {
        id: "att-1".to_owned(),
        course: "C".to_owned(),
        mode: "exam".to_owned(),
        kind: "practice".to_owned(),
        status: AttemptStatus::InProgress,
        items: vec![Item {
            n: 1,
            q: json!({
                "format": "code_write",
                "prompt": "Fix add",
                "oracle_patch": SENTINEL_ORACLE,
                "hidden_tests": [SENTINEL_HIDDEN],
                "solution_notes": SENTINEL_NOTES,
                "grading": {"fail_to_pass": [SENTINEL_GRADING]},
                "sample_tests": ["assert add(0, 0) == 0"]
            }),
            ..Default::default()
        }],
        ..Default::default()
    };

    let redacted = public_attempt(&attempt);
    let q = redacted["items"][0]["q"].as_object().unwrap();
    for field in ["oracle_patch", "hidden_tests", "solution_notes", "grading"] {
        assert!(
            !q.contains_key(field),
            "public_attempt leaked {field} while in progress"
        );
    }
    assert!(q.contains_key("sample_tests"));
    assert_eq!(q.get("has_text"), Some(&json!(true)));
}

#[tokio::test]
async fn scenario_happy_path_reports_runtime_availability_and_rejects_reserved_session_ids() {
    let h = harness();
    create_sample_scenario(h.lib.path(), "C", "fix-sum");

    // Reserved Windows session ID must be rejected cleanly on all platforms.
    let (bad_status, _, _) = request(
        &h.owner,
        "POST",
        "/api/courses/C/scenarios/fix-sum/workspace",
        &[JSON_HDR, X_CARREL],
        r#"{"session_id":"CON"}"#,
    )
    .await;
    assert_eq!(bad_status, StatusCode::BAD_REQUEST);

    // Happy-path create returns explicit runtime_available + loopback URL + devcontainer flag.
    let (status, body, _) = request(
        &h.owner,
        "POST",
        "/api/courses/C/scenarios/fix-sum/workspace",
        &[JSON_HDR, X_CARREL],
        r#"{"session_id":"happy-win-lin","write_devcontainer":true,"host_port":4123}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let v = value(&body);
    assert_eq!(v["session_id"], "happy-win-lin");
    assert_eq!(v["devcontainer_written"], true);
    assert!(v["runtime_available"].is_boolean());
    assert!(
        v["preview_url"]
            .as_str()
            .unwrap()
            .contains("127.0.0.1:4123")
            || v["preview_url"]
                .as_str()
                .unwrap()
                .contains(".kiri.localhost")
    );
}
