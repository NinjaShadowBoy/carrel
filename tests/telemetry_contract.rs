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

use crate::app::AppState;
use api::event_hub::EventHub;
use axum::{
    Router,
    body::{Body, BodyDataStream},
    http::{Request, StatusCode, header},
    response::Response,
};
use std::{path::PathBuf, sync::Arc};
use support::*;
use tokio_stream::StreamExt;
use tower::ServiceExt;

fn value(body: &[u8]) -> serde_json::Value {
    serde_json::from_slice(body).unwrap()
}

fn router_with_events(state: AppState, hub: Arc<EventHub>) -> Router {
    let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel")
        .join("web")
        .join("dist");
    api::app_with_events(state, web_dir, hub)
}

async fn open_events(router: &Router) -> Response {
    let request = Request::builder()
        .method("GET")
        .uri("/api/events")
        .header(header::HOST, "localhost:4517")
        .body(Body::empty())
        .unwrap();
    router.clone().oneshot(request).await.unwrap()
}

async fn next_frame(stream: &mut BodyDataStream) -> String {
    let chunk = stream
        .next()
        .await
        .expect("stream ended before the next frame")
        .expect("frame error");
    String::from_utf8(chunk.to_vec()).unwrap()
}

#[tokio::test]
async fn events_sse_initial_frame() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let router = router_with_events(app_state(dir.path()), hub);
    let response = open_events(&router).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        "text/event-stream"
    );
    assert_eq!(
        response.headers().get(header::CACHE_CONTROL).unwrap(),
        "no-store"
    );
    let mut stream = response.into_body().into_data_stream();
    assert_eq!(next_frame(&mut stream).await, ": connected\n\n");
}

#[tokio::test]
async fn events_stream_ends_when_hub_is_dropped() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let router = router_with_events(app_state(dir.path()), hub.clone());
    let response = open_events(&router).await;
    let mut stream = response.into_body().into_data_stream();
    assert_eq!(next_frame(&mut stream).await, ": connected\n\n");
    drop(router);
    drop(hub);
    assert!(
        stream.next().await.is_none(),
        "stream must close with the hub"
    );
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
    assert_eq!(changelog["markdown"], include_str!("../CHANGELOG.md"));
}
