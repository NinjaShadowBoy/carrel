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
use api::jobs::{InProcessExecutor, Job, JobStore};
use axum::{
    Router,
    body::{Body, BodyDataStream},
    http::{Request, StatusCode, header},
    middleware::{self, Next},
    response::Response,
};
use std::{net::SocketAddr, path::PathBuf, sync::Arc};
use support::*;
use tokio_stream::StreamExt;
use tower::ServiceExt;

const JSON: &[(&str, &str)] = &[("Content-Type", "application/json")];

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

fn peer(ip: &str) -> SocketAddr {
    format!("{ip}:51000").parse().unwrap()
}

/// The listener gate inserts this in production; the direct test router must
/// do the same so ConnectInfo and forwarded headers drive the trust decision.
async fn inject_trust(mut request: axum::extract::Request, next: Next) -> Response {
    let trust = api::listener::RequestTrust::from_request(&request);
    request.extensions_mut().insert(trust);
    next.run(request).await
}

fn router_with_trust(state: AppState, remote: Arc<api::remote_domain::RemoteState>) -> Router {
    let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel")
        .join("web")
        .join("dist");
    api::app_with_shared(state, web_dir, Arc::new(EventHub::default()), remote)
        .layer(middleware::from_fn(inject_trust))
}

fn router_with_store(state: AppState, store: JobStore) -> Router {
    let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel")
        .join("web")
        .join("dist");
    api::app_with_job_parts(
        state,
        web_dir,
        Arc::new(EventHub::default()),
        store.clone(),
        Arc::new(InProcessExecutor {
            store,
            events: Arc::new(EventHub::default()),
        }),
    )
}

fn seeded_job(id: &str, course: &str, created: &str) -> Job {
    Job {
        id: id.to_owned(),
        kind: "lesson.create".to_owned(),
        course: course.to_owned(),
        params: serde_json::Map::new(),
        title: id.to_owned(),
        status: "queued".to_owned(),
        created: created.to_owned(),
        started: None,
        finished: None,
        provider: String::new(),
        model: String::new(),
        tier: None,
        effort: None,
        after: None,
        result: None,
        error: None,
        log: None,
        usage: None,
        usage_by_provider: None,
        usage_by_model: None,
    }
}

async fn open_events(router: &Router) -> axum::response::Response {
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

fn event_from_frame(frame: &str) -> serde_json::Value {
    assert!(!frame.contains("event:"), "unexpected event line: {frame}");
    let json = frame
        .strip_prefix("data: ")
        .and_then(|rest| rest.strip_suffix("\n\n"))
        .unwrap_or_else(|| panic!("bad SSE frame: {frame:?}"));
    serde_json::from_str(json).unwrap()
}

#[tokio::test]
async fn jobs_empty_on_fresh_library() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let (status, body, _) = request(&router, "GET", "/api/jobs", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"[]");
}

