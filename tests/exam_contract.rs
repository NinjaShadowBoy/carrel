// Source modules are included wholesale by #[path]; unused helpers are expected here.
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

use support::*;

fn assert_no_exam_secrets(body: &[u8]) {
    let text = String::from_utf8_lossy(body);
    for secret in [
        "rubric",
        "key",
        "model_answer",
        "explanation",
        "solution_diagram",
    ] {
        assert!(
            !text.contains(&format!("\"{}\"", secret)),
            "body leaked {secret}: {text}"
        );
    }
}

static CONFIG_ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct ConfigEnv {
    _guard: tokio::sync::MutexGuard<'static, ()>,
    previous: Option<std::ffi::OsString>,
}

impl ConfigEnv {
    async fn set(path: &std::path::Path) -> Self {
        let guard = CONFIG_ENV_LOCK.lock().await;
        let previous = std::env::var_os("CARREL_CONFIG_DIR");
        unsafe { std::env::set_var("CARREL_CONFIG_DIR", path) };
        Self {
            _guard: guard,
            previous,
        }
    }
}

impl Drop for ConfigEnv {
    fn drop(&mut self) {
        match &self.previous {
            Some(value) => unsafe { std::env::set_var("CARREL_CONFIG_DIR", value) },
            None => unsafe { std::env::remove_var("CARREL_CONFIG_DIR") },
        }
    }
}

fn build_bankless_library() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::TempDir::new().unwrap();
    let root = dir.path().to_path_buf();
    std::fs::write(root.join("carrel.json"), "{}").unwrap();
    let study = root.join("C").join("study");
    std::fs::create_dir_all(&study).unwrap();
    std::fs::write(study.join("course.json"), r#"{"title":"C"}"#).unwrap();
    (dir, root)
}

#[tokio::test]
async fn exam_create_hides_secrets() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let body = r#"{"count":2,"lang":"both"}"#;
    let (status, resp, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    assert!(v["id"].is_string());
    assert_eq!(v["lang"], "both");
    let text = String::from_utf8_lossy(&resp);
    for secret in [
        "rubric",
        "key",
        "model_answer",
        "explanation",
        "solution_diagram",
    ] {
        assert!(
            !text.contains(&format!("\"{}\"", secret)),
            "body leaked {}",
            secret
        );
    }
}

