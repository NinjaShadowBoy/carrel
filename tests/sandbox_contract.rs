mod support;

use axum::{Router, http::StatusCode, middleware};
use carrel_rs::api;
use carrel_rs::api::listener::{LanHosts, ListenerMode, listener_gate};
use carrel_rs::config::Config;
use carrel_rs::exam::Store;
use carrel_rs::library::validate::validate_course;
use carrel_rs::remote::{RemoteState, RuntimeUpdate};
use carrel_rs::sandbox::{
    ExecResult, MAX_CODE_BYTES, OfflineSandbox, SandboxError, TestCaseResult,
};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::Arc;
use support::*;

const JSON_CT: &[(&str, &str)] = &[("content-type", "application/json")];
const LAN_HOST: &str = "192.168.1.10:4580";
const LAN_ORIGIN: &str = "http://192.168.1.10:4580";
const LAN_PEER: &str = "192.168.1.20:51000";

fn parse_json(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}

fn enable_runner() {
    Config::update_settings(br#"{"practical_runner_enabled": true}"#).unwrap();
}

fn disable_runner() {
    Config::update_settings(br#"{"practical_runner_enabled": false}"#).unwrap();
}

fn write_practical_bank(root: &std::path::Path, with_rubric: bool) {
    let variant_a = if with_rubric {
        json!({
            "id": "c1.a",
            "format": "code_write",
            "level": 1,
            "language": "python",
            "env": "python",
            "prompt": "Write add(a, b)",
            "model_answer": "def add(a, b): return a + b",
            "choice_points": 3,
            "sample_tests": ["assert add(1, 2) == 3"],
            "tests": [
                {"name": "basic", "code": "assert add(1, 2) == 3", "weight": 1},
                {"name": "neg", "code": "assert add(-2, 5) == 3", "weight": 2}
            ],
            "rubric": [{"id": "r1", "pts": 2, "point": "Clean O(1) implementation"}]
        })
    } else {
        json!({
            "id": "c1.a",
            "format": "code_write",
            "level": 1,
            "language": "python",
            "env": "python",
            "prompt": "Write add(a, b)",
            "model_answer": "def add(a, b): return a + b",
            "choice_points": 4,
            "sample_tests": ["assert add(1, 2) == 3"],
            "tests": [
                {"name": "basic", "code": "assert add(1, 2) == 3", "weight": 1},
                {"name": "neg", "code": "assert add(-2, 5) == 3", "weight": 3}
            ]
        })
    };
    let bank = json!({
        "course": "C",
        "version": 1,
        "topics": [{"id": "m1", "title": "M1"}],
        "concepts": [{
            "id": "c1",
            "topic": "m1",
            "title": "Add",
            "sources": ["notes.pdf"],
            "variants": [
                variant_a,
                {
                    "id": "c1.b",
                    "format": "mcq",
                    "level": 5,
                    "prompt": "Which?",
                    "options": ["aa", "bb"],
                    "key": 0,
                    "choice_points": 1,
                    "model_answer": "aa"
                }
            ]
        }]
    });
    std::fs::write(
        root.join("C").join("study").join("exam").join("bank.json"),
        serde_json::to_vec_pretty(&bank).unwrap(),
    )
    .unwrap();
}

async fn new_attempt(router: &Router) -> String {
    let (status, body, _) = request(
        router,
        "POST",
        "/api/courses/C/exam/attempts",
        JSON_CT,
        "{}",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    parse_json(&body)["id"].as_str().unwrap().to_owned()
}

fn ok_sandbox(passed_cases: Vec<TestCaseResult>) -> Arc<OfflineSandbox> {
    let cases = passed_cases;
    Arc::new(OfflineSandbox::with_handler(
        vec!["python".to_owned()],
        Arc::new(move |req| {
            Ok(ExecResult {
                preset: req.preset.clone(),
                status: "ok".to_owned(),
                duration_ms: 12,
                compile_stderr: None,
                cases: cases.clone(),
            })
        }),
    ))
}

fn gated_pair(
    lib: &std::path::Path,
    sandbox: Arc<OfflineSandbox>,
) -> (tempfile::TempDir, Router, Router) {
    let web = tempfile::tempdir().unwrap();
    std::fs::write(web.path().join("index.html"), "<html></html>").unwrap();
    let state = app_state(lib).with_sandbox(sandbox);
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
    let r_owner = remote.clone();
    let h_owner = hosts.clone();
    let owner = base.clone().layer(middleware::from_fn(move |req, next| {
        listener_gate(
            ListenerMode::Owner,
            h_owner.clone(),
            r_owner.clone(),
            req,
            next,
        )
    }));
    let lan = base.layer(middleware::from_fn(move |req, next| {
        listener_gate(ListenerMode::Lan, hosts.clone(), remote.clone(), req, next)
    }));
    (web, owner, lan)
}

async fn pair_study_cookie(owner: &Router, lan: &Router) -> String {
    let (status, body, _) = request(
        owner,
        "POST",
        "/api/remote/pairing",
        JSON_CT,
        r#"{"label":"Phone","scope":"study"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let code = parse_json(&body)["code"].as_str().unwrap().to_owned();
    let peer: SocketAddr = LAN_PEER.parse().unwrap();
    let (status, body, headers) = request_from(
        peer,
        lan,
        "POST",
        "/api/remote/pair",
        &[
            ("Host", LAN_HOST),
            ("Origin", LAN_ORIGIN),
            ("Content-Type", "application/json"),
            ("X-Carrel", "1"),
        ],
        &json!({ "code": code, "name": "Phone" }).to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    headers
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn run_endpoint_enforces_setting_size_unavailable_and_sample_only() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let (dir, root) = build_library();
    write_practical_bank(&root, false);

    let sandbox = ok_sandbox(vec![TestCaseResult {
        name: "case_1".to_owned(),
        passed: true,
        expected: None,
        actual: None,
        stderr: None,
        weight: 1.0,
    }]);
    let state = app_state(&root).with_sandbox(sandbox.clone());
    let router = router(state);
    let aid = new_attempt(&router).await;

    // 1. Default practical_runner_enabled == false -> 403 FORBIDDEN with hint.
    disable_runner();
    let (status, body, _) = request(
        &router,
        "POST",
        &format!("/api/courses/C/exam/attempts/{aid}/run"),
        JSON_CT,
        r#"{"item":1,"code":"def add(a,b): return a+b"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let j = parse_json(&body);
    assert_eq!(j["code"], "FORBIDDEN");
    assert!(
        j["hint"]
            .as_str()
            .unwrap_or("")
            .contains("practical_runner_enabled")
    );

    // 2. Oversized code (>64 KiB) -> 413 PAYLOAD_TOO_LARGE.
    enable_runner();
    let too_big = "x".repeat(MAX_CODE_BYTES + 1);
    let (status, body, _) = request(
        &router,
        "POST",
        &format!("/api/courses/C/exam/attempts/{aid}/run"),
        JSON_CT,
        &json!({"item": 1, "code": too_big}).to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(parse_json(&body)["code"], "PAYLOAD_TOO_LARGE");

    // 3. Enabled + in_progress executes ONLY q.sample_tests (never hidden q.tests).
    let (status, body, _) = request(
        &router,
        "POST",
        &format!("/api/courses/C/exam/attempts/{aid}/run"),
        JSON_CT,
        r#"{"item":1,"code":"def add(a,b): return a+b"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let j = parse_json(&body);
    assert_eq!(j["status"], "ok");
    assert_eq!(j["preset"], "python");
    let recorded = sandbox.recorded_requests();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].tests, json!(["assert add(1, 2) == 3"]));

    // 4. Unavailable sandbox -> 503 SANDBOX_UNAVAILABLE.
    let unavail_router = router_with_sandbox(&root, Arc::new(OfflineSandbox::unavailable()));
    let (status, body, _) = request(
        &unavail_router,
        "POST",
        &format!("/api/courses/C/exam/attempts/{aid}/run"),
        JSON_CT,
        r#"{"item":1,"code":"def add(a,b): return a+b"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(parse_json(&body)["code"], "SANDBOX_UNAVAILABLE");

    // 5. After submit, /run is rejected with 400 BAD_REQUEST.
    let (status, _, _) = request(
        &router,
        "POST",
        &format!("/api/courses/C/exam/attempts/{aid}/submit"),
        JSON_CT,
        r#"{"items":[{"n":1,"answer":{"text":"def add(a,b): return a+b"}}]}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = request(
        &router,
        "POST",
        &format!("/api/courses/C/exam/attempts/{aid}/run"),
        JSON_CT,
        r#"{"item":1,"code":"def add(a,b): return a+b"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    drop(dir);
}

fn router_with_sandbox(root: &std::path::Path, sandbox: Arc<OfflineSandbox>) -> Router {
    router(app_state(root).with_sandbox(sandbox))
}

#[tokio::test]
async fn lan_paired_phone_cannot_run_or_pull_and_never_sees_sandbox_paths() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    enable_runner();
    let (dir, root) = build_library();
    write_practical_bank(&root, false);

    let sandbox = ok_sandbox(vec![]);
    let (_web, owner, lan) = gated_pair(&root, sandbox);
    let aid = new_attempt(&owner).await;
    let cookie = pair_study_cookie(&owner, &lan).await;
    let peer: SocketAddr = LAN_PEER.parse().unwrap();

    // Paired phone POST .../run -> 403 FORBIDDEN.
    let (status, body, _) = request_from(
        peer,
        &lan,
        "POST",
        &format!("/api/courses/C/exam/attempts/{aid}/run"),
        &[
            ("Host", LAN_HOST),
            ("Origin", LAN_ORIGIN),
            ("Content-Type", "application/json"),
            ("X-Carrel", "1"),
            ("Cookie", &cookie),
        ],
        r#"{"item":1,"code":"pass"}"#,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "{}",
        String::from_utf8_lossy(&body)
    );

    // Paired phone POST /api/tools/sandbox/pull -> 403 FORBIDDEN.
    let (status, body, _) = request_from(
        peer,
        &lan,
        "POST",
        "/api/tools/sandbox/pull",
        &[
            ("Host", LAN_HOST),
            ("Origin", LAN_ORIGIN),
            ("Content-Type", "application/json"),
            ("X-Carrel", "1"),
            ("Cookie", &cookie),
        ],
        r#"{"preset":"python"}"#,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "{}",
        String::from_utf8_lossy(&body)
    );

    // Paired phone POST /api/sandbox/recheck -> 403 FORBIDDEN (owner-only).
    let (status, body, _) = request_from(
        peer,
        &lan,
        "POST",
        "/api/sandbox/recheck",
        &[
            ("Host", LAN_HOST),
            ("Origin", LAN_ORIGIN),
            ("Content-Type", "application/json"),
            ("X-Carrel", "1"),
            ("Cookie", &cookie),
        ],
        "{}",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "{}",
        String::from_utf8_lossy(&body)
    );

    // Owner POST /api/sandbox/recheck -> 200 OK with updated SandboxStatus shape.
    let (status, body, _) = request(&owner, "POST", "/api/sandbox/recheck", JSON_CT, "{}").await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let rechecked = parse_json(&body);
    assert_eq!(rechecked["available"], true);
    assert_eq!(rechecked["runtime"], "podman");
    assert_eq!(rechecked["reason"], "ready");
    assert!(rechecked["os"].is_string());
    assert_eq!(
        rechecked["preset_details"].as_array().unwrap().len(),
        carrel_rs::sandbox::PRESETS.len()
    );
    assert!(rechecked.get("path").is_none());
    assert!(rechecked.get("binary").is_none());

    // GET /api/app exposes tools.sandbox without any host binary path.
    let (status, body, _) = request_from(
        peer,
        &lan,
        "GET",
        "/api/app",
        &[("Host", LAN_HOST), ("Cookie", &cookie)],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let info = parse_json(&body);
    let sb = &info["tools"]["sandbox"];
    assert_eq!(sb["available"], true);
    assert_eq!(sb["runtime"], "podman");
    assert_eq!(sb["daemon_running"], true);
    assert_eq!(sb["reason"], "ready");
    assert!(sb["os"].is_string());
    assert!(sb["detected_runtimes"].is_array());
    assert_eq!(sb["cached_presets"], json!(["python"]));
    assert_eq!(
        sb["presets"].as_array().unwrap().len(),
        carrel_rs::sandbox::PRESETS.len()
    );
    assert_eq!(
        sb["preset_details"].as_array().unwrap().len(),
        carrel_rs::sandbox::PRESETS.len()
    );
    assert!(sb.get("path").is_none());
    assert!(sb.get("binary").is_none());
    drop(dir);
}

#[tokio::test]
async fn post_submit_pure_auto_grades_hidden_tests_with_zero_ai_jobs() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    enable_runner();
    let (dir, root) = build_library();
    write_practical_bank(&root, false);

    // Weight 1 passed, weight 3 failed => 4 * (1 / 4) = 1.0 pts.
    let sandbox = ok_sandbox(vec![
        TestCaseResult {
            name: "basic".to_owned(),
            passed: true,
            weight: 1.0,
            ..TestCaseResult::default()
        },
        TestCaseResult {
            name: "neg".to_owned(),
            passed: false,
            weight: 3.0,
            ..TestCaseResult::default()
        },
    ]);
    let router = router_with_sandbox(&root, sandbox.clone());
    let aid = new_attempt(&router).await;

    let (status, body, _) = request(
        &router,
        "POST",
        &format!("/api/courses/C/exam/attempts/{aid}/submit"),
        JSON_CT,
        r#"{"items":[{"n":1,"answer":{"text":"def add(a,b): return abs(a)+abs(b)"}}]}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let attempt = parse_json(&body);
    assert_eq!(attempt["status"], "graded");
    assert_eq!(attempt["items"][0]["auto"]["pts"], 1.0);
    assert_eq!(attempt["items"][0]["auto"]["max"], 4.0);
    assert_eq!(attempt["items"][0]["exec"]["status"], "ok");
    assert_eq!(
        attempt["items"][0]["exec"]["cases"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Hidden tests (2 cases) were executed, NOT sample_tests (1 case).
    let reqs = sandbox.recorded_requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].tests.as_array().unwrap().len(), 2);

    // Zero exam.grade jobs queued (0 tokens).
    let (status, jobs_body, _) = request(&router, "GET", "/api/jobs", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse_json(&jobs_body).as_array().unwrap().len(), 0);
    drop(dir);
}

#[tokio::test]
async fn post_submit_hybrid_rubric_and_unavailable_graceful_degradation() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    enable_runner();

    // Case A: sandbox succeeds -> pending item carries both auto and exec for exam.grade.
    let (dir_a, root_a) = build_library();
    write_practical_bank(&root_a, true);
    let sandbox_a = ok_sandbox(vec![
        TestCaseResult {
            name: "basic".to_owned(),
            passed: true,
            weight: 1.0,
            ..TestCaseResult::default()
        },
        TestCaseResult {
            name: "neg".to_owned(),
            passed: true,
            weight: 2.0,
            ..TestCaseResult::default()
        },
    ]);
    let router_a = router_with_sandbox(&root_a, sandbox_a);
    let aid_a = new_attempt(&router_a).await;
    let (status, body, _) = request(
        &router_a,
        "POST",
        &format!("/api/courses/C/exam/attempts/{aid_a}/submit"),
        JSON_CT,
        r#"{"items":[{"n":1,"answer":{"text":"def add(a,b): return a+b"}}]}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let attempt_a = parse_json(&body);
    assert_eq!(attempt_a["status"], "submitted");
    assert_eq!(attempt_a["items"][0]["auto"]["pts"], 3.0);
    assert_eq!(attempt_a["items"][0]["exec"]["status"], "ok");

    let store_a = Store::new(
        root_a.join("C").join("study").join("exam"),
        "C".to_owned(),
        "en".to_owned(),
    );
    let pending_a = store_a.pending_for(&aid_a).unwrap().expect("pending item");
    assert_eq!(
        pending_a.items[0].exec.as_ref().map(|e| e.status.as_str()),
        Some("ok")
    );

    // Case B: sandbox unavailable -> exec.status = "unavailable", rubric proceeds cleanly.
    let (dir_b, root_b) = build_library();
    write_practical_bank(&root_b, true);
    let sandbox_b = Arc::new(OfflineSandbox::with_handler(
        vec![],
        Arc::new(|_| Err(SandboxError::Unavailable("daemon stopped".to_owned()))),
    ));
    let router_b = router_with_sandbox(&root_b, sandbox_b);
    let aid_b = new_attempt(&router_b).await;
    let (status, body, _) = request(
        &router_b,
        "POST",
        &format!("/api/courses/C/exam/attempts/{aid_b}/submit"),
        JSON_CT,
        r#"{"items":[{"n":1,"answer":{"text":"def add(a,b): return a+b"}}]}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let attempt_b = parse_json(&body);
    assert_eq!(attempt_b["status"], "submitted");
    assert!(attempt_b["items"][0].get("auto").is_none());
    assert_eq!(attempt_b["items"][0]["exec"]["status"], "unavailable");
    drop(dir_a);
    drop(dir_b);
}

#[tokio::test]
async fn pull_endpoint_validates_preset_allowlist_and_availability() {
    let (_dir, root) = build_library();
    let ok_router = router_with_sandbox(&root, ok_sandbox(vec![]));
    let (status, body, _) = request(
        &ok_router,
        "POST",
        "/api/tools/sandbox/pull",
        JSON_CT,
        r#"{"preset":"alpine:latest"}"#,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "{}",
        String::from_utf8_lossy(&body)
    );

    let (status, body, _) = request(
        &ok_router,
        "POST",
        "/api/tools/sandbox/pull",
        JSON_CT,
        r#"{"preset":"c-gcc"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let pulled = parse_json(&body);
    assert_eq!(pulled["ok"], true);
    assert_eq!(pulled["preset"], "c-gcc");
    assert_eq!(pulled["image"], "gcc:14-bookworm");

    let (_dir2, root2) = build_library();
    let unavail_router = router_with_sandbox(&root2, Arc::new(OfflineSandbox::unavailable()));
    let (status, body, _) = request(
        &unavail_router,
        "POST",
        "/api/tools/sandbox/pull",
        JSON_CT,
        r#"{"preset":"python"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(parse_json(&body)["code"], "SANDBOX_UNAVAILABLE");
}

#[test]
fn bank_validation_rejects_unknown_sandbox_env_preset() {
    let (dir, root) = build_library();
    let bad_bank = json!({
        "course": "C",
        "version": 1,
        "topics": [{"id": "m1", "title": "M1"}, {"id": "m2", "title": "M2"}],
        "concepts": [{
            "id": "c1",
            "topic": "m1",
            "title": "Code",
            "sources": ["notes.pdf"],
            "variants": [
                {
                    "id": "c1.a",
                    "format": "code_write",
                    "language": "python",
                    "env": "arbitrary-image:latest",
                    "prompt": "Write f",
                    "model_answer": "def f(): pass",
                    "tests": ["assert True"]
                },
                {
                    "id": "c1.b",
                    "format": "mcq",
                    "prompt": "Pick",
                    "options": ["aa", "bb"],
                    "key": 0,
                    "choice_points": 1,
                    "model_answer": "aa"
                }
            ]
        }]
    });
    std::fs::write(
        root.join("C").join("study").join("exam").join("bank.json"),
        serde_json::to_vec_pretty(&bad_bank).unwrap(),
    )
    .unwrap();
    let report = validate_course(&root.join("C"));
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.contains("unknown sandbox env")),
        "expected unknown sandbox env error, got: {:?}",
        report.errors
    );
    drop(dir);
}
