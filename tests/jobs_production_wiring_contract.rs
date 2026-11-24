// Production wiring: one shared store/hub/remote/runtime, offline provider only.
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
use api::jobexec_domain::{
    JobRuntime, OFFLINE_SUMMARY, OfflineProvider, ProviderCli, ProviderReply, ProviderRequest,
};
use api::jobs::{JobExecutor, JobStore};
use app::AppState;
use axum::{Router, http::StatusCode};
use serde_json::Value;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};
use support::{app_state, build_library, request};
use tokio::sync::broadcast::Receiver;

const JSON: &[(&str, &str)] = &[("Content-Type", "application/json")];

// Only the offline tutor test swaps CARREL_CONFIG_DIR; the other tests in this
// binary never read it. The guard serialises the guarded writers.
static ENV_LOCK: Mutex<()> = Mutex::new(());

struct ConfigEnv {
    _guard: MutexGuard<'static, ()>,
    previous: Option<OsString>,
}

impl ConfigEnv {
    fn set(path: &Path) -> Self {
        let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let previous = std::env::var_os("CARREL_CONFIG_DIR");
        // SAFETY: the lock above serialises every writer in this test binary.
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

fn value(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}

fn web_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("_carrel")
        .join("web")
        .join("dist")
}

fn seed_thread_and_config(dir: &Path, cfg: &Path) {
    std::fs::write(
        dir.join("C/study/lessons/0001-a/threads.json"),
        r#"{"threads":[{"id":"t-test","kind":"ask","lang":"en","anchor":null,"status":"pending",
        "messages":[{"role":"learner","text":"Why?","at":"2026-11-24T10:00:00Z"}],
        "created":"2026-11-24T10:00:00Z"}]}"#,
    )
    .unwrap();
    std::fs::write(
        cfg.join("config.json"),
        r#"{"settings":{"provider":"codex"}}"#,
    )
    .unwrap();
}

/// Same composition as `main`'s Serve arm, with an injected provider seam.
fn production_router(
    state: AppState,
    provider: Arc<dyn ProviderCli>,
) -> (Router, Arc<EventHub>, JobStore) {
    let events = Arc::new(EventHub::default());
    let store = JobStore::default();
    let executor: Arc<dyn JobExecutor> = Arc::new(JobRuntime::new(
        state.clone(),
        store.clone(),
        events.clone(),
        provider,
    ));
    let remote = Arc::new(api::remote_domain::RemoteState::default());
    let router = api::app_with_shared_parts(
        state,
        web_dir(),
        events.clone(),
        store.clone(),
        executor,
        remote,
    );
    (router, events, store)
}

/// Every file and its bytes: catches creations, deletions and edits alike.
fn snapshot(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let rel = path
                .strip_prefix(base)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                out.push((rel, std::fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}

fn events(rx: &mut Receiver<String>) -> Vec<Value> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        out.push(value(raw.as_bytes()));
    }
    out
}

fn event_types(emitted: &[Value]) -> Vec<&str> {
    emitted
        .iter()
        .map(|event| event["type"].as_str().unwrap_or(""))
        .collect()
}

fn job_statuses(emitted: &[Value]) -> Vec<&str> {
    emitted
        .iter()
        .filter(|event| event["type"] == "job")
        .map(|event| event["job"]["status"].as_str().unwrap_or(""))
        .collect()
}

fn assert_job_frames(emitted: &[Value], final_status: &str) {
    assert_eq!(event_types(emitted), ["job", "job", "job.log", "job"]);
    assert_eq!(job_statuses(emitted), ["queued", "running", final_status]);
    for event in emitted.iter().filter(|event| event["type"] == "job") {
        assert!(event["job"].get("log").is_none(), "job frames omit the log");
    }
}

fn assert_rfc3339(label: &str, text: &str) {
    let date_time = text
        .strip_suffix('Z')
        .unwrap_or_else(|| panic!("{label} is not UTC: {text}"));
    let (date, time) = date_time
        .split_once('T')
        .unwrap_or_else(|| panic!("{label} has no T: {text}"));
    assert_eq!(date.len(), 10, "{label}: {text}");
    assert_eq!(time.len(), 8, "{label}: {text}");
    assert!(
        date.as_bytes()[4] == b'-' && date.as_bytes()[7] == b'-',
        "{label}: {text}"
    );
    assert!(
        time.as_bytes()[2] == b':' && time.as_bytes()[5] == b':',
        "{label}: {text}"
    );
    assert!(
        date.bytes()
            .enumerate()
            .all(|(i, byte)| i == 4 || i == 7 || byte.is_ascii_digit()),
        "{label}: {text}"
    );
    assert!(
        time.bytes()
            .enumerate()
            .all(|(i, byte)| i == 2 || i == 5 || byte.is_ascii_digit()),
        "{label}: {text}"
    );
}

