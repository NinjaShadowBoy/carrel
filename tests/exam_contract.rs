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
async fn exam_summary_after_create() {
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
    let v: serde_json::Value = serde_json::from_slice(&resp).unwrap();
    assert!(v.is_object());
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
