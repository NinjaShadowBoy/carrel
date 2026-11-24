// Offline contract for provider-backed job execution. Source modules are
// included by #[path] like the other API contract tests.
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
    JobRuntime, ProviderCli, ProviderLog, ProviderReply, ProviderRequest, prompt_for,
};
use api::jobs::{Job, JobExecutor, JobStore, JobUsage, changed_parts};
use app::AppState;
use axum::http::StatusCode;
use serde_json::{Map, Value, json};
use std::{
    collections::VecDeque,
    ffi::OsString,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};
use support::{app_state, build_library, request};

const JSON: &[(&str, &str)] = &[("Content-Type", "application/json")];
const KINDS: [&str; 6] = [
    "exam.grade",
    "bank.build",
    "diagram.redraw",
    "text.polish",
    "icon.generate",
    "thread.answer",
];
const THREAD_JOB: &str =
    r#"{"type":"thread.answer","course":"C","params":{"lesson":"0001-a","thread":"t-test"}}"#;

// Only the tutor tests swap CARREL_CONFIG_DIR; other tests in this binary never
// read it, and the guard serialises the writers among themselves.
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

fn write_provider_config(dir: &Path) {
    std::fs::write(
        dir.join("config.json"),
        r#"{"settings":{"provider":"codex"}}"#,
    )
    .unwrap();
}

fn seed_thread(dir: &Path) {
    let path = dir.join("C/study/lessons/0001-a/threads.json");
    std::fs::write(
        path,
        r#"{"threads":[{"id":"t-test","kind":"ask","lang":"en","anchor":null,"status":"pending",
        "messages":[{"role":"learner","text":"Why?","at":"2026-11-24T10:00:00Z"}],
        "created":"2026-11-24T10:00:00Z"}]}"#,
    )
    .unwrap();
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

