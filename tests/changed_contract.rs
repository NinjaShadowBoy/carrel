// Offline contract for `changed` events published by package imports and
// exam scan uploads. No timers, no network, no user-library writes.

use carrel_rs::{api, model};
mod support;

use axum::{
    Router,
    body::{Body, BodyDataStream},
    extract::Extension,
    http::{Request, StatusCode, header},
};
use carrel_rs::api::event_hub::EventHub;
use carrel_rs::api::upload::{ScriptedSpill, UploadSpill};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc};
use support::{app_state, build_library, request};
use tokio_stream::StreamExt;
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

const IMPORT_CT: &str = "multipart/form-data; boundary=----carrel-import-boundary";

fn multipart_import(zip: &[u8]) -> Vec<u8> {
    let boundary = "----carrel-import-boundary";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"pack.carrel\"\r\nContent-Type: application/zip\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(zip);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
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
        r#"{"count":2,"lang":"both","mode":"paper"}"#,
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

fn lesson_result(
    course: &str,
    lesson: &str,
    terms: i64,
    concepts: i64,
    topics: i64,
) -> model::ImportResult {
    model::ImportResult {
        course: course.to_owned(),
        kind: "lesson".to_owned(),
        lesson: Some(lesson.to_owned()),
        added: model::Added {
            terms,
            concepts,
            topics,
        },
        ..model::ImportResult::default()
    }
}

#[test]
fn lesson_import_with_terms_publishes_glossary_once() {
    let hub = Arc::new(EventHub::default());
    let mut rx = hub.subscribe();

    api::package_routes::publish_import(&hub, &lesson_result("C", "0001-b", 2, 0, 0));

    let events = drain(&mut rx);
    assert_eq!(
        events,
        vec![
            json!({"type": "changed", "course": "C", "what": "syllabus"}),
            json!({"type": "changed", "course": "C", "what": "lesson", "id": "0001-b"}),
            json!({"type": "changed", "course": "C", "what": "glossary"}),
        ]
    );
}

#[test]
fn lesson_import_with_exam_content_publishes_exam_once() {
    for (concepts, topics) in [(1, 0), (0, 1), (2, 3)] {
        let hub = Arc::new(EventHub::default());
        let mut rx = hub.subscribe();

        api::package_routes::publish_import(
            &hub,
            &lesson_result("C", "0001-b", 0, concepts, topics),
        );

        let events = drain(&mut rx);
        assert_eq!(
            events,
            vec![
                json!({"type": "changed", "course": "C", "what": "syllabus"}),
                json!({"type": "changed", "course": "C", "what": "lesson", "id": "0001-b"}),
                json!({"type": "changed", "course": "C", "what": "exam"}),
            ],
            "concepts={concepts} topics={topics}"
        );
    }
}

#[test]
fn lesson_import_with_terms_and_exam_content_publishes_each_what_once_in_go_order() {
    let hub = Arc::new(EventHub::default());
    let mut rx = hub.subscribe();

    api::package_routes::publish_import(&hub, &lesson_result("C", "0001-b", 3, 4, 5));

    let events = drain(&mut rx);
    assert_eq!(
        events,
        vec![
            json!({"type": "changed", "course": "C", "what": "syllabus"}),
            json!({"type": "changed", "course": "C", "what": "lesson", "id": "0001-b"}),
            json!({"type": "changed", "course": "C", "what": "glossary"}),
            json!({"type": "changed", "course": "C", "what": "exam"}),
        ]
    );
    let whats: Vec<&str> = events
        .iter()
        .map(|event| event["what"].as_str().unwrap())
        .collect();
    assert_eq!(whats, ["syllabus", "lesson", "glossary", "exam"]);
}

async fn guest_cookie(router: &Router) -> String {
    let (status, _, _) =
        request(router, "PUT", "/api/remote", &[JSON], r#"{"enabled":true}"#).await;
    assert_eq!(status, StatusCode::OK);
    let (status, bytes, _) = request(
        router,
        "POST",
        "/api/remote/pairing",
        &[JSON],
        r#"{"scope":"guest","learner":"alice"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let code = serde_json::from_slice::<Value>(&bytes).unwrap()["code"]
        .as_str()
        .unwrap()
        .to_owned();
    let (status, _, headers) = request(
        router,
        "POST",
        "/api/remote/pair",
        &[JSON],
        &format!(r#"{{"code":"{code}","name":"Phone"}}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    headers[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .strip_prefix("carrel_device=")
        .unwrap()
        .to_owned()
}

async fn open_events(router: &Router, cookie: Option<&str>) -> BodyDataStream {
    let mut builder = Request::builder()
        .uri("/api/events")
        .header(header::HOST, "localhost:4517");
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, format!("carrel_device={cookie}"));
    }
    let response = router
        .clone()
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/event-stream"
    );
    let mut frames = response.into_body().into_data_stream();
    let connected = frames.next().await.unwrap().unwrap();
    assert_eq!(
        String::from_utf8(connected.to_vec()).unwrap(),
        ": connected\n\n"
    );
    frames
}

async fn next_data_frame(frames: &mut BodyDataStream) -> Value {
    let raw = frames.next().await.unwrap().unwrap();
    let frame = String::from_utf8(raw.to_vec()).unwrap();
    assert!(
        frame.starts_with("data: ") && frame.ends_with("\n\n"),
        "unexpected frame: {frame:?}"
    );
    serde_json::from_str(&frame[6..frame.len() - 2]).unwrap()
}

#[tokio::test]
async fn devices_changed_event_passes_guest_filter_and_reaches_wire() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let router = api::app_with_events(app_state(dir.path()), web_dir(), hub.clone());
    let cookie = guest_cookie(&router).await;
    let mut frames = open_events(&router, Some(&cookie)).await;

    hub.publish(json!({"type": "changed", "what": "devices", "id": "dev-1"}));

    assert_eq!(
        next_data_frame(&mut frames).await,
        json!({"type": "changed", "what": "devices", "id": "dev-1"})
    );
}

#[tokio::test]
async fn spilled_uploads_still_publish_changed_events() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let scripted = Arc::new(ScriptedSpill::forcing(true));
    let spill: Arc<dyn UploadSpill> = scripted.clone();
    let router =
        api::app_with_events(app_state(dir.path()), web_dir(), hub.clone()).layer(Extension(spill));

    let (status, bytes, _) = request(
        &router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[JSON],
        r#"{"count":2,"lang":"both","mode":"paper"}"#,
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

    let (status, bytes, _) = request(
        &router,
        "POST",
        &format!("/api/courses/C/exam/attempts/{aid}/scans"),
        &[SCAN_CT],
        &multipart_scan("page-2.png"),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    assert_eq!(
        drain(&mut rx),
        vec![json!({"type": "changed", "course": "C", "what": "exam"})]
    );

    let package = export(&router, "/api/courses/C/export?kind=course").await;
    import(
        &router,
        "/api/import?target=new&name=SpilledImport",
        Some(IMPORT_CT),
        &multipart_import(&package),
    )
    .await;
    assert_eq!(
        drain(&mut rx),
        vec![json!({"type": "changed", "course": "SpilledImport", "what": "course"})]
    );
    assert!(
        scripted.recorded().len() >= 2,
        "both routes must use the seam"
    );
}
