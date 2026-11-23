// Offline contract for the `/api/events` SSE transport: framing, manual
// heartbeat, guest filtering and revoked-device cutoff. No timers or network.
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
    body::{Body, BodyDataStream},
    http::{Request, StatusCode, header},
};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc};
use support::{app_state, build_library, request};
use tokio_stream::StreamExt;
use tower::ServiceExt;

const JSON: (&str, &str) = ("Content-Type", "application/json");
const SECRET: &str = "SECRET-MUST-NOT-LEAK";

fn web_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel")
        .join("web")
        .join("dist")
}

fn events_request(cookie: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder()
        .uri("/api/events")
        .header(header::HOST, "localhost:4517");
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, format!("carrel_device={cookie}"));
    }
    builder.body(Body::empty()).unwrap()
}

async fn open_stream(router: &Router, cookie: Option<&str>) -> BodyDataStream {
    let response = router
        .clone()
        .oneshot(events_request(cookie))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/event-stream"
    );
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(response.headers()[header::CONNECTION], "keep-alive");
    assert_eq!(response.headers()["x-accel-buffering"], "no");
    let mut frames = response.into_body().into_data_stream();
    assert_eq!(frame(&mut frames).await, ": connected\n\n");
    frames
}

async fn frame(frames: &mut BodyDataStream) -> String {
    match frames.next().await {
        Some(Ok(bytes)) => String::from_utf8(bytes.to_vec()).unwrap(),
        Some(Err(error)) => panic!("SSE body error: {error}"),
        None => panic!("SSE stream ended early"),
    }
}

fn assert_secret_free(payload: &Value) {
    assert!(
        !serde_json::to_string(payload).unwrap().contains(SECRET),
        "secret leaked into guest SSE payload: {payload}"
    );
}

async fn data_frame(frames: &mut BodyDataStream) -> Value {
    let frame = frame(frames).await;
    assert!(frame.starts_with("data: "), "unexpected frame: {frame:?}");
    assert!(frame.ends_with("\n\n"), "unframed event: {frame:?}");
    assert!(!frame.contains("event:"), "unexpected event: line");
    let payload = &frame["data: ".len()..frame.len() - 2];
    serde_json::from_str(payload).unwrap_or_else(|error| panic!("bad payload {payload}: {error}"))
}