fn job(kind: &str) -> Job {
    Job {
        id: String::new(),
        kind: kind.to_owned(),
        course: "C".to_owned(),
        params: {
            let mut params = Map::new();
            params.insert("lesson".into(), Value::String("0001-a".into()));
            params.insert("thread".into(), Value::String("t-test".into()));
            params
        },
        title: kind.to_owned(),
        status: String::new(),
        created: String::new(),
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

fn reply(text: &str) -> ProviderReply {
    ProviderReply {
        text: text.to_owned(),
        structured: None,
        logs: Vec::new(),
        usage: JobUsage {
            input_tokens: 12,
            output_tokens: 7,
            ..JobUsage::default()
        },
        changed: Vec::new(),
    }
}

#[derive(Default)]
struct ScriptedProviderCli {
    calls: Mutex<Vec<ProviderRequest>>,
    replies: Mutex<VecDeque<Result<ProviderReply, String>>>,
}

impl ScriptedProviderCli {
    fn with_replies(replies: Vec<Result<ProviderReply, String>>) -> Arc<Self> {
        Arc::new(Self {
            calls: Mutex::new(Vec::new()),
            replies: Mutex::new(replies.into()),
        })
    }

    fn with_reply(result: Result<ProviderReply, String>) -> Arc<Self> {
        Self::with_replies(vec![result])
    }

    fn calls(&self) -> Vec<ProviderRequest> {
        self.calls.lock().unwrap().clone()
    }
}

impl ProviderCli for ScriptedProviderCli {
    fn run(&self, request: ProviderRequest) -> Result<ProviderReply, String> {
        self.calls.lock().unwrap().push(request);
        self.replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Ok(ProviderReply::default()))
    }
}

fn runtime(
    state: AppState,
    store: &JobStore,
    hub: &Arc<EventHub>,
    provider: Arc<dyn ProviderCli>,
) -> JobRuntime {
    JobRuntime::new(state, store.clone(), hub.clone(), provider)
}

fn events(rx: &mut tokio::sync::broadcast::Receiver<String>) -> Vec<Value> {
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

fn assert_log_free_frames(emitted: &[Value]) {
    for event in emitted.iter().filter(|event| event["type"] == "job") {
        assert!(event["job"].get("log").is_none(), "job frames omit the log");
    }
}

#[tokio::test]
async fn scripted_reply_finishes_job_with_result_usage_and_events() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let mut rx = hub.subscribe();
    let store = JobStore::default();
    let mut scripted = reply("built the bank");
    scripted.logs = vec![
        ProviderLog {
            kind: "info".into(),
            text: "reading course files".into(),
        },
        ProviderLog {
            kind: "text".into(),
            text: "drafted 3 questions".into(),
        },
    ];
    let provider = ScriptedProviderCli::with_reply(Ok(scripted));
    let state = app_state(dir.path());
    let router = api::app_with_job_parts(
        state.clone(),
        web_dir(),
        hub.clone(),
        store.clone(),
        Arc::new(runtime(state, &store, &hub, provider.clone())),
    );

    let (status, body, _) = request(
        &router,
        "POST",
        "/api/jobs",
        JSON,
        r#"{"type":"bank.build","course":"C","params":{}}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let response = value(&body);
    assert_eq!(response["status"], "done");
    assert_eq!(response["result"]["summary"], "built the bank");
    assert_eq!(response["usage"]["input_tokens"], 12);
    assert_eq!(response["usage"]["output_tokens"], 7);
    let id = response["id"].as_str().unwrap();

    // GET detail must carry the recorded log (Go's Get uses withLog=true).
    let (status, body, _) = request(&router, "GET", &format!("/api/jobs/{id}"), &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let detail = value(&body);
    let log = detail["log"].as_array().expect("detail carries the log");
    assert_eq!(log.len(), 2, "expected the recorded entries, got {log:?}");
    assert_eq!(log[0]["kind"], "info");
    assert_eq!(log[0]["text"], "reading course files");
    assert_eq!(log[1]["kind"], "text");
    assert_eq!(log[1]["text"], "drafted 3 questions");

    let stored = store.get(id).unwrap();
    assert_eq!(stored.status, "done");
    assert!(stored.started.is_some());
    assert!(stored.finished.is_some());
    assert_eq!(stored.result.unwrap().summary, "built the bank");
    assert_eq!(stored.usage.unwrap().input_tokens, 12);
    assert_eq!(stored.log.unwrap().len(), 2);

    let emitted = events(&mut rx);
    assert_eq!(
        event_types(&emitted),
        ["job", "job", "job.log", "job.log", "job"]
    );
    assert_eq!(job_statuses(&emitted), ["queued", "running", "done"]);
    assert_log_free_frames(&emitted);
    let logs: Vec<&Value> = emitted.iter().filter(|e| e["type"] == "job.log").collect();
    assert_eq!(logs.len(), 2);
    assert_eq!(logs[0]["id"], id);
    assert_eq!(logs[0]["entry"]["text"], "reading course files");
    assert_eq!(logs[1]["entry"]["kind"], "text");

    let calls = provider.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].kind, "bank.build");
    assert_eq!(calls[0].course, "C");
    assert_eq!(calls[0].prompt, prompt_for("bank.build").unwrap());
}

#[tokio::test]
async fn provider_error_fails_job_with_error_and_log() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let mut rx = hub.subscribe();
    let store = JobStore::default();
    let provider = ScriptedProviderCli::with_reply(Err("provider exploded".to_owned()));
    let state = app_state(dir.path());
    let router = api::app_with_job_parts(
        state.clone(),
        web_dir(),
        hub.clone(),
        store.clone(),
        Arc::new(runtime(state, &store, &hub, provider.clone())),
    );

    let (status, body, _) = request(
        &router,
        "POST",
        "/api/jobs",
        JSON,
        r#"{"type":"exam.grade","course":"C","params":{"attempt":"a1"}}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let response = value(&body);
    assert_eq!(response["status"], "failed");
    assert_eq!(response["error"], "provider exploded");
    let id = response["id"].as_str().unwrap();
    let stored = store.get(id).unwrap();
    let log = stored.log.unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].kind, "error");
    assert_eq!(log[0].text, "provider exploded");

    let emitted = events(&mut rx);
    assert_eq!(
        event_types(&emitted),
        ["job", "job", "changed", "job.log", "job"]
    );
    assert_eq!(job_statuses(&emitted), ["queued", "running", "failed"]);
    assert!(
        emitted
            .iter()
            .any(|event| event == &json!({"type":"changed","course":"C","what":"exam"}))
    );
    assert_log_free_frames(&emitted);
    let error_log = emitted
        .iter()
        .find(|e| e["type"] == "job.log" && e["entry"]["kind"] == "error")
        .unwrap();
    assert_eq!(error_log["entry"]["text"], "provider exploded");
    assert_eq!(provider.calls().len(), 1);
}