#[tokio::test]
async fn post_job_queues_and_lists() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let payload = r#"{"type":"lesson.create","course":"C","params":{"lesson":"0001-a"}}"#;
    let (status, body, _) = request(&router, "POST", "/api/jobs", JSON, payload).await;
    assert_eq!(status, StatusCode::OK);
    let job = value(&body);
    let id = job["id"].as_str().expect("job needs an id");
    assert!(id.starts_with("j-"), "unexpected job id: {id}");
    assert_eq!(job["status"], "queued");
    assert_eq!(job["type"], "lesson.create");
    assert_eq!(job["course"], "C");
    assert_eq!(job["params"]["lesson"], "0001-a");
    assert_eq!(job["title"], "Writing lesson: 0001-a");
    assert!(job["created"].as_str().is_some_and(|s| s.contains('T')));
    assert!(job.get("log").is_none(), "list snapshot must not carry log");
    assert!(job.get("error").is_none(), "no secret or error payload");

    let (status, body, _) = request(&router, "GET", "/api/jobs", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let jobs = value(&body);
    assert_eq!(jobs.as_array().map(Vec::len), Some(1));
    assert_eq!(jobs[0]["id"], id);

    let uri = format!("/api/jobs/{id}");
    let (status, body, _) = request(&router, "GET", &uri, &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let detail = value(&body);
    assert_eq!(detail["id"], id);
    assert!(
        detail.get("log").is_none(),
        "empty log is omitted in detail"
    );
}

#[tokio::test]
async fn job_list_filters_by_course() {
    let (dir, _) = build_library();
    let store = JobStore::default();
    store.insert(seeded_job("j-c", "C", "2026-11-23T10:00:00Z"));
    store.insert(seeded_job("j-d", "D", "2026-11-23T11:00:00Z"));
    let router = router_with_store(app_state(dir.path()), store);

    let (status, body, _) = request(&router, "GET", "/api/jobs?course=C", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let jobs = value(&body);
    assert_eq!(jobs.as_array().map(Vec::len), Some(1));
    assert_eq!(jobs[0]["id"], "j-c");
    assert_eq!(jobs[0]["course"], "C");

    let (status, body, _) = request(&router, "GET", "/api/jobs?course=D", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let jobs = value(&body);
    assert_eq!(jobs.as_array().map(Vec::len), Some(1));
    assert_eq!(jobs[0]["id"], "j-d");

    let (status, body, _) = request(&router, "GET", "/api/jobs", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body).as_array().map(Vec::len), Some(2));
}

#[tokio::test]
async fn post_job_invalid_input_400() {
    let cases = [
        (
            r#"{"type":"nope","course":"C","params":{}}"#,
            "unknown type",
        ),
        (
            r#"{"type":"lesson.create","course":"NOPE","params":{}}"#,
            "unknown course",
        ),
        (r#"{"type":"lesson.create","course":"C""#, "malformed JSON"),
        (
            r#"{"type":"lesson.translate","course":"C","params":{"lesson":"0001-a","to":"de"}}"#,
            "bad target language",
        ),
    ];
    for (payload, label) in cases {
        let (dir, _) = build_library();
        let router = router(app_state(dir.path()));
        let (status, _, _) = request(&router, "POST", "/api/jobs", JSON, payload).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "case: {label}");
    }
}

#[tokio::test]
async fn post_job_exam_grade_over_guest_cap_is_bad_request() {
    let config = tempfile::tempdir().unwrap();
    std::fs::write(
        config.path().join("config.json"),
        r#"{"settings":{"guest_daily_ai":1}}"#,
    )
    .unwrap();
    let _config_env = ConfigEnv::set(config.path()).await;

    let (dir, _) = build_library();
    let store = JobStore::default();
    let mut seed = seeded_job("j-seed", "C", &api::jobs::now_iso());
    seed.params
        .insert("learner".to_owned(), serde_json::json!("alice"));
    store.insert(seed);
    let router = router_with_store(app_state(dir.path()), store);

    let payload =
        r#"{"type":"exam.grade","course":"C","params":{"attempt":"att-1","learner":"alice"}}"#;
    let (status, body, _) = request(&router, "POST", "/api/jobs", JSON, payload).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        value(&body)["error"],
        "today's AI questions for guests are used up; they come back tomorrow"
    );

    let (status, body, _) = request(&router, "GET", "/api/jobs", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body).as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn resume_job_over_guest_cap_is_bad_request() {
    let config = tempfile::tempdir().unwrap();
    std::fs::write(
        config.path().join("config.json"),
        r#"{"settings":{"guest_daily_ai":1}}"#,
    )
    .unwrap();
    let _config_env = ConfigEnv::set(config.path()).await;

    let (dir, _) = build_library();
    let store = JobStore::default();
    let mut failed = seeded_job("j-failed", "C", &api::jobs::now_iso());
    failed.kind = "exam.grade".to_owned();
    failed.status = "failed".to_owned();
    failed
        .params
        .insert("learner".to_owned(), serde_json::json!("alice"));
    store.insert(failed);
    let router = router_with_store(app_state(dir.path()), store);

    let (status, body, _) = request(&router, "POST", "/api/jobs/j-failed/resume", JSON, "{}").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        value(&body)["error"],
        "today's AI questions for guests are used up; they come back tomorrow"
    );
}

#[tokio::test]
async fn cancel_job_keeps_record_and_unknown_id_404() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let payload = r#"{"type":"lesson.create","course":"C","params":{}}"#;
    let (_, body, _) = request(&router, "POST", "/api/jobs", JSON, payload).await;
    let id = value(&body)["id"].as_str().unwrap().to_owned();

    // Go's cancel takes no body, but the client still sends Content-Type: application/json.
    let uri = format!("/api/jobs/{id}/cancel");
    let (status, body, _) = request(&router, "POST", &uri, JSON, "").await;
    assert_eq!(status, StatusCode::OK);
    let cancelled = value(&body);
    assert_eq!(cancelled["status"], "cancelled");
    assert_eq!(cancelled["error"], "cancelled");
    assert!(
        cancelled["finished"]
            .as_str()
            .is_some_and(|s| s.contains('T'))
    );

    let (status, body, _) = request(&router, "GET", "/api/jobs", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body).as_array().map(Vec::len), Some(1));

    let (status, _, _) = request(&router, "POST", "/api/jobs/nope/cancel", JSON, "").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn resume_job_creates_successor() {
    let (dir, _) = build_library();
    let router = router(app_state(dir.path()));
    let payload = r#"{"type":"lesson.create","course":"C","params":{}}"#;
    let (_, body, _) = request(&router, "POST", "/api/jobs", JSON, payload).await;
    let id = value(&body)["id"].as_str().unwrap().to_owned();

    let (status, _, _) = request(
        &router,
        "POST",
        &format!("/api/jobs/{id}/resume"),
        JSON,
        "{}",
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "a queued job cannot be resumed"
    );

    let (_, _, _) = request(&router, "POST", &format!("/api/jobs/{id}/cancel"), JSON, "").await;
    let (status, body, _) = request(
        &router,
        "POST",
        &format!("/api/jobs/{id}/resume"),
        JSON,
        r#"{"provider":"claude","model":"sonnet"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let resumed = value(&body);
    assert_ne!(resumed["id"], id);
    assert_eq!(resumed["status"], "queued");
    assert_eq!(resumed["params"]["resume_of"], id);
    assert_eq!(resumed["provider"], "claude");

    let (status, _, _) = request(&router, "POST", "/api/jobs/nope/resume", JSON, "{}").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn post_job_publishes_job_event() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let router = router_with_events(app_state(dir.path()), hub.clone());
    let response = open_events(&router).await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut stream = response.into_body().into_data_stream();
    assert_eq!(next_frame(&mut stream).await, ": connected\n\n");

    let payload = r#"{"type":"lesson.create","course":"C","params":{"lesson":"0001-a"}}"#;
    let (status, body, _) = request(&router, "POST", "/api/jobs", JSON, payload).await;
    assert_eq!(status, StatusCode::OK);
    let job = value(&body);

    let event = event_from_frame(&next_frame(&mut stream).await);
    assert_eq!(event, serde_json::json!({ "type": "job", "job": job }));
    hub.publish(serde_json::json!({ "type": "changed", "what": "sentinel" }));
    assert_eq!(
        event_from_frame(&next_frame(&mut stream).await),
        serde_json::json!({ "type": "changed", "what": "sentinel" }),
        "no extra job frame may hide behind the enqueue frame"
    );
}

#[tokio::test]
async fn cancel_publishes_job_event() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let router = router_with_events(app_state(dir.path()), hub.clone());
    let response = open_events(&router).await;
    let mut stream = response.into_body().into_data_stream();
    assert_eq!(next_frame(&mut stream).await, ": connected\n\n");

    let payload = r#"{"type":"lesson.create","course":"C","params":{}}"#;
    let (_, body, _) = request(&router, "POST", "/api/jobs", JSON, payload).await;
    let id = value(&body)["id"].as_str().unwrap().to_owned();
    let queued = event_from_frame(&next_frame(&mut stream).await);
    assert_eq!(queued["type"], "job");
    assert_eq!(queued["job"]["id"], id);

    let (status, body, _) =
        request(&router, "POST", &format!("/api/jobs/{id}/cancel"), JSON, "").await;
    assert_eq!(status, StatusCode::OK);
    let cancelled = value(&body);

    let event = event_from_frame(&next_frame(&mut stream).await);
    assert_eq!(
        event,
        serde_json::json!({ "type": "job", "job": cancelled })
    );
    assert_eq!(event["job"]["status"], "cancelled");
    hub.publish(serde_json::json!({ "type": "changed", "what": "sentinel" }));
    assert_eq!(
        event_from_frame(&next_frame(&mut stream).await),
        serde_json::json!({ "type": "changed", "what": "sentinel" }),
        "no extra job frame may hide behind the cancel frame"
    );
}

