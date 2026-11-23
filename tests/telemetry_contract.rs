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

use axum::http::{StatusCode, header};
use support::*;

fn value(body: &[u8]) -> serde_json::Value {
    serde_json::from_slice(body).unwrap()
}

#[tokio::test]
async fn events_sse_initial_frame() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let (status, body, headers) = request(&router, "GET", "/api/events", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers.get(header::CONTENT_TYPE).unwrap(),
        "text/event-stream"
    );
    assert_eq!(body, b": connected\n\n");
    assert_eq!(headers.get(header::CACHE_CONTROL).unwrap(), "no-store");
}

#[tokio::test]
async fn usage_zeroed_on_fresh_library() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let (status, body, _) = request(&router, "GET", "/api/usage", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let usage = value(&body);
    assert_eq!(usage["total"]["input_tokens"], 0);
    assert_eq!(usage["total"]["output_tokens"], 0);
    assert_eq!(usage["by_course"], serde_json::json!({}));
    assert_eq!(usage["by_provider"], serde_json::json!({}));
    assert_eq!(usage["by_type"], serde_json::json!({}));
}

#[tokio::test]
async fn analytics_zeroed_on_fresh_library() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let (status, body, _) = request(&router, "GET", "/api/analytics", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let report = value(&body);
    assert!(
        report["generated_at"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
    assert_eq!(report["totals"]["jobs"], 0);
    assert_eq!(report["totals"]["input"], 0);
    for key in [
        "by_category",
        "by_task",
        "by_model",
        "by_provider",
        "by_course",
    ] {
        assert_eq!(report[key], serde_json::json!({}), "key: {key}");
    }
    assert_eq!(report["series"], serde_json::json!([]));
    assert_eq!(report["events"], serde_json::json!([]));
    for key in ["courses", "tasks", "categories", "providers", "models"] {
        assert_eq!(report["facets"][key], serde_json::json!([]), "key: {key}");
    }
}

#[tokio::test]
async fn changelog_contract() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let (status, body, _) = request(&router, "GET", "/api/changelog", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let changelog = value(&body);
    assert_eq!(changelog["version"], "test");
    assert_eq!(changelog["markdown"], "");
}