#[tokio::test]
async fn unknown_kind_fails_without_calling_provider() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let provider = ScriptedProviderCli::with_reply(Ok(reply("never used")));
    let finished =
        runtime(app_state(dir.path()), &store, &hub, provider.clone()).enqueue(job("course.plan"));

    assert_eq!(finished.status, "failed");
    assert!(finished.error.unwrap().contains("unsupported"));
    assert!(provider.calls().is_empty());
}

#[tokio::test]
async fn restricted_course_is_rejected_before_provider_runs() {
    let (dir, _) = build_library();
    std::fs::write(
        dir.path().join("carrel.json"),
        r#"{"restricted_folders":["C"]}"#,
    )
    .unwrap();
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let provider = ScriptedProviderCli::with_reply(Ok(reply("never used")));
    let finished =
        runtime(app_state(dir.path()), &store, &hub, provider.clone()).enqueue(job("bank.build"));

    assert_eq!(finished.status, "failed");
    assert!(finished.error.unwrap().contains("restricted"));
    assert!(provider.calls().is_empty());
}

#[tokio::test]
async fn supported_kinds_use_placeholder_free_inline_prompts() {
    for kind in KINDS {
        let prompt = prompt_for(kind).unwrap_or_else(|| panic!("missing prompt for {kind}"));
        assert!(
            !prompt.contains("{{"),
            "placeholder in {kind} prompt: {prompt}"
        );
        assert!(
            !prompt.contains("}}"),
            "placeholder in {kind} prompt: {prompt}"
        );
        assert!(!prompt.trim().is_empty(), "empty prompt for {kind}");
    }
    assert!(prompt_for("course.plan").is_none());

    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let provider = ScriptedProviderCli::with_reply(Ok(reply("ok")));
    let executor = runtime(app_state(dir.path()), &store, &hub, provider.clone());
    for kind in KINDS {
        assert_eq!(executor.enqueue(job(kind)).status, "done", "kind: {kind}");
    }
    let calls = provider.calls();
    assert_eq!(calls.len(), KINDS.len());
    for (call, kind) in calls.iter().zip(KINDS) {
        assert_eq!(call.kind, kind);
        assert_eq!(call.prompt, prompt_for(kind).unwrap());
    }
}

#[tokio::test]
async fn provider_logs_are_capped_at_2000_entries() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let mut scripted = reply("capped");
    scripted.logs = (0..2500)
        .map(|i| ProviderLog {
            kind: "info".into(),
            text: format!("log-{i}"),
        })
        .collect();
    let provider = ScriptedProviderCli::with_reply(Ok(scripted));
    let finished =
        runtime(app_state(dir.path()), &store, &hub, provider).enqueue(job("bank.build"));

    assert_eq!(finished.status, "done");
    let saved = store.get(&finished.id).unwrap();
    let log = saved.log.unwrap();
    assert_eq!(log.len(), 2000);
    assert_eq!(log[0].text, "log-500");
    assert_eq!(log[1999].text, "log-2499");
}

