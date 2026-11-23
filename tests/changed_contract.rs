// Offline contract for `changed` events published by package imports and
// exam scan uploads. No timers, no network, no user-library writes.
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

use api::event_hub::EventHub;
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc};
use support::{app_state, build_library, request};
use tower::ServiceExt;

const JSON: (&str, &str) = ("Content-Type", "application/json");
const SCAN_CT: (&str, &str) = (
    "Content-Type",
    "multipart/form-data; boundary=----carrel-scan-boundary",
);
const SECRET: &str = "SECRET-MUST-NOT-LEAK";

fn web_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel")
        .join("web")
        .join("dist")
}

fn drain(rx: &mut tokio::sync::broadcast::Receiver<String>) -> Vec<Value> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        assert!(!raw.contains("event:"), "unexpected event: line");
        assert!(!raw.contains(SECRET), "secret leaked into changed event");
        out.push(serde_json::from_str(&raw).unwrap());
    }
    out
}

async fn export(router: &Router, uri: &str) -> Vec<u8> {
    let (status, bytes, _) = request(router, "GET", uri, &[], "").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    bytes
}

async fn import(router: &Router, uri: &str, content_type: Option<&str>, bytes: &[u8]) {
    let mut builder = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::HOST, "localhost:4517")
        .header(header::CONTENT_LENGTH, bytes.len().to_string());
    if let Some(ct) = content_type {
        builder = builder.header(header::CONTENT_TYPE, ct);
    }
    let request = builder.body(Body::from(bytes.to_vec())).unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
}

fn multipart_scan(name: &str) -> String {
    format!(
        "--{b}\r\nContent-Disposition: form-data; name=\"files[]\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\nPNG-BYTES\r\n--{b}--\r\n",
        b = "----carrel-scan-boundary"
    )
}

#[tokio::test]
async fn course_import_publishes_changed_course() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let router = api::app_with_events(app_state(dir.path()), web_dir(), hub.clone());
    let package = export(&router, "/api/courses/C/export?kind=course").await;
    let mut rx = hub.subscribe();

    import(
        &router,
        "/api/import?target=new&name=Copy",
        Some("application/zip"),
        &package,
    )
    .await;

    let events = drain(&mut rx);
    assert_eq!(events.len(), 1, "unexpected events: {events:?}");
    assert_eq!(
        events[0],
        json!({"type": "changed", "course": "Copy", "what": "course"})
    );
}

#[tokio::test]
async fn lesson_and_exam_imports_publish_syllabus_lesson_and_exam() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let router = api::app_with_events(app_state(dir.path()), web_dir(), hub.clone());
    let lesson_pkg = export(&router, "/api/courses/C/export?kind=lesson&lesson=0001-a").await;
    let exam_pkg = export(&router, "/api/courses/C/export?kind=exam").await;
    let mut rx = hub.subscribe();

    import(
        &router,
        "/api/import?target=C",
        Some("application/zip"),
        &lesson_pkg,
    )
    .await;
    let events = drain(&mut rx);
    assert_eq!(
        events,
        vec![
            json!({"type": "changed", "course": "C", "what": "syllabus"}),
            json!({"type": "changed", "course": "C", "what": "lesson", "id": "0001-a-shared"}),
        ]
    );

    import(
        &router,
        "/api/import?target=C",
        Some("application/zip"),
        &exam_pkg,
    )
    .await;
    let events = drain(&mut rx);
    assert_eq!(
        events,
        vec![json!({"type": "changed", "course": "C", "what": "exam"})]
    );
}

#[tokio::test]
async fn scan_upload_publishes_changed_exam() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let router = api::app_with_events(app_state(dir.path()), web_dir(), hub.clone());
    let (status, bytes, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[JSON],
        r#"{"count":2,"lang":"both"}"#,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let attempt: Value = serde_json::from_slice(&bytes).unwrap();
    let aid = attempt["id"].as_str().unwrap();
    let mut rx = hub.subscribe();
    let uri = format!("/api/courses/C/exam/attempts/{aid}/scans");

    let (status, bytes, headers) = request(
        &router,
        "POST",
        &uri,
        &[SCAN_CT],
        &multipart_scan("page-1.png"),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    assert_eq!(
        headers[header::CONTENT_TYPE],
        "application/json; charset=utf-8"
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        json!({"files": ["page-1.png"]})
    );

    let events = drain(&mut rx);
    assert_eq!(
        events,
        vec![json!({"type": "changed", "course": "C", "what": "exam"})]
    );
}