#[tokio::test]
async fn exam_get_in_progress_hides_secrets() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let body = r#"{"count":2,"lang":"both"}"#;
    let (status, resp, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    let id = v["id"].as_str().unwrap().to_string();
    let uri = format!("/api/courses/C/exam/attempts/{}", id);
    let (status, resp, _) = request(&router, "GET", &uri, &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    assert!(v["id"].is_string());
    assert_eq!(v["lang"], "both");
    let text = String::from_utf8_lossy(&resp);
    for secret in [
        "rubric",
        "key",
        "model_answer",
        "explanation",
        "solution_diagram",
    ] {
        assert!(
            !text.contains(&format!("\"{}\"", secret)),
            "body leaked {}",
            secret
        );
    }
}

#[tokio::test]
async fn exam_start_then_submit() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let body = r#"{"count":2,"lang":"both"}"#;
    let (status, resp, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    let id = v["id"].as_str().unwrap().to_string();
    let start_uri = format!("/api/courses/C/exam/attempts/{}/start", id);
    let (status, _, _) = request(
        &router,
        "POST",
        &start_uri,
        &[("Content-Type", "application/json")],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let submit_uri = format!("/api/courses/C/exam/attempts/{}/submit", id);
    let submit_body = r#"{"items":[{"n":1,"answer":{"choice":1,"text":"x","confidence":"sure"}},{"n":2,"answer":{"choice":1,"text":"x","confidence":"sure"}}]}"#;
    let (status, resp, _) = request(
        &router,
        "POST",
        &submit_uri,
        &[("Content-Type", "application/json")],
        submit_body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    assert_eq!(v["status"], "submitted");
}

#[tokio::test]
async fn exam_get_after_submit_shows_model_answer() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let body = r#"{"count":2,"lang":"both"}"#;
    let (status, resp, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    let id = v["id"].as_str().unwrap().to_string();
    let submit_uri = format!("/api/courses/C/exam/attempts/{}/submit", id);
    let submit_body = r#"{"items":[{"n":1,"answer":{"choice":1,"text":"x","confidence":"sure"}},{"n":2,"answer":{"choice":1,"text":"x","confidence":"sure"}}]}"#;
    let (status, _, _) = request(
        &router,
        "POST",
        &submit_uri,
        &[("Content-Type", "application/json")],
        submit_body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let uri = format!("/api/courses/C/exam/attempts/{}", id);
    let (status, resp, _) = request(&router, "GET", &uri, &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let text = String::from_utf8_lossy(&resp);
    assert!(text.contains("model_answer"));
}

#[tokio::test]
async fn exam_abandon_returns_ok() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let body = r#"{"count":2,"lang":"both"}"#;
    let (status, resp, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    let id = v["id"].as_str().unwrap().to_string();
    let abandon_uri = format!("/api/courses/C/exam/attempts/{}/abandon", id);
    let (status, resp, _) = request(
        &router,
        "POST",
        &abandon_uri,
        &[("Content-Type", "application/json")],
        "",
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    assert_eq!(v["ok"], true);
}

#[tokio::test]
async fn exam_summary_after_create_is_a_reduced_dashboard() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let body = r#"{"count":2,"lang":"both"}"#;
    let (status, _, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let (status, resp, _) = request(&router, "GET", "/api/courses/C/exam/summary", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_no_exam_secrets(&resp);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    assert_eq!(v["course"], "C");
    assert_eq!(v["total"], 2);
    assert_eq!(v["new"], 2);
    assert_eq!(v["due"], 0);
    assert_eq!(v["topics"].as_array().map(Vec::len), Some(2));
    assert_eq!(v["concepts"].as_array().map(Vec::len), Some(2));
    assert_eq!(v["attempts"].as_array().map(Vec::len), Some(1));
    assert_eq!(v["topics"][0]["concepts"], 1);
    assert_eq!(v["concepts"][0]["lessons"][0], "0001-a");
    assert!(v["calibration"].is_object());
    let row = &v["attempts"][0];
    assert!(row["id"].is_string());
    assert_eq!(row["items"], 2);
    assert_eq!(row["status"], "in_progress");
    assert_eq!(row["lang"], "both");
    assert_eq!(row["score"], serde_json::Value::Null);
    assert!(row.get("q").is_none());
    assert!(row.get("items").is_none_or(|v| !v.is_array()));
    assert!(row.get("answer").is_none());
    assert!(!String::from_utf8_lossy(&resp).contains("\"answer\""));
}

#[tokio::test]
async fn exam_summary_after_submit_still_hides_secrets() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let router = router(state);
    let body = r#"{"count":2,"lang":"both"}"#;
    let (status, resp, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let created: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    let aid = created["id"].as_str().unwrap();
    let submit_uri = format!("/api/courses/C/exam/attempts/{aid}/submit");
    let submit =
        r#"{"items":[{"n":1,"answer":{"choice":1,"text":"x"}},{"n":2,"answer":{"text":"M"}}]}"#;
    let (status, _, _) = request(
        &router,
        "POST",
        &submit_uri,
        &[("Content-Type", "application/json")],
        submit,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let (status, resp, _) = request(&router, "GET", "/api/courses/C/exam/summary", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_no_exam_secrets(&resp);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    assert_eq!(v["attempts"][0]["status"], "submitted");
    assert_eq!(v["attempts"][0]["id"], aid);
    assert_eq!(v["attempts"][0]["items"], 2);
}

#[tokio::test]
async fn exam_summary_without_bank_has_the_full_empty_shape() {
    let (dir, _) = build_bankless_library();
    let state = app_state(dir.path());
    let router = router(state);
    let (status, resp, _) = request(&router, "GET", "/api/courses/C/exam/summary", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_no_exam_secrets(&resp);
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    assert_eq!(v["course"], "C");
    assert_eq!(v["total"], 0);
    assert_eq!(v["attempts"].as_array().map(Vec::len), Some(0));
    assert_eq!(v["topics"].as_array().map(Vec::len), Some(0));
    assert_eq!(v["concepts"].as_array().map(Vec::len), Some(0));
    assert!(v["calibration"].is_object());
}

#[tokio::test]
async fn guest_submit_skips_auto_grade_when_daily_ai_is_used_up() {
    let config = tempfile::tempdir().unwrap();
    std::fs::write(
        config.path().join("config.json"),
        r#"{"settings":{"guest_daily_ai":1}}"#,
    )
    .unwrap();
    let _config_env = ConfigEnv::set(config.path()).await;

    let (dir, _) = build_library();
    let remote = std::sync::Arc::new(crate::api::remote_domain::RemoteState::default());
    remote
        .set_runtime(crate::api::remote_domain::RuntimeUpdate {
            enabled: Some(true),
            ..Default::default()
        })
        .unwrap();
    remote.set_codes(["submitquota"]);
    remote.new_invite("guest", "alice").unwrap();
    let (_device, cookie) = remote
        .pair(
            "submitquota",
            "Phone",
            "test-agent",
            "127.0.0.1",
            Some("guest"),
        )
        .unwrap();
    let cookie_header = format!("{}={}", crate::api::remote_routes::DEVICE_COOKIE, cookie);
    let headers = [
        ("Content-Type", "application/json"),
        ("Cookie", cookie_header.as_str()),
    ];
    let web_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel/web/dist");
    let router = crate::api::app_with_shared(
        app_state(dir.path()),
        web_dir,
        std::sync::Arc::new(crate::api::event_hub::EventHub::default()),
        remote,
    );

    let (status, bytes, _) = request(
        &router,
        "POST",
        "/api/jobs",
        &headers,
        r#"{"type":"lesson.create","course":"C","params":{"learner":"alice"}}"#,
    )
    .await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );

    let (status, bytes, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &headers,
        r#"{"count":2,"lang":"both"}"#,
    )
    .await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let created: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let aid = created["id"].as_str().unwrap();
    let submit_uri = format!("/api/courses/C/exam/attempts/{aid}/submit");
    let (status, bytes, _) = request(
        &router,
        "POST",
        &submit_uri,
        &headers,
        r#"{"items":[{"n":1,"answer":{"choice":1,"text":"x"}},{"n":2,"answer":{"text":"M"}}]}"#,
    )
    .await;
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let submitted: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(submitted["status"], "submitted");

    let (status, bytes, _) = request(&router, "GET", "/api/jobs", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let jobs: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let grades: Vec<_> = jobs
        .as_array()
        .unwrap()
        .iter()
        .filter(|job| job["type"] == "exam.grade" && job["params"]["attempt"] == aid)
        .collect();
    assert!(
        grades.is_empty(),
        "capped guest must not get an auto-grade job"
    );
}

#[tokio::test]
async fn exam_without_bank_is_bad_request() {
    let (dir, _) = build_bankless_library();
    let state = app_state(dir.path());
    let router = router(state);
    let body = r#"{"count":2,"lang":"both"}"#;
    let (status, _, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        body,
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::BAD_REQUEST);
}