#[test]
fn changed_parts_maps_paths_in_go_order_with_first_seen_dedup() {
    let paths = vec![
        "syllabus.json".to_owned(),
        "glossary.json".to_owned(),
        "exam/q.json".to_owned(),
        "lessons/0001-a/threads.json".to_owned(),
        "lessons/0001-a/progress.json".to_owned(),
        "lessons/0002-b/notes.md".to_owned(),
        "lessons/0003-c".to_owned(),
        "other.md".to_owned(),
        "syllabus.json".to_owned(),
        "exam/attempts/a1.json".to_owned(),
        "lessons/0001-a/threads.json".to_owned(),
    ];
    assert_eq!(
        changed_parts(&paths),
        vec![
            ("syllabus".to_owned(), "".to_owned()),
            ("glossary".to_owned(), "".to_owned()),
            ("exam".to_owned(), "".to_owned()),
            ("threads".to_owned(), "0001-a".to_owned()),
            ("lesson".to_owned(), "0001-a".to_owned()),
            ("lesson".to_owned(), "0002-b".to_owned()),
            ("lesson".to_owned(), "0003-c".to_owned()),
            ("course".to_owned(), "".to_owned()),
        ]
    );
}

#[tokio::test]
async fn changed_paths_publish_provider_parts_and_kind_overlay() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let mut rx = hub.subscribe();
    let store = JobStore::default();
    let mut scripted = reply("redrawn");
    scripted.changed = vec![
        "syllabus.json".to_owned(),
        "lessons/0001-a/threads.json".to_owned(),
        "lessons/0001-a/threads.json".to_owned(),
        "glossary.json".to_owned(),
        "other.md".to_owned(),
    ];
    let provider = ScriptedProviderCli::with_reply(Ok(scripted));
    let state = app_state(dir.path());
    let router = api::app_with_job_parts(
        state.clone(),
        web_dir(),
        hub.clone(),
        store.clone(),
        Arc::new(runtime(state, &store, &hub, provider.clone())),
    );

    let (status, body, _) = request(
        &router,
        "POST",
        "/api/jobs",
        JSON,
        r#"{"type":"diagram.redraw","course":"C","params":{"lesson":"0001-a"}}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let response = value(&body);
    assert_eq!(response["status"], "done");
    assert_eq!(
        response["result"]["changed"],
        json!([
            "syllabus.json",
            "lessons/0001-a/threads.json",
            "lessons/0001-a/threads.json",
            "glossary.json",
            "other.md",
        ])
    );
    let stored = store.get(response["id"].as_str().unwrap()).unwrap();
    assert_eq!(stored.result.unwrap().changed.len(), 5);

    let emitted = events(&mut rx);
    let changed: Vec<&Value> = emitted.iter().filter(|e| e["type"] == "changed").collect();
    assert_eq!(
        changed,
        vec![
            &json!({"type":"changed","course":"C","what":"syllabus"}),
            &json!({"type":"changed","course":"C","what":"threads","id":"0001-a"}),
            &json!({"type":"changed","course":"C","what":"glossary"}),
            &json!({"type":"changed","course":"C","what":"course"}),
            &json!({"type":"changed","course":"C","what":"lesson","id":"0001-a"}),
        ]
    );
}