#[tokio::test]
async fn production_bank_build_completes_offline_without_library_writes() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let before = snapshot(dir.path());
    let (router, hub, store) = production_router(state, Arc::new(OfflineProvider));
    let mut rx = hub.subscribe();

    let (status, body, _) = request(
        &router,
        "POST",
        "/api/jobs",
        JSON,
        r#"{"type":"bank.build","course":"C","params":{}}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let job = value(&body);
    assert_eq!(job["type"], "bank.build");
    assert_eq!(job["status"], "done");
    assert_eq!(job["result"]["summary"], OFFLINE_SUMMARY);
    assert_eq!(job["result"]["changed"], serde_json::json!([]));
    assert_eq!(job["usage"]["input_tokens"], 0);
    assert_eq!(job["usage"]["output_tokens"], 0);
    assert_eq!(
        job["usage"].as_object().map(|usage| usage.len()),
        Some(2),
        "offline provider must not report optional usage"
    );
    assert_rfc3339("created", job["created"].as_str().unwrap());
    assert_rfc3339("started", job["started"].as_str().unwrap());
    assert_rfc3339("finished", job["finished"].as_str().unwrap());

    let log = job["log"].as_array().unwrap();
    assert_eq!(log.len(), 1, "exactly one info log");
    assert_eq!(log[0]["kind"], "info");
    assert_eq!(log[0]["text"], OFFLINE_SUMMARY);
    assert_rfc3339("log time", log[0]["t"].as_str().unwrap());

    let id = job["id"].as_str().unwrap();
    let stored = store.get(id).unwrap();
    assert_eq!(stored.status, "done");
    assert_eq!(stored.usage.as_ref().unwrap().input_tokens, 0);

    let emitted = events(&mut rx);
    assert_job_frames(&emitted, "done");
    let logs: Vec<&Value> = emitted.iter().filter(|e| e["type"] == "job.log").collect();
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0]["entry"]["kind"], "info");
    assert_eq!(logs[0]["entry"]["text"], OFFLINE_SUMMARY);

    assert_eq!(snapshot(dir.path()), before, "library must stay untouched");
}

#[tokio::test]
async fn production_tool_install_fails_with_error_log_and_no_writes() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let before = snapshot(dir.path());
    let (router, hub, store) = production_router(state, Arc::new(OfflineProvider));
    let mut rx = hub.subscribe();

    let (status, body, _) =
        request(&router, "POST", "/api/tools/plantuml/install", JSON, "{}").await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let job = value(&body);
    let expected = "unsupported job type \"tools.plantuml\"";
    assert_eq!(job["type"], "tools.plantuml");
    assert_eq!(job["status"], "failed");
    assert_eq!(job["error"], expected);
    assert!(job["result"].is_null());
    assert_rfc3339("finished", job["finished"].as_str().unwrap());
    let log = job["log"].as_array().unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0]["kind"], "error");
    assert_eq!(log[0]["text"], expected);

    let id = job["id"].as_str().unwrap();
    assert_eq!(store.get(id).unwrap().status, "failed");

    let emitted = events(&mut rx);
    assert_job_frames(&emitted, "failed");
    let error_log = emitted
        .iter()
        .find(|event| event["type"] == "job.log" && event["entry"]["kind"] == "error")
        .unwrap();
    assert_eq!(error_log["entry"]["text"], expected);

    assert_eq!(snapshot(dir.path()), before, "library must stay untouched");
}

struct PanicProvider;

impl ProviderCli for PanicProvider {
    fn run(&self, _request: ProviderRequest) -> Result<ProviderReply, String> {
        panic!("provider exploded")
    }
}

