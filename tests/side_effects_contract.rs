use carrel_rs::api;
mod support;

use axum::{Router, http::StatusCode};
use carrel_rs::api::{
    event_hub::EventHub,
    jobs::{InProcessExecutor, JobExecutor, JobStore},
};
use carrel_rs::app::AppState;
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc};
use support::*;

const SUBMIT_BODY: &str =
    r#"{"items":[{"n":1,"answer":{"choice":1}},{"n":2,"answer":{"choice":1}}]}"#;

fn json(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}

fn router_with(state: AppState, hub: Arc<EventHub>, store: JobStore) -> Router {
    let web_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel")
        .join("web")
        .join("dist");
    let executor: Arc<dyn JobExecutor> = Arc::new(InProcessExecutor {
        store: store.clone(),
        events: hub.clone(),
    });
    api::app_with_job_parts(state, web_dir, hub, store, executor)
}

fn published(rx: &mut tokio::sync::broadcast::Receiver<String>) -> Vec<Value> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        out.push(serde_json::from_str(&raw).unwrap());
    }
    out
}

fn changed(rx: &mut tokio::sync::broadcast::Receiver<String>) -> Vec<Value> {
    published(rx)
        .into_iter()
        .filter(|event| event["type"] == "changed")
        .collect()
}

fn progress_file(root: &std::path::Path) -> Value {
    let path = root.join("C/study/lessons/0001-a/progress.json");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

async fn new_attempt(router: &Router) -> String {
    let (status, body, _) = request(
        router,
        "POST",
        "/api/courses/C/exam/attempts",
        &[("Content-Type", "application/json")],
        r#"{"count":2,"lang":"both"}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    json(&body)["id"].as_str().unwrap().to_owned()
}

async fn submit(router: &Router, aid: &str) {
    let uri = format!("/api/courses/C/exam/attempts/{aid}/submit");
    let (status, body, _) = request(
        router,
        "POST",
        &uri,
        &[("Content-Type", "application/json")],
        SUBMIT_BODY,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json(&body)["status"], "submitted");
}

async fn listed_jobs(router: &Router) -> Vec<Value> {
    let (status, body, _) = request(router, "GET", "/api/jobs", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    serde_json::from_slice(&body).unwrap()
}

#[tokio::test]
async fn first_lesson_open_creates_progress_and_event() {
    let (dir, root) = build_library();
    let hub = Arc::new(EventHub::default());
    let mut rx = hub.subscribe();
    let router = router_with(app_state(dir.path()), hub, JobStore::default());

    let (status, body, _) = request(&router, "GET", "/api/courses/C/lessons/0001-a", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let detail = json(&body);
    assert_eq!(detail["status"], "reading");
    assert_eq!(detail["progress"]["status"], "reading");
    assert!(detail["progress"]["opened"].is_string());
    assert_eq!(detail["progress"]["quiz"], json!({}));

    let saved = progress_file(&root);
    assert_eq!(saved["status"], "reading");
    assert_eq!(saved["opened"], detail["progress"]["opened"]);

    let events = changed(&mut rx);
    assert_eq!(
        events.len(),
        1,
        "one changed event on first open: {events:?}"
    );
    assert_eq!(events[0]["what"], "lesson");
    assert_eq!(events[0]["id"], "0001-a");
    assert_eq!(events[0]["course"], "C");
}

#[tokio::test]
async fn second_lesson_open_does_not_publish_again() {
    let (dir, root) = build_library();
    let hub = Arc::new(EventHub::default());
    let mut rx = hub.subscribe();
    let router = router_with(app_state(dir.path()), hub, JobStore::default());
    let uri = "/api/courses/C/lessons/0001-a";

    let (status, first, _) = request(&router, "GET", uri, &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let opened = progress_file(&root)["opened"].clone();
    let (status, second, _) = request(&router, "GET", uri, &[], "").await;
    assert_eq!(status, StatusCode::OK);

    assert_eq!(json(&first)["progress"], json(&second)["progress"]);
    assert_eq!(progress_file(&root)["opened"], opened);
    let events = changed(&mut rx);
    assert_eq!(events.len(), 1, "no duplicate changed event: {events:?}");
}

#[tokio::test]
async fn submit_publishes_changed_and_enqueues_only_when_auto_grade_is_on() {
    let cfg = tempfile::TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    let set_auto_grade = |enabled: bool| {
        std::fs::write(
            cfg.path().join("config.json"),
            json!({"settings": {"auto_grade": enabled}}).to_string(),
        )
        .unwrap();
    };
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let mut rx = hub.subscribe();
    let store = JobStore::default();
    let router = router_with(app_state(dir.path()), hub, store);

    set_auto_grade(false);
    let first = new_attempt(&router).await;
    submit(&router, &first).await;
    let events = changed(&mut rx);
    assert_eq!(events.len(), 1, "submit publishes changed: {events:?}");
    assert_eq!(events[0]["what"], "exam");
    assert!(
        listed_jobs(&router).await.is_empty(),
        "auto_grade off: no job"
    );

    set_auto_grade(true);
    let second = new_attempt(&router).await;
    submit(&router, &second).await;
    let events = changed(&mut rx);
    assert_eq!(
        events.len(),
        1,
        "second submit publishes changed: {events:?}"
    );
    let jobs = listed_jobs(&router).await;
    assert_eq!(jobs.len(), 1, "exactly one grade job: {jobs:?}");
    assert_eq!(jobs[0]["type"], "exam.grade");
    assert_eq!(jobs[0]["course"], "C");
    assert_eq!(jobs[0]["params"]["attempt"], second);
    assert_eq!(jobs[0]["status"], "queued");
    assert!(
        jobs[0]["params"].get("answer").is_none(),
        "no raw answers in jobs"
    );
}

#[tokio::test]
async fn pure_mcq_submit_grades_immediately_without_enqueueing_exam_grade_job() {
    let cfg = tempfile::TempDir::new().unwrap();
    let _env = AsyncConfigEnv::set(cfg.path()).await;
    std::fs::write(
        cfg.path().join("config.json"),
        json!({"settings": {"auto_grade": true}}).to_string(),
    )
    .unwrap();
    let (dir, root) = build_library();
    std::fs::write(
        root.join("C/study/exam/bank.json"),
        r#"{"course":"C","version":1,"topics":[{"id":"m1","title":"M1"}],"concepts":[
            {"id":"c1","topic":"m1","title":"C1","sources":[],"variants":[
                {"id":"c1.a","format":"mcq","prompt":"P","options":["A","B"],"key":1,"choice_points":1}]}]}"#,
    )
    .unwrap();
    let hub = Arc::new(EventHub::default());
    let mut rx = hub.subscribe();
    let store = JobStore::default();
    let router = router_with(app_state(dir.path()), hub, store);

    let aid = new_attempt(&router).await;
    let (_, att_body, _) = request(
        &router,
        "GET",
        &format!("/api/courses/C/exam/attempts/{aid}"),
        &[],
        "",
    )
    .await;
    let att = json(&att_body);
    let correct_choice = att["items"][0]["q"]["options"]
        .as_array()
        .expect("mcq options")
        .iter()
        .position(|opt| opt == "B")
        .expect("option 'B' present");
    let uri = format!("/api/courses/C/exam/attempts/{aid}/submit");
    let (status, body, _) = request(
        &router,
        "POST",
        &uri,
        &[("Content-Type", "application/json")],
        &format!(
            r#"{{"items":[{{"n":1,"answer":{{"choice":{correct_choice},"confidence":"sure"}}}}]}}"#
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let submitted = json(&body);
    assert_eq!(submitted["status"], "graded");
    assert_eq!(submitted["score"]["pts"], 1.0);
    assert_eq!(submitted["score"]["pending_items"], 0);
    assert_eq!(changed(&mut rx).len(), 1);
    assert!(
        listed_jobs(&router).await.is_empty(),
        "pure MCQ submit must not enqueue an exam.grade job"
    );
}