#[tokio::test]
async fn thread_answer_persists_reply_session_and_one_changed_frame() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    write_provider_config(cfg.path());
    let (dir, _) = build_library();
    seed_thread(dir.path());
    let hub = Arc::new(EventHub::default());
    let mut rx = hub.subscribe();
    let store = JobStore::default();
    let provider = ScriptedProviderCli::with_reply(Ok(reply("Use the formula above.")));
    let state = app_state(dir.path());
    let router = api::app_with_job_parts(
        state.clone(),
        web_dir(),
        hub.clone(),
        store.clone(),
        Arc::new(runtime(state, &store, &hub, provider)),
    );

    let (status, body, _) = request(&router, "POST", "/api/jobs", JSON, THREAD_JOB).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let job = value(&body);
    assert_eq!(job["status"], "done");
    assert_eq!(job["result"]["summary"], "Use the formula above.");
    let id = job["id"].as_str().unwrap();

    let threads =
        value(&std::fs::read(dir.path().join("C/study/lessons/0001-a/threads.json")).unwrap());
    let thread = &threads["threads"][0];
    assert_eq!(thread["status"], "answered");
    assert!(thread["error"].is_null());
    let messages = thread["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1]["role"], "tutor");
    assert_eq!(messages[1]["text"], "Use the formula above.");
    assert_eq!(messages[1]["job"], id);
    assert!(!messages[1]["at"].as_str().unwrap().is_empty());

    let sessions = value(&std::fs::read(cfg.path().join("tutor-sessions.json")).unwrap());
    let key = library::tutor::key(&dir.path().canonicalize().unwrap().join("C"), "0001-a", "");
    let session = &sessions[key.as_str()];
    assert_eq!(session["provider"], "codex");
    assert_eq!(
        session["stamp"].as_str().unwrap(),
        library::tutor::lesson_stamp(&dir.path().join("C/study/lessons/0001-a"))
    );
    assert_eq!(session["turns"], 1);
    assert!(session["id"].as_str().unwrap().contains(id));
    assert!(!session["started"].as_str().unwrap().is_empty());
    assert!(!session["updated"].as_str().unwrap().is_empty());

    let emitted = events(&mut rx);
    let changed: Vec<&Value> = emitted.iter().filter(|e| e["type"] == "changed").collect();
    assert_eq!(
        changed,
        vec![&json!({"type":"changed","course":"C","what":"threads","id":"0001-a"})]
    );
}

#[tokio::test]
async fn guest_thread_answer_writes_guest_thread_and_guest_tutor_session() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    write_provider_config(cfg.path());
    let (dir, _) = build_library();
    seed_thread(dir.path());
    let guest_dir = cfg.path().join("guests/alice/C/lessons/0001-a");
    std::fs::create_dir_all(&guest_dir).unwrap();
    std::fs::write(
        guest_dir.join("threads.json"),
        r#"{"threads":[{"id":"t-test","kind":"ask","lang":"en","anchor":null,"status":"pending",
        "messages":[{"role":"learner","text":"Why?","at":"2026-11-24T10:00:00Z"}],
        "created":"2026-11-24T10:00:00Z"}]}"#,
    )
    .unwrap();
    let course_dir = dir.path().canonicalize().unwrap().join("C");
    let owner_key = library::tutor::key(&course_dir, "0001-a", "");
    let owner_session = model::TutorSession {
        provider: "codex".into(),
        id: "owner-session".into(),
        stamp: "old".into(),
        turns: 3,
        started: "2026-11-24T10:00:00Z".into(),
        updated: "2026-11-24T10:05:00Z".into(),
    };
    library::tutor::put(&owner_key, &owner_session).unwrap();

    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let provider = ScriptedProviderCli::with_reply(Ok(reply("guest answer")));
    let state = app_state(dir.path());
    let router = api::app_with_job_parts(
        state.clone(),
        web_dir(),
        hub.clone(),
        store.clone(),
        Arc::new(runtime(state, &store, &hub, provider)),
    );

    let bad = THREAD_JOB.replace(
        "\"thread\":\"t-test\"",
        "\"thread\":\"t-test\",\"learner\":\"../evil\"",
    );
    let (status, _, _) = request(&router, "POST", "/api/jobs", JSON, &bad).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "invalid learner must be rejected"
    );

    let guest_job = THREAD_JOB.replace(
        "\"thread\":\"t-test\"",
        "\"thread\":\"t-test\",\"learner\":\"alice\"",
    );
    let (status, body, _) = request(&router, "POST", "/api/jobs", JSON, &guest_job).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let job = value(&body);
    assert_eq!(job["status"], "done");
    let id = job["id"].as_str().unwrap();
    assert_eq!(job["params"]["learner"], "alice");

    let guest_threads = value(&std::fs::read(guest_dir.join("threads.json")).unwrap());
    let guest = &guest_threads["threads"][0];
    assert_eq!(guest["status"], "answered");
    assert_eq!(guest["messages"][1]["text"], "guest answer");
    assert_eq!(guest["messages"][1]["job"], id);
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