#[tokio::test]
async fn panicking_provider_fails_job_instead_of_leaving_it_running() {
    let (dir, _) = build_library();
    let state = app_state(dir.path());
    let (router, hub, store) = production_router(state, Arc::new(PanicProvider));
    let mut rx = hub.subscribe();

    let (status, body, _) = request(
        &router,
        "POST",
        "/api/jobs",
        JSON,
        r#"{"type":"bank.build","course":"C","params":{}}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let job = value(&body);
    assert_eq!(job["status"], "failed");
    assert_eq!(job["error"], "job panicked");
    assert_rfc3339("finished", job["finished"].as_str().unwrap());

    let id = job["id"].as_str().unwrap();
    let stored = store.get(id).unwrap();
    assert_eq!(stored.status, "failed");
    assert_eq!(stored.error.as_deref(), Some("job panicked"));

    let emitted = events(&mut rx);
    assert_job_frames(&emitted, "failed");
    assert!(
        emitted.iter().any(|event| {
            event["type"] == "job.log" && event["entry"]["text"] == "job panicked"
        })
    );
}

#[tokio::test]
async fn production_thread_answer_writes_thread_and_local_session_offline() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    let (dir, _) = build_library();
    seed_thread_and_config(dir.path(), cfg.path());
    let state = app_state(dir.path());
    let (router, hub, store) = production_router(state, Arc::new(OfflineProvider));
    let mut rx = hub.subscribe();

    let (status, body, _) = request(
        &router,
        "POST",
        "/api/jobs",
        JSON,
        r#"{"type":"thread.answer","course":"C","params":{"lesson":"0001-a","thread":"t-test"}}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let job = value(&body);
    assert_eq!(job["status"], "done");
    assert_eq!(job["result"]["summary"], OFFLINE_SUMMARY);
    let id = job["id"].as_str().unwrap();
    assert_eq!(store.get(id).unwrap().status, "done");

    let threads =
        value(&std::fs::read(dir.path().join("C/study/lessons/0001-a/threads.json")).unwrap());
    let thread = &threads["threads"][0];
    assert_eq!(thread["status"], "answered");
    let messages = thread["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1]["role"], "tutor");
    assert_eq!(messages[1]["text"], OFFLINE_SUMMARY);
    assert_eq!(messages[1]["job"], id);

    let sessions = value(&std::fs::read(cfg.path().join("tutor-sessions.json")).unwrap());
    let key = library::tutor::key(&dir.path().canonicalize().unwrap().join("C"), "0001-a", "");
    let session = &sessions[key.as_str()];
    assert_eq!(session["provider"], "codex");
    assert_eq!(
        session["stamp"].as_str().unwrap(),
        library::tutor::lesson_stamp(&dir.path().join("C/study/lessons/0001-a"))
    );
    assert_eq!(session["turns"], 1);

    let emitted = events(&mut rx);
    let changed: Vec<&Value> = emitted.iter().filter(|e| e["type"] == "changed").collect();
    assert_eq!(
        changed,
        vec![&serde_json::json!({"type":"changed","course":"C","what":"threads","id":"0001-a"})]
    );
}

#[tokio::test]
async fn production_guest_thread_answer_stays_in_guest_files_and_session() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    let (dir, _) = build_library();
    seed_thread_and_config(dir.path(), cfg.path());
    let guest_dir = cfg.path().join("guests/alice/C/lessons/0001-a");
    std::fs::create_dir_all(&guest_dir).unwrap();
    std::fs::write(
        guest_dir.join("threads.json"),
        r#"{"threads":[{"id":"t-test","kind":"ask","lang":"en","anchor":null,"status":"pending",
        "messages":[{"role":"learner","text":"Why?","at":"2026-11-24T10:00:00Z"}],
        "created":"2026-11-24T10:00:00Z"}]}"#,
    )
    .unwrap();
    let owner_session = model::TutorSession {
        provider: "codex".into(),
        id: "owner-session".into(),
        stamp: "old".into(),
        turns: 3,
        started: "2026-11-24T10:00:00Z".into(),
        updated: "2026-11-24T10:05:00Z".into(),
    };
    let course_dir = dir.path().canonicalize().unwrap().join("C");
    let owner_key = library::tutor::key(&course_dir, "0001-a", "");
    library::tutor::put(&owner_key, &owner_session).unwrap();

    let state = app_state(dir.path());
    let (router, _, store) = production_router(state, Arc::new(OfflineProvider));

    let (status, body, _) = request(
        &router,
        "POST",
        "/api/jobs",
        JSON,
        r#"{"type":"thread.answer","course":"C","params":{"lesson":"0001-a","thread":"t-test","learner":"alice"}}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let job = value(&body);
    assert_eq!(job["status"], "done");
    assert_eq!(job["result"]["summary"], OFFLINE_SUMMARY);
    assert_eq!(
        store.get(job["id"].as_str().unwrap()).unwrap().status,
        "done"
    );

    let guest_threads = value(&std::fs::read(guest_dir.join("threads.json")).unwrap());
    assert_eq!(guest_threads["threads"][0]["status"], "answered");
    assert_eq!(
        guest_threads["threads"][0]["messages"][1]["text"],
        OFFLINE_SUMMARY
    );
    let owner_threads =
        value(&std::fs::read(dir.path().join("C/study/lessons/0001-a/threads.json")).unwrap());
    assert_eq!(owner_threads["threads"][0]["status"], "pending");
    assert_eq!(
        owner_threads["threads"][0]["messages"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let sessions = value(&std::fs::read(cfg.path().join("tutor-sessions.json")).unwrap());
    let guest_key = format!("{owner_key}|alice");
    assert_eq!(sessions[guest_key.as_str()]["provider"], "codex");
    assert_eq!(sessions[guest_key.as_str()]["turns"], 1);
    assert_eq!(
        sessions[owner_key.as_str()],
        serde_json::to_value(&owner_session).unwrap()
    );
}