#[tokio::test]
async fn resume_publishes_job_event() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let router = router_with_events(app_state(dir.path()), hub.clone());
    let response = open_events(&router).await;
    let mut stream = response.into_body().into_data_stream();
    assert_eq!(next_frame(&mut stream).await, ": connected\n\n");

    let payload = r#"{"type":"lesson.create","course":"C","params":{}}"#;
    let (_, body, _) = request(&router, "POST", "/api/jobs", JSON, payload).await;
    let id = value(&body)["id"].as_str().unwrap().to_owned();
    assert_eq!(
        event_from_frame(&next_frame(&mut stream).await)["type"],
        "job"
    );

    let (_, _, _) = request(&router, "POST", &format!("/api/jobs/{id}/cancel"), JSON, "").await;
    assert_eq!(
        event_from_frame(&next_frame(&mut stream).await)["job"]["status"],
        "cancelled"
    );

    let (status, body, _) = request(
        &router,
        "POST",
        &format!("/api/jobs/{id}/resume"),
        JSON,
        r#"{"provider":"claude","model":"sonnet"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let resumed = value(&body);

    let event = event_from_frame(&next_frame(&mut stream).await);
    assert_eq!(event, serde_json::json!({ "type": "job", "job": resumed }));
    assert_eq!(event["job"]["params"]["resume_of"], id);
    hub.publish(serde_json::json!({ "type": "changed", "what": "sentinel" }));
    assert_eq!(
        event_from_frame(&next_frame(&mut stream).await),
        serde_json::json!({ "type": "changed", "what": "sentinel" }),
        "no extra job frame may hide behind the resume frame"
    );
}