#[tokio::test]
async fn thread_answer_provider_error_marks_thread_error_and_keeps_one_changed_frame() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    let (dir, _) = build_library();
    seed_thread(dir.path());
    let hub = Arc::new(EventHub::default());
    let mut rx = hub.subscribe();
    let store = JobStore::default();
    let provider = ScriptedProviderCli::with_reply(Err("provider exploded".to_owned()));
    let state = app_state(dir.path());
    let router = api::app_with_job_parts(
        state.clone(),
        web_dir(),
        hub.clone(),
        store.clone(),
        Arc::new(runtime(state, &store, &hub, provider)),
    );

    let (status, body, _) = request(&router, "POST", "/api/jobs", JSON, THREAD_JOB).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let job = value(&body);
    assert_eq!(job["status"], "failed");
    assert_eq!(job["error"], "provider exploded");

    let threads =
        value(&std::fs::read(dir.path().join("C/study/lessons/0001-a/threads.json")).unwrap());
    let thread = &threads["threads"][0];
    assert_eq!(thread["status"], "error");
    assert_eq!(thread["error"], "provider exploded");
    assert_eq!(thread["messages"].as_array().unwrap().len(), 1);
    assert!(!cfg.path().join("tutor-sessions.json").exists());

    let emitted = events(&mut rx);
    let changed: Vec<&Value> = emitted.iter().filter(|e| e["type"] == "changed").collect();
    assert_eq!(
        changed,
        vec![&json!({"type":"changed","course":"C","what":"threads","id":"0001-a"})]
    );
}

#[tokio::test]
async fn need_asks_once_with_no_pages_prompt_and_merges_usage_and_logs() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    write_provider_config(cfg.path());
    let (dir, _) = build_library();
    seed_thread(dir.path());
    let hub = Arc::new(EventHub::default());
    let mut rx = hub.subscribe();
    let store = JobStore::default();
    let mut second = reply("Here is the answer.");
    second.logs = vec![ProviderLog {
        kind: "info".into(),
        text: "second call".into(),
    }];
    let provider = ScriptedProviderCli::with_replies(vec![
        Ok(reply("NEED: two phase commit pages")),
        Ok(second),
    ]);
    let state = app_state(dir.path());
    let router = api::app_with_job_parts(
        state.clone(),
        web_dir(),
        hub.clone(),
        store.clone(),
        Arc::new(runtime(state, &store, &hub, provider.clone())),
    );

    let (status, body, _) = request(&router, "POST", "/api/jobs", JSON, THREAD_JOB).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let job = value(&body);
    assert_eq!(job["status"], "done");
    assert_eq!(job["result"]["summary"], "Here is the answer.");
    let id = job["id"].as_str().unwrap();

    let calls = provider.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].prompt, prompt_for("thread.answer").unwrap());
    assert_eq!(
        calls[1].prompt,
        format!(
            "No course page matches {:?}. Answer the learner now from what you have, and say what the course does not cover. NEED is no longer available.",
            "two phase commit pages"
        )
    );
    let stored = store.get(id).unwrap();
    let usage = stored.usage.unwrap();
    assert_eq!(usage.input_tokens, 24);
    assert_eq!(usage.output_tokens, 14);
    let log = stored.log.unwrap();
    let texts: Vec<&str> = log.iter().map(|entry| entry.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "The tutor asked for course pages about: two phase commit pages",
            "second call"
        ]
    );
    let threads =
        value(&std::fs::read(dir.path().join("C/study/lessons/0001-a/threads.json")).unwrap());
    assert_eq!(threads["threads"][0]["status"], "answered");
    assert_eq!(
        threads["threads"][0]["messages"][1]["text"],
        "Here is the answer."
    );
    let emitted = events(&mut rx);
    let changed: Vec<&Value> = emitted.iter().filter(|e| e["type"] == "changed").collect();
    assert_eq!(
        changed,
        vec![&json!({"type":"changed","course":"C","what":"threads","id":"0001-a"})]
    );
}