/// Pair a device through the router so the test never builds RemoteState by
/// hand. Returns the cookie value and the device id.
async fn pair(router: &Router, scope: &str, learner: &str) -> (String, String) {
    let (status, _, _) =
        request(router, "PUT", "/api/remote", &[JSON], r#"{"enabled":true}"#).await;
    assert_eq!(status, StatusCode::OK);
    let body = format!(r#"{{"scope":"{scope}","learner":"{learner}"}}"#);
    let (status, bytes, _) = request(router, "POST", "/api/remote/pairing", &[JSON], &body).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let pairing: Value = serde_json::from_slice(&bytes).unwrap();
    let code = pairing["code"].as_str().unwrap();
    let body = format!(r#"{{"code":"{code}","name":"Phone"}}"#);
    let (status, bytes, headers) =
        request(router, "POST", "/api/remote/pair", &[JSON], &body).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let device: Value = serde_json::from_slice(&bytes).unwrap();
    let cookie = headers
        .get(header::SET_COOKIE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .and_then(|value| value.strip_prefix("carrel_device="))
        .unwrap()
        .to_owned();
    (cookie, device["id"].as_str().unwrap().to_owned())
}

async fn post_job(router: &Router, learner: &str) -> String {
    // A secret-looking param on the unrelated job only: the guest must never
    // receive it, while the owner is allowed to see the full job payload.
    let secret = if learner == "bob" {
        format!(r#","model_answer":"{SECRET}""#)
    } else {
        String::new()
    };
    let body = format!(
        r#"{{"type":"bank.build","course":"C","params":{{"learner":"{learner}"{secret}}}}}"#
    );
    let (status, bytes, _) = request(router, "POST", "/api/jobs", &[JSON], &body).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let job: Value = serde_json::from_slice(&bytes).unwrap();
    job["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn connected_ping_and_event_frames_have_sse_shape() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let router = api::app_with_events(app_state(dir.path()), web_dir(), hub.clone());
    let mut frames = open_stream(&router, None).await;

    hub.publish(json!({"type": "changed", "course": "C", "what": "exam"}));
    let changed = data_frame(&mut frames).await;
    assert_eq!(changed["type"], "changed");
    assert_eq!(changed["course"], "C");
    assert_eq!(changed["what"], "exam");

    hub.ping();
    assert_eq!(frame(&mut frames).await, ": ping\n\n");
}

#[tokio::test]
async fn guest_sees_changed_and_own_job_but_not_unrelated_job() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let router = api::app_with_events(app_state(dir.path()), web_dir(), hub.clone());
    let (cookie, _) = pair(&router, "guest", "alice").await;
    let mut frames = open_stream(&router, Some(&cookie)).await;

    hub.publish(json!({"type": "changed", "what": "devices", "id": "dev-1"}));
    let changed = data_frame(&mut frames).await;
    assert_eq!(changed["type"], "changed");
    assert_eq!(changed["what"], "devices");
    assert_secret_free(&changed);

    let other_id = post_job(&router, "bob").await;
    hub.publish(json!({"type": "job.log", "id": other_id, "entry": {"text": SECRET}}));
    // The sentinel is published after the drops: receiving it proves the
    // guest never saw the bob job or its log, without waiting on a timer.
    hub.publish(json!({"type": "changed", "what": "syllabus"}));
    let sentinel = data_frame(&mut frames).await;
    assert_eq!(sentinel["what"], "syllabus");
    assert_secret_free(&sentinel);

    let own_id = post_job(&router, "alice").await;
    let own = data_frame(&mut frames).await;
    assert_eq!(own["type"], "job");
    assert_eq!(own["job"]["params"]["learner"], "alice");
    assert_eq!(own["job"]["id"], own_id);
    assert_secret_free(&own);

    hub.publish(json!({"type": "job.log", "id": own_id, "entry": {"text": "ok"}}));
    let log = data_frame(&mut frames).await;
    assert_eq!(log["type"], "job.log");
    assert_eq!(log["id"], own_id);
    assert_secret_free(&log);
}

#[tokio::test]
async fn owner_stream_sees_all_job_and_changed_events() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let router = api::app_with_events(app_state(dir.path()), web_dir(), hub.clone());
    let mut frames = open_stream(&router, None).await;

    let job_id = post_job(&router, "bob").await;
    let job = data_frame(&mut frames).await;
    assert_eq!(job["type"], "job");
    assert_eq!(job["job"]["id"], job_id);
    assert_eq!(job["job"]["params"]["model_answer"], SECRET);

    hub.publish(json!({"type": "job.log", "id": job_id, "entry": {"text": "ok"}}));
    let log = data_frame(&mut frames).await;
    assert_eq!(log["type"], "job.log");
    assert_eq!(log["id"], job_id);

    hub.publish(json!({"type": "changed", "course": "C", "what": "course"}));
    assert_eq!(data_frame(&mut frames).await["what"], "course");
}

#[tokio::test]
async fn revoked_device_stream_closes_on_tick() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let router = api::app_with_events(app_state(dir.path()), web_dir(), hub.clone());
    let (cookie, id) = pair(&router, "study", "").await;
    let mut frames = open_stream(&router, Some(&cookie)).await;

    let (status, bytes, _) = request(
        &router,
        "DELETE",
        &format!("/api/remote/devices/{id}"),
        &[],
        "",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );

    hub.ping();
    assert!(
        frames.next().await.is_none(),
        "revoked device stream should end on tick"
    );
}