#[tokio::test]
async fn trusted_forwarded_ip_refreshes_guest_last_ip_after_job_post() {
    let (dir, _) = build_library();
    let remote = Arc::new(api::remote_domain::RemoteState::default());
    let router = router_with_trust(app_state(dir.path()), remote.clone());

    remote
        .set_runtime(api::remote_domain::RuntimeUpdate {
            enabled: Some(true),
            ..Default::default()
        })
        .unwrap();
    remote.set_codes(["guestcode"]);
    remote.new_invite("guest", "alice").unwrap();
    let (device, cookie) = remote
        .pair(
            "guestcode",
            "Phone",
            "test-agent",
            "100.64.0.1",
            Some("guest"),
        )
        .unwrap();
    let cookie_header = format!("{}={}", api::remote_routes::DEVICE_COOKIE, cookie);
    let last_ip = || {
        remote
            .status()
            .devices
            .iter()
            .find(|item| item.id == device.id)
            .and_then(|item| item.last_ip.clone())
    };

    let payload =
        r#"{"type":"lesson.create","course":"C","params":{"lesson":"0001-a","learner":"alice"}}"#;
    let (status, _, _) = request_from(
        peer("127.0.0.1"),
        &router,
        "POST",
        "/api/jobs",
        &[
            ("Content-Type", "application/json"),
            ("Cookie", cookie_header.as_str()),
            ("x-forwarded-for", "198.51.100.2"),
        ],
        payload,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body, _) = request_from(
        peer("127.0.0.1"),
        &router,
        "GET",
        "/api/jobs",
        &[
            ("Cookie", cookie_header.as_str()),
            ("x-forwarded-for", "198.51.100.2"),
        ],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value(&body).as_array().map(Vec::len), Some(1));
    assert_eq!(last_ip().as_deref(), Some("198.51.100.2"));

    // A LAN peer cannot borrow the forwarded address; its own IP is recorded.
    let (status, _, _) = request_from(
        peer("192.168.1.20"),
        &router,
        "GET",
        "/api/jobs",
        &[
            ("Cookie", cookie_header.as_str()),
            ("x-forwarded-for", "203.0.113.9"),
        ],
        "",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(last_ip().as_deref(), Some("192.168.1.20"));
}