#[tokio::test]
async fn need_retry_carries_the_matching_course_page_block() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    write_provider_config(cfg.path());
    let (dir, _) = build_library();
    seed_thread(dir.path());
    let digest = dir.path().join("C/study/digest");
    std::fs::create_dir_all(&digest).unwrap();
    std::fs::write(
        digest.join("Cours1.pdf.md"),
        "## p. 1\n### Two phase commit\nA two phase commit blocks while the coordinator is down.\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("C/study/materials.json"),
        r#"{"rules":[{"path":"Cours1.pdf","role":"course","by":"ai"}]}"#,
    )
    .unwrap();

    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let provider = ScriptedProviderCli::with_replies(vec![
        Ok(reply("NEED: two phase commit pages")),
        Ok(reply("Here is the answer.")),
    ]);
    let state = app_state(dir.path());
    let router = api::app_with_job_parts(
        state.clone(),
        web_dir(),
        hub.clone(),
        store.clone(),
        Arc::new(runtime(state, &store, &hub, provider.clone())),
    );

    let (status, body, _) = request(&router, "POST", "/api/jobs", JSON, THREAD_JOB).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let job = value(&body);
    assert_eq!(job["status"], "done");
    assert_eq!(job["result"]["summary"], "Here is the answer.");
    let calls = provider.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[1].prompt,
        concat!(
            "Course pages found for \"two phase commit pages\":\n\n",
            "### Cours1.pdf p. 1 (cite as `source:Cours1.pdf#page=1`)\n\n",
            "### Two phase commit\nA two phase commit blocks while the coordinator is down.\n\n",
            "Answer the learner now, with the same rules. NEED is no longer available."
        )
    );
}

#[tokio::test]
async fn second_need_fails_the_job_and_marks_the_thread() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    write_provider_config(cfg.path());
    let (dir, _) = build_library();
    seed_thread(dir.path());
    let hub = Arc::new(EventHub::default());
    let mut rx = hub.subscribe();
    let store = JobStore::default();
    let provider = ScriptedProviderCli::with_replies(vec![
        Ok(reply("NEED: two phase commit pages")),
        Ok(reply("NEED: still missing pages")),
    ]);
    let state = app_state(dir.path());
    let router = api::app_with_job_parts(
        state.clone(),
        web_dir(),
        hub.clone(),
        store.clone(),
        Arc::new(runtime(state, &store, &hub, provider.clone())),
    );

    let (status, body, _) = request(&router, "POST", "/api/jobs", JSON, THREAD_JOB).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let job = value(&body);
    let error = "the tutor asked for more pages twice instead of answering";
    assert_eq!(job["status"], "failed");
    assert_eq!(job["error"], error);
    let id = job["id"].as_str().unwrap();
    let stored = store.get(id).unwrap();
    assert_eq!(stored.usage.unwrap().input_tokens, 24);

    let threads =
        value(&std::fs::read(dir.path().join("C/study/lessons/0001-a/threads.json")).unwrap());
    assert_eq!(threads["threads"][0]["status"], "error");
    assert_eq!(threads["threads"][0]["error"], error);
    assert_eq!(
        threads["threads"][0]["messages"].as_array().unwrap().len(),
        1
    );
    let emitted = events(&mut rx);
    let errors: Vec<&str> = emitted
        .iter()
        .filter(|e| e["type"] == "job.log" && e["entry"]["kind"] == "error")
        .map(|e| e["entry"]["text"].as_str().unwrap_or(""))
        .collect();
    assert_eq!(errors, [error]);
    let changed: Vec<&Value> = emitted.iter().filter(|e| e["type"] == "changed").collect();
    assert_eq!(
        changed,
        vec![&json!({"type":"changed","course":"C","what":"threads","id":"0001-a"})]
    );
    assert_eq!(provider.calls().len(), 2);
}

#[tokio::test]
async fn thread_answer_strips_misconceptions_and_records_them_in_the_bank() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    write_provider_config(cfg.path());
    let (dir, _) = build_library();
    seed_thread(dir.path());
    let hub = Arc::new(EventHub::default());
    let mut rx = hub.subscribe();
    let store = JobStore::default();
    let provider = ScriptedProviderCli::with_reply(Ok(reply(concat!(
        "2PC blocks when the coordinator fails.\n",
        "MISCONCEPTION c1: Thinks participants can abort alone after voting yes.\n"
    ))));
    let state = app_state(dir.path());
    let router = api::app_with_job_parts(
        state.clone(),
        web_dir(),
        hub.clone(),
        store.clone(),
        Arc::new(runtime(state, &store, &hub, provider)),
    );

    let (status, body, _) = request(&router, "POST", "/api/jobs", JSON, THREAD_JOB).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let job = value(&body);
    assert_eq!(job["status"], "done");
    assert_eq!(
        job["result"]["summary"],
        "2PC blocks when the coordinator fails."
    );
    let id = job["id"].as_str().unwrap();
    let stored = store.get(id).unwrap();
    let log = stored.log.unwrap();
    assert!(
        log.iter()
            .any(|entry| entry.text == "Recorded 1 misconception(s) in the exam bank")
    );

    let threads =
        value(&std::fs::read(dir.path().join("C/study/lessons/0001-a/threads.json")).unwrap());
    assert_eq!(threads["threads"][0]["status"], "answered");
    assert_eq!(
        threads["threads"][0]["messages"][1]["text"],
        "2PC blocks when the coordinator fails."
    );

    let bank = value(&std::fs::read(dir.path().join("C/study/exam/bank.json")).unwrap());
    let c1 = &bank["concepts"][0];
    assert_eq!(
        c1["misconceptions"],
        json!(["Thinks participants can abort alone after voting yes."])
    );
    assert!(!c1["created"].as_str().unwrap().is_empty());
    assert!(!c1["updated"].as_str().unwrap().is_empty());
    assert!(!bank["created"].as_str().unwrap().is_empty());
    assert!(!bank["updated"].as_str().unwrap().is_empty());

    let emitted = events(&mut rx);
    let changed: Vec<&Value> = emitted.iter().filter(|e| e["type"] == "changed").collect();
    assert_eq!(
        changed,
        vec![
            &json!({"type":"changed","course":"C","what":"threads","id":"0001-a"}),
            &json!({"type":"changed","course":"C","what":"exam"}),
        ]
    );
}

#[tokio::test]
async fn marker_only_thread_answer_sets_the_empty_answer_error() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    write_provider_config(cfg.path());
    let (dir, _) = build_library();
    seed_thread(dir.path());
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let provider = ScriptedProviderCli::with_reply(Ok(reply("MISCONCEPTION c1: only a marker.\n")));
    let state = app_state(dir.path());
    let router = api::app_with_job_parts(
        state.clone(),
        web_dir(),
        hub.clone(),
        store.clone(),
        Arc::new(runtime(state, &store, &hub, provider)),
    );

    let (status, body, _) = request(&router, "POST", "/api/jobs", JSON, THREAD_JOB).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let job = value(&body);
    assert_eq!(job["status"], "done");
    assert_eq!(job["result"]["summary"], "");
    let threads =
        value(&std::fs::read(dir.path().join("C/study/lessons/0001-a/threads.json")).unwrap());
    assert_eq!(threads["threads"][0]["status"], "error");
    assert_eq!(
        threads["threads"][0]["error"],
        "the tutor returned an empty answer"
    );
    assert_eq!(
        threads["threads"][0]["messages"].as_array().unwrap().len(),
        1
    );
}
