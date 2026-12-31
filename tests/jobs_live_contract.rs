// Offline contract for provider-backed job execution. Source modules are
// included by #[path] like the other API contract tests.

use carrel_rs::{analytics, api, model, tutor};
mod support;

use axum::http::StatusCode;
use carrel_rs::agent::{
    detect::{DetectProbe, OfflineProbe},
    run::{Result as RunResult, Runner, Spec},
    stream::{Log, Usage},
};
use carrel_rs::api::event_hub::EventHub;
use carrel_rs::api::jobs::{
    Job, JobExecutor, JobLogEntry, JobResult, JobStore, JobUsage, ResumeRequest, changed_parts,
    resume_job,
};
use carrel_rs::app::AppState;
use carrel_rs::jobexec::{
    CliProvider, JobRuntime, OfflineProvider, ProviderCli, ProviderLog, ProviderReply,
    ProviderRequest, prompt_for,
};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use support::{ConfigEnv, app_state, build_library, request};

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
        status: carrel_rs::jobs::JobStatus::Queued,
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
        usage: JobUsage {
            input_tokens: 12,
            output_tokens: 7,
            ..JobUsage::default()
        },
        ..ProviderReply::default()
    }
}

fn split(input: i64, output: i64, turns: i64) -> JobUsage {
    JobUsage {
        input_tokens: input,
        output_tokens: output,
        turns: Some(turns),
        ..JobUsage::default()
    }
}

fn rich_reply() -> ProviderReply {
    ProviderReply {
        text: "Use the formula above.".to_owned(),
        provider: "codex".to_owned(),
        model: "gpt-5".to_owned(),
        effort: Some("medium".to_owned()),
        session: "ses-scripted".to_owned(),
        usage: split(100, 10, 2),
        usage_by_provider: Some(BTreeMap::from([
            ("codex".to_owned(), split(60, 6, 1)),
            ("claude".to_owned(), split(40, 4, 1)),
        ])),
        usage_by_model: Some(BTreeMap::from([("gpt-5".to_owned(), split(100, 10, 2))])),
        ..ProviderReply::default()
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

struct PauseReset;

impl Drop for PauseReset {
    fn drop(&mut self) {
        carrel_rs::agent::fallback::clear_pause("claude");
        carrel_rs::agent::fallback::clear_pause("codex");
        carrel_rs::agent::fallback::clear_pause("opencode");
    }
}

#[tokio::test]
async fn scripted_reply_finishes_job_with_result_usage_and_events() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    let _reset = PauseReset;
    carrel_rs::agent::fallback::clear_pause("claude");
    carrel_rs::agent::fallback::clear_pause("codex");
    carrel_rs::agent::fallback::clear_pause("opencode");
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let mut rx = hub.subscribe();
    let store = JobStore::default();
    let mut scripted = reply("built the bank");
    scripted.logs = vec![
        ProviderLog::new("info", "reading course files"),
        ProviderLog::new("text", "drafted 3 questions"),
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
    assert_eq!(stored.status, carrel_rs::jobs::JobStatus::Done);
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
    assert!(!calls[0].prompt.contains("{{"));
    assert!(calls[0].prompt.contains("bank.json") || !calls[0].prompt.is_empty());
}

#[tokio::test]
async fn provider_error_fails_job_with_error_and_log() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    let _reset = PauseReset;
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
        runtime(app_state(dir.path()), &store, &hub, provider.clone()).enqueue(job("unknown.job"));

    assert_eq!(finished.status, carrel_rs::jobs::JobStatus::Failed);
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

    assert_eq!(finished.status, carrel_rs::jobs::JobStatus::Failed);
    assert!(finished.error.unwrap().contains("restricted"));
    assert!(provider.calls().is_empty());
}

#[tokio::test]
async fn supported_kinds_use_placeholder_free_inline_prompts() {
    for &kind in model::JOB_TYPES
        .iter()
        .chain(["icon.generate", "text.polish"].iter())
    {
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
    assert!(prompt_for("unknown.job").is_none());

    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    let _reset = PauseReset;
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let icon_svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="8"/></svg>"#;
    let replies = KINDS
        .iter()
        .map(|&k| {
            if k == "icon.generate" {
                Ok(reply(icon_svg))
            } else {
                Ok(reply("ok"))
            }
        })
        .collect();
    let provider = ScriptedProviderCli::with_replies(replies);
    let executor = runtime(app_state(dir.path()), &store, &hub, provider.clone());
    for kind in KINDS {
        let done = executor.enqueue(job(kind));
        assert_eq!(
            done.status,
            carrel_rs::jobs::JobStatus::Done,
            "kind {kind}: {:?}",
            done.error
        );
    }
    let calls = provider.calls();
    assert_eq!(calls.len(), KINDS.len());
    for (call, kind) in calls.iter().zip(KINDS) {
        assert_eq!(call.kind, kind);
        assert!(
            !call.prompt.trim().is_empty(),
            "empty assembled prompt for {kind}"
        );
        assert!(
            !call.prompt.contains("{{"),
            "unresolved placeholder in {kind}: {}",
            call.prompt
        );
    }
}

#[tokio::test]
async fn provider_logs_are_capped_at_250_entries() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    let _reset = PauseReset;
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let mut scripted = reply("capped");
    scripted.logs = (0..500)
        .map(|i| ProviderLog::new("info", format!("log-{i}")))
        .collect();
    let provider = ScriptedProviderCli::with_reply(Ok(scripted));
    let finished =
        runtime(app_state(dir.path()), &store, &hub, provider).enqueue(job("bank.build"));

    assert_eq!(finished.status, carrel_rs::jobs::JobStatus::Done);
    let saved = store.get(&finished.id).unwrap();
    let log = saved.log.unwrap();
    assert_eq!(log.len(), 250);
    assert_eq!(log[0].text, "log-250");
    assert_eq!(log[249].text, "log-499");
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
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    let _reset = PauseReset;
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
    let mut scripted = reply("Use the formula above.");
    scripted.session = "ses-1".to_owned();
    let provider = ScriptedProviderCli::with_reply(Ok(scripted));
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
    let key = tutor::key(&dir.path().canonicalize().unwrap().join("C"), "0001-a");
    let session = &sessions[key.as_str()];
    assert_eq!(session["provider"], "codex");
    assert_eq!(
        session["stamp"].as_str().unwrap(),
        tutor::lesson_stamp(&dir.path().join("C/study/lessons/0001-a"))
    );
    assert_eq!(session["turns"], 1);
    assert_eq!(session["id"].as_str(), Some("ses-1"));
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
    second.logs = vec![ProviderLog::new("info", "second call")];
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
    assert!(!calls[0].prompt.contains("{{"));
    assert!(calls[0].prompt.contains("\"text\": \"Why?\""));
    // No tutor session yet: Go's `more` sends the original question first.
    assert!(calls[1].prompt.starts_with(&calls[0].prompt));
    assert!(calls[1].prompt.contains("Context from the app:"));
    assert!(calls[1].prompt.contains("\"text\": \"Why?\""));
    assert!(calls[1].prompt.contains(concat!(
        "No course page matches \"two phase commit pages\". Answer the learner now from what you have, ",
        "and say what the course does not cover. NEED is no longer available."
    )));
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
    assert!(calls[1].prompt.starts_with(&calls[0].prompt));
    assert!(calls[1].prompt.contains("\"text\": \"Why?\""));
    assert!(calls[1].prompt.contains(concat!(
        "Course pages found for \"two phase commit pages\":\n\n",
        "### Cours1.pdf p. 1 (cite as `source:Cours1.pdf#page=1`)\n\n",
        "### Two phase commit\nA two phase commit blocks while the coordinator is down.\n\n",
        "Answer the learner now, with the same rules. NEED is no longer available."
    )));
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
            &json!({"type":"changed","course":"C","what":"exam"}),
            &json!({"type":"changed","course":"C","what":"threads","id":"0001-a"}),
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

#[tokio::test]
async fn scripted_metadata_and_split_usage_reach_job_analytics_and_usage() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    write_provider_config(cfg.path());
    analytics::init(cfg.path().join("jobs"));

    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let provider = ScriptedProviderCli::with_reply(Ok(rich_reply()));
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
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let created = value(&body);
    assert_eq!(created["status"], "done");
    assert_eq!(created["provider"], "codex");
    assert_eq!(created["model"], "gpt-5");
    assert_eq!(created["effort"], "medium");
    assert_eq!(created["usage"]["input_tokens"], 100);
    assert_eq!(created["usage"]["output_tokens"], 10);
    assert_eq!(created["usage"]["turns"], 2);
    assert_eq!(created["usage_by_provider"]["codex"]["input_tokens"], 60);
    assert_eq!(created["usage_by_provider"]["claude"]["input_tokens"], 40);
    assert_eq!(created["usage_by_model"]["gpt-5"]["output_tokens"], 10);
    let id = created["id"].as_str().unwrap();

    let calls = provider.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].provider, "codex");
    assert_eq!(calls[0].session, "");
    assert!(!calls[0].resume);

    let (_, body, _) = request(&router, "GET", "/api/usage", &[], "").await;
    let usage = value(&body);
    assert_eq!(usage["total"]["input_tokens"], 100);
    assert_eq!(usage["by_provider"]["codex"]["input_tokens"], 60);
    assert_eq!(usage["by_provider"]["claude"]["input_tokens"], 40);
    assert_eq!(usage["by_provider"]["codex"]["jobs"], 1);
    assert_eq!(usage["by_provider"]["claude"]["jobs"], 1);

    let (_, body, _) = request(&router, "GET", "/api/analytics", &[], "").await;
    let report = value(&body);
    // The analytics store is a process-wide OnceLock shared by parallel tests,
    // so locate this job's event rather than relying on aggregate totals.
    let event = report["events"]
        .as_array()
        .expect("analytics events")
        .iter()
        .find(|event| event["job_id"] == id)
        .expect("analytics event for this job");
    assert_eq!(event["provider"], "codex");
    assert_eq!(event["model"], "gpt-5");
    assert_eq!(event["input"], 100);
}

#[tokio::test]
async fn scripted_tutor_session_id_is_reused_and_turns_increment() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    write_provider_config(cfg.path());
    let (dir, _) = build_library();
    seed_thread(dir.path());
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let first = ProviderReply {
        session: "ses-1".to_owned(),
        ..reply("First answer.")
    };
    let second = ProviderReply {
        session: "ses-2".to_owned(),
        resumed: true,
        ..reply("Second answer.")
    };
    let provider = ScriptedProviderCli::with_replies(vec![Ok(first), Ok(second)]);
    let state = app_state(dir.path());
    let router = api::app_with_job_parts(
        state.clone(),
        web_dir(),
        hub.clone(),
        store.clone(),
        Arc::new(runtime(state, &store, &hub, provider.clone())),
    );

    for expected in ["First answer.", "Second answer."] {
        let (status, body, _) = request(&router, "POST", "/api/jobs", JSON, THREAD_JOB).await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
        assert_eq!(value(&body)["result"]["summary"], expected);
    }

    let calls = provider.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].session, "");
    assert!(!calls[0].resume);
    assert!(calls[0].prompt.contains("\"text\": \"Why?\""));
    assert_eq!(calls[1].session, "ses-1");
    assert!(calls[1].resume);
    assert!(
        calls[1]
            .prompt
            .contains("This conversation is this lesson's tutor session"),
        "followup prompt: {}",
        calls[1].prompt
    );
    assert!(
        calls[1].prompt.contains("\"text\": \"Why?\""),
        "the followup must carry the current question: {}",
        calls[1].prompt
    );

    let sessions = value(&std::fs::read(cfg.path().join("tutor-sessions.json")).unwrap());
    let key = tutor::key(&dir.path().canonicalize().unwrap().join("C"), "0001-a");
    assert_eq!(sessions[key.as_str()]["id"], "ses-2");
    assert_eq!(sessions[key.as_str()]["turns"], 2);
    assert_eq!(sessions[key.as_str()]["provider"], "codex");
}

#[tokio::test]
async fn tutor_prompt_holds_the_lesson_its_place_in_the_course_and_its_pages() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    write_provider_config(cfg.path());
    let (dir, _) = build_library();
    let study = dir.path().join("C/study");
    let write = |rel: &str, text: &str| {
        let path = study.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("mission.md", "Pass the final exam.");
    write(
        "syllabus.json",
        r#"{"modules":[{"id":"m1","title":{"en":"Storage"},"lessons":[
        {"id":"0000-z","title":"Disks"},
        {"id":"0001-a","title":"Quorums","summary":"Reads meet writes.","sources":["C/cours.pdf p.2"]},
        {"id":"0002-b","title":"Raft"}]}]}"#,
    );
    write(
        "lessons/0001-a/lesson.en.md",
        "# Quorums\n\nThe lesson body.",
    );
    write(
        "digest/cours.pdf.md",
        "# cours\n\n## p. 1\n\nCover page.\n\n## p. 2\n\nA quorum is a majority.\n\n## p. 7\n\nSloppy quorum with hinted handoff.\n",
    );
    write(
        "lessons/0001-a/threads.json",
        r#"{"threads":[{"id":"t-old","kind":"ask","lang":"en","status":"answered","created":"2026-11-23T10:00:00Z",
        "messages":[{"role":"learner","text":"Old question"},{"role":"tutor","text":"Old answer"}]},
        {"id":"t-test","kind":"ask","lang":"en","anchor":{"quote":"hinted handoff"},"status":"pending",
        "messages":[{"role":"learner","text":"Why?"}],"created":"2026-11-24T10:00:00Z"}]}"#,
    );
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let first = ProviderReply {
        session: "ses-1".to_owned(),
        ..reply("First answer.")
    };
    let provider = ScriptedProviderCli::with_replies(vec![Ok(first), Ok(reply("Second."))]);
    let state = app_state(dir.path());
    let runtime = runtime(state, &store, &hub, provider.clone());
    for _ in 0..2 {
        let mut asked = job("thread.answer");
        asked.params =
            serde_json::from_value(json!({"lesson": "0001-a", "thread": "t-test"})).unwrap();
        runtime.enqueue(asked);
    }

    let calls = provider.calls();
    assert_eq!(calls.len(), 2);
    let prompt = &calls[0].prompt;
    for part in [
        "Pass the final exam.",
        "- Storage",
        "[before] Disks",
        "[THIS LESSON] Quorums: Reads meet writes.",
        "[later] Raft",
        "The lesson body.",
        "cite as `source:cours.pdf#page=N`",
        "A quorum is a majority.",
        "source:cours.pdf#page=7",
        "Old answer",
    ] {
        assert!(prompt.contains(part), "missing {part:?} in {prompt}");
    }
    assert!(!prompt.contains("Cover page."));
    assert!(
        !prompt.contains("# Final message"),
        "the reply is the answer"
    );
    assert_eq!(prompt.matches("\"id\": \"t-test\"").count(), 1);
    assert!(prompt.trim_end().ends_with("one to three sentences."));

    let followup = &calls[1].prompt;
    assert!(calls[1].resume);
    assert!(followup.contains("source:cours.pdf#page=7"));
    assert!(!followup.contains("The lesson body."));
    for call in &calls {
        assert!(call.no_tools);
        assert!(call.system_prompt.contains("You are the tutor"));
    }
}

#[tokio::test]
async fn resumed_job_prompt_carries_the_handoff() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let mut previous = job("lesson.create");
    previous.id = "j-previous".to_owned();
    previous.status = carrel_rs::jobs::JobStatus::Failed;
    previous.provider = "claude".to_owned();
    previous.model = "sonnet".to_owned();
    previous.error = Some("the context filled up".to_owned());
    previous.log = Some(vec![JobLogEntry {
        t: "2026-11-24T10:00:00Z".to_owned(),
        kind: "text".to_owned(),
        text: "drafted half the lesson".to_owned(),
        detail: None,
    }]);
    previous.result = Some(JobResult {
        summary: String::new(),
        changed: vec!["lessons/0001-a/lesson.en.md".to_owned()],
    });
    store.insert(previous.clone());

    let provider = ScriptedProviderCli::with_reply(Ok(reply("finished the lesson")));
    let executor = runtime(app_state(dir.path()), &store, &hub, provider.clone());
    let next = resume_job(
        &previous,
        &ResumeRequest {
            provider: "codex".to_owned(),
            model: "gpt-5".to_owned(),
        },
    )
    .unwrap();
    let finished = executor.enqueue(next);

    assert_eq!(finished.status, carrel_rs::jobs::JobStatus::Done);
    assert_eq!(finished.params["repair"], true);
    assert_eq!(finished.params["resume_of"], "j-previous");
    let calls = provider.calls();
    assert_eq!(calls.len(), 1);
    for phrase in [
        "Earlier attempt (handed over to you)",
        "the context filled up",
        "drafted half the lesson",
        "fix what is broken",
        "Do not start over",
    ] {
        assert!(calls[0].prompt.contains(phrase), "missing {phrase:?}");
    }
}

#[derive(Default)]
struct CancellingProvider {
    store: JobStore,
}

impl ProviderCli for CancellingProvider {
    fn run(&self, _request: ProviderRequest) -> Result<ProviderReply, String> {
        if let Some(running) = self
            .store
            .list()
            .into_iter()
            .find(|job| job.status == carrel_rs::jobs::JobStatus::Running)
        {
            self.store.update(&running.id, |stored| {
                stored.status = carrel_rs::jobs::JobStatus::Cancelled;
                stored.error = Some("cancelled".to_owned());
            });
        }
        Ok(reply("finished anyway"))
    }
}

#[tokio::test]
async fn cancellation_during_the_provider_run_is_not_overwritten() {
    let (dir, _) = build_library();
    let hub = Arc::new(EventHub::default());
    let mut rx = hub.subscribe();
    let store = JobStore::default();
    let provider = Arc::new(CancellingProvider {
        store: store.clone(),
    });
    let executor = runtime(app_state(dir.path()), &store, &hub, provider);

    let job = executor.enqueue(job("bank.build"));
    assert_eq!(job.status, carrel_rs::jobs::JobStatus::Cancelled);
    assert_eq!(job.error.as_deref(), Some("cancelled"));
    let stored = store.get(&job.id).unwrap();
    assert_eq!(stored.status, carrel_rs::jobs::JobStatus::Cancelled);
    assert_eq!(stored.error.as_deref(), Some("cancelled"));
    assert_eq!(
        job_statuses(&events(&mut rx)),
        ["queued", "running", "cancelled"]
    );
}

#[test]
fn tutor_lock_is_per_lesson() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    let (dir, _) = build_library();
    let state = app_state(dir.path());

    for (other, expect_blocked) in [("0001-a", true), ("0002-b", false)] {
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();

        let first = {
            let state = state.clone();
            std::thread::spawn(move || {
                api::content_routes::interactions::with_tutor_lock(&state, "C", "0001-a", || {
                    started_tx.send(()).unwrap();
                    release_rx
                        .recv_timeout(std::time::Duration::from_secs(2))
                        .unwrap();
                    Ok(())
                })
                .unwrap();
            })
        };
        started_rx
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();

        let second = {
            let state = state.clone();
            std::thread::spawn(move || {
                api::content_routes::interactions::with_tutor_lock(&state, "C", other, || {
                    entered_tx.send(()).unwrap();
                    Ok(())
                })
                .unwrap();
            })
        };
        let entered = entered_rx.recv_timeout(std::time::Duration::from_millis(200));
        release_tx.send(()).unwrap();
        if expect_blocked {
            assert!(entered.is_err(), "same lesson must wait for the lock");
        } else {
            assert!(entered.is_ok(), "different lessons must not share the lock");
        }
        first.join().unwrap();
        second.join().unwrap();
    }
}

/// Seed the lesson's fresh tutor session and return its store key.
fn seed_fresh_session(dir: &std::path::Path) -> String {
    let course_dir = dir.canonicalize().unwrap().join("C");
    let lesson_dir = course_dir.join("study/lessons/0001-a");
    let key = tutor::key(&course_dir, "0001-a");
    let session = model::TutorSession {
        provider: "codex".into(),
        id: "stale-session".into(),
        stamp: tutor::lesson_stamp(&lesson_dir),
        turns: 1,
        started: "2026-11-24T10:00:00Z".into(),
        updated: "2026-11-24T10:00:00Z".into(),
    };
    tutor::put(&key, &session).unwrap();
    key
}

#[tokio::test]
async fn failed_tutor_continuation_drops_the_stale_session_and_retries_fresh() {
    let (dir, _) = build_library();
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    write_provider_config(cfg.path());
    seed_thread(dir.path());
    let key = seed_fresh_session(dir.path());

    let mut fresh = reply("fresh answer");
    fresh.session = "fresh-session".into();
    let provider =
        ScriptedProviderCli::with_replies(vec![Err("continuation exploded".into()), Ok(fresh)]);
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let executor = runtime(app_state(dir.path()), &store, &hub, provider.clone());

    let finished = executor.enqueue(job("thread.answer"));
    assert_eq!(finished.status, carrel_rs::jobs::JobStatus::Done);
    assert_eq!(finished.result.unwrap().summary, "fresh answer");
    let calls = provider.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].session, "stale-session");
    assert!(calls[0].resume);
    assert_eq!(calls[1].session, "");
    assert!(!calls[1].resume);
    assert!(
        calls[1]
            .prompt
            .contains("answer the learner inside a lesson")
    );
    assert!(calls[1].prompt.contains("\"text\": \"Why?\""));
    let sessions = value(&std::fs::read(cfg.path().join("tutor-sessions.json")).unwrap());
    assert_eq!(sessions[key.as_str()]["id"], "fresh-session");
    assert_eq!(sessions[key.as_str()]["turns"], 1);
    let logs = finished.log.unwrap();
    assert!(logs.iter().any(|entry| entry.text.contains(
        "Could not continue the tutor session (continuation exploded); starting a new one"
    )));
}

#[tokio::test]
async fn empty_tutor_continuation_retries_fresh_and_keeps_spent_usage() {
    let (dir, _) = build_library();
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    write_provider_config(cfg.path());
    seed_thread(dir.path());
    let key = seed_fresh_session(dir.path());

    let mut empty = reply("");
    empty.session = "stale-session".into();
    let mut fresh = reply("fresh answer");
    fresh.session = "fresh-session".into();
    let provider = ScriptedProviderCli::with_replies(vec![Ok(empty), Ok(fresh)]);
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let executor = runtime(app_state(dir.path()), &store, &hub, provider.clone());

    let finished = executor.enqueue(job("thread.answer"));
    assert_eq!(finished.status, carrel_rs::jobs::JobStatus::Done);
    assert_eq!(finished.result.unwrap().summary, "fresh answer");
    assert_eq!(
        finished.usage.unwrap().input_tokens,
        24,
        "12 spent + 12 fresh"
    );
    let calls = provider.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].session, "");
    assert!(!calls[1].resume);
    assert!(
        calls[1]
            .prompt
            .contains("answer the learner inside a lesson")
    );
    assert!(calls[1].prompt.contains("\"text\": \"Why?\""));
    let sessions = value(&std::fs::read(cfg.path().join("tutor-sessions.json")).unwrap());
    assert_eq!(sessions[key.as_str()]["id"], "fresh-session");
    assert!(finished.log.unwrap().iter().any(|entry| {
        entry
            .text
            .contains("Could not continue the tutor session (empty answer)")
    }));
}

#[tokio::test]
async fn thread_write_error_fails_the_job() {
    let (dir, _) = build_library();
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    write_provider_config(cfg.path());
    seed_thread(dir.path());
    std::fs::write(
        dir.path().join("C/study/lessons/0001-a/threads.json"),
        "{ not json",
    )
    .unwrap();

    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let provider = ScriptedProviderCli::with_reply(Ok(reply("an answer")));
    let executor = runtime(app_state(dir.path()), &store, &hub, provider);

    let finished = executor.enqueue(job("thread.answer"));
    assert_eq!(finished.status, carrel_rs::jobs::JobStatus::Failed);
    assert!(
        finished
            .error
            .as_deref()
            .is_some_and(|error| !error.is_empty()),
        "the thread write error must reach the job"
    );
}

#[tokio::test]
async fn offline_job_uses_routed_metadata_and_zero_usage() {
    let (dir, _) = build_library();
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    std::fs::write(
        cfg.path().join("config.json"),
        r#"{"settings":{"provider":"claude"}}"#,
    )
    .unwrap();

    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let state = app_state(dir.path());
    let router = api::app_with_job_parts(
        state.clone(),
        web_dir(),
        hub.clone(),
        store.clone(),
        Arc::new(runtime(state, &store, &hub, Arc::new(OfflineProvider))),
    );

    let (status, body, _) = request(
        &router,
        "POST",
        "/api/jobs",
        JSON,
        r#"{"type":"lesson.create","course":"C","params":{"lesson":"0001-a"}}"#,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let created = value(&body);
    assert_eq!(created["status"], "done");
    assert_eq!(created["provider"], "claude");
    assert_eq!(created["model"], "opus");
    assert_eq!(created["tier"], "deep");
    assert!(created.get("effort").is_none());
    assert_eq!(created["usage"]["input_tokens"], 0);

    let (_, body, _) = request(&router, "GET", "/api/usage", &[], "").await;
    let usage = value(&body);
    assert_eq!(usage["by_provider"]["claude"]["jobs"], 1);
    assert_eq!(usage["by_provider"]["claude"]["input_tokens"], 0);
    assert!(usage["by_provider"].get("unknown").is_none());
}

#[tokio::test]
async fn reply_provider_does_not_move_the_lesson_tutor_session() {
    let (dir, _) = build_library();
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    std::fs::write(
        cfg.path().join("config.json"),
        r#"{"settings":{"provider":"claude"}}"#,
    )
    .unwrap();
    seed_thread(dir.path());

    let mut scripted = reply("an answer");
    scripted.provider = "codex".to_owned();
    scripted.model = "gpt-5".to_owned();
    scripted.session = "ses-real".to_owned();
    let provider = ScriptedProviderCli::with_reply(Ok(scripted));
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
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
    assert_eq!(
        job["provider"], "codex",
        "reply metadata still routes the job"
    );
    assert_eq!(provider.calls()[0].provider, "claude");

    let sessions = value(&std::fs::read(cfg.path().join("tutor-sessions.json")).unwrap());
    let key = tutor::key(&dir.path().canonicalize().unwrap().join("C"), "0001-a");
    assert_eq!(
        sessions[key.as_str()]["provider"],
        "claude",
        "the session belongs to the provider that answered the question"
    );
}

#[test]
fn cli_provider_maps_injected_runner_output_and_missing_binary() {
    struct FakeProbe;

    impl DetectProbe for FakeProbe {
        fn find(&self, id: &str) -> Option<PathBuf> {
            (id == "codex").then(|| PathBuf::from("C:/fake/codex.exe"))
        }

        fn version(&self, _bin: &Path) -> String {
            "1.2.3".to_owned()
        }

        fn models(&self, _id: &str) -> Vec<String> {
            Vec::new()
        }
    }

    struct FakeRunner;

    impl Runner for FakeRunner {
        fn run(
            &self,
            spec: Spec,
            emit: &mut dyn FnMut(Log),
        ) -> std::result::Result<RunResult, String> {
            assert_eq!(spec.provider, "codex");
            emit(Log::new("info", "started"));
            Ok(RunResult {
                text: "ready".to_owned(),
                structured: Some(json!({"ok": true})),
                session: "sess".to_owned(),
                model: "gpt-5".to_owned(),
                usage: Some(Usage {
                    input_tokens: 3,
                    output_tokens: 2,
                    ..Usage::default()
                }),
                usage_by_model: BTreeMap::from([(
                    "gpt-5".to_owned(),
                    Usage {
                        input_tokens: 3,
                        output_tokens: 2,
                        ..Usage::default()
                    },
                )]),
            })
        }
    }

    let provider = CliProvider::new(Arc::new(FakeRunner), Arc::new(FakeProbe));
    let reply = provider
        .run(ProviderRequest {
            kind: "text.polish".to_owned(),
            prompt: "Polish this".to_owned(),
            course: "C".to_owned(),
            provider: "codex".to_owned(),
            model: "gpt-5".to_owned(),
            session: "old".to_owned(),
            ..ProviderRequest::default()
        })
        .unwrap();
    assert_eq!(reply.text, "ready");
    assert_eq!(reply.structured.unwrap()["ok"], true);
    assert_eq!(reply.session, "sess");
    assert_eq!(reply.model, "gpt-5");
    assert_eq!(reply.usage.input_tokens, 3);
    assert_eq!(reply.usage_by_model.unwrap()["gpt-5"].output_tokens, 2);
    assert_eq!(reply.logs.len(), 1);
    assert_eq!(reply.logs[0].kind, "info");

    let missing = CliProvider::new(Arc::new(FakeRunner), Arc::new(OfflineProbe));
    let error = missing
        .run(ProviderRequest {
            provider: "codex".to_owned(),
            ..ProviderRequest::default()
        })
        .unwrap_err();
    assert_eq!(error, "Codex CLI not found");
}

#[tokio::test]
async fn async_enqueue_returns_queued_then_finishes_on_a_blocking_worker() {
    let (dir, _) = build_library();
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    let provider = ScriptedProviderCli::with_reply(Ok(reply("async ready")));
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let runtime = Arc::new(runtime(
        app_state(dir.path()),
        &store,
        &hub,
        provider.clone(),
    ));

    let queued = runtime.clone().enqueue_async(job("text.polish"));
    assert_eq!(queued.status, carrel_rs::jobs::JobStatus::Queued);
    let mut finished = None;
    for _ in 0..200 {
        if let Some(job) = store.get(&queued.id)
            && job.status == carrel_rs::jobs::JobStatus::Done
        {
            finished = Some(job);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    let finished = finished.expect("async job should finish");
    assert_eq!(finished.result.unwrap().summary, "async ready");
    assert_eq!(provider.calls().len(), 1);
}

#[tokio::test]
async fn wave7_classify_plan_icon_polish_grade_and_failover() {
    use carrel_rs::{exam, materials};

    let (dir, _) = build_library();
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    std::fs::write(
        cfg.path().join("config.json"),
        r#"{"settings":{"provider":"claude","fallbacks":{"fast":[{"provider":"codex","model":"gpt-5.4"}]}}}"#,
    )
    .unwrap();

    // Seed materials for classify & plan.
    let course_dir = dir.path().join("C");
    std::fs::write(course_dir.join("notes_week1.md"), "lecture summary").unwrap();
    std::fs::write(
        course_dir.join("study/materials.json"),
        r#"{"version":1,"rules":[],"files":{"notes_week1.md":{"size":15,"first":"2026-01-01T00:00:00Z","planned":false}}}"#,
    )
    .unwrap();

    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();

    // 1. materials.classify applies AI rules
    let mut classify_reply = reply("");
    classify_reply.structured = Some(json!({
        "rules": [{"path": "notes_week1.md", "role": "course", "why": "lecture summary"}],
        "summary": "classified 1 file"
    }));
    let p1 = ScriptedProviderCli::with_reply(Ok(classify_reply));
    let done =
        runtime(app_state(dir.path()), &store, &hub, p1.clone()).enqueue(job("materials.classify"));
    assert_eq!(
        done.status,
        carrel_rs::jobs::JobStatus::Done,
        "{:?}",
        done.error
    );
    assert_eq!(done.result.unwrap().summary, "classified 1 file");
    let mat = materials::load(&course_dir).unwrap();
    assert_eq!(materials::resolve(&mat.rules, "notes_week1.md").0, "course");
    assert!(p1.calls()[0].no_tools);
    assert!(!p1.calls()[0].schema.is_empty());

    // 2. course.plan marks truth files planned
    let p2 = ScriptedProviderCli::with_reply(Ok(reply("planned syllabus")));
    let done = runtime(app_state(dir.path()), &store, &hub, p2).enqueue(job("course.plan"));
    assert_eq!(
        done.status,
        carrel_rs::jobs::JobStatus::Done,
        "{:?}",
        done.error
    );
    assert!(materials::load(&course_dir).unwrap().files["notes_week1.md"].planned);

    // 3. icon.generate sanitizes SVG and text.polish cleans quotes/fences
    let svg = r#"```svg
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="9"/></svg>
```"#;
    let p3 =
        ScriptedProviderCli::with_replies(vec![Ok(reply(svg)), Ok(reply("\"Refined draft.\""))]);
    let rt3 = runtime(app_state(dir.path()), &store, &hub, p3.clone());
    let mut icon_j = job("icon.generate");
    icon_j
        .params
        .insert("title".to_owned(), json!("Algorithms"));
    let icon_done = rt3.enqueue(icon_j);
    assert_eq!(
        icon_done.status,
        carrel_rs::jobs::JobStatus::Done,
        "{:?}",
        icon_done.error
    );
    assert!(icon_done.result.unwrap().summary.starts_with("<svg "));

    let mut polish_j = job("text.polish");
    polish_j
        .params
        .insert("text".to_owned(), json!("draft line"));
    let polish_done = rt3.enqueue(polish_j);
    assert_eq!(
        polish_done.status,
        carrel_rs::jobs::JobStatus::Done,
        "{:?}",
        polish_done.error
    );
    assert_eq!(polish_done.result.unwrap().summary, "Refined draft.");
    assert!(!p3.calls()[0].system_prompt.is_empty());

    // 4. exam.grade handles Codex strict schema & provider failover on usage limit
    let exam_store = exam::Store::new(course_dir.join("study/exam"), "C".into(), "en".into());
    std::fs::create_dir_all(exam_store.attempts_dir()).unwrap();
    let attempt_id = "att-wave7";
    let attempt = exam::Attempt {
        id: attempt_id.to_owned(),
        course: "C".to_owned(),
        status: carrel_rs::exam::AttemptStatus::Submitted,
        items: vec![exam::Item {
            n: 1,
            concept: "c1".to_owned(),
            points: 2.0,
            q: json!({"format":"short","prompt":"Define Paxos.","rubric":[{"id":"r1","pts":2.0,"point":"quorum"}]}),
            answer: json!({"text":"quorum consensus"}),
            ..exam::Item::default()
        }],
        ..exam::Attempt::default()
    };
    exam_store.save_attempt(&attempt).unwrap();

    let mut codex_grade = reply("");
    codex_grade.provider = "codex".to_owned();
    codex_grade.structured = Some(json!({
        "answers": [],
        "items": [{"n": "1", "points": [{"id": "r1", "award": 1, "evidence": "quorum", "comment": "ok"}], "feedback": "good", "contest_resolution": ""}],
        "misconceptions": [],
        "summary": "Graded cleanly."
    }));
    let p4 = ScriptedProviderCli::with_replies(vec![
        Err("usage limit exceeded".to_owned()),
        Ok(codex_grade),
    ]);
    let mut grade_j = job("exam.grade");
    grade_j
        .params
        .insert("attempt".to_owned(), json!(attempt_id));
    let grade_done = runtime(app_state(dir.path()), &store, &hub, p4.clone()).enqueue(grade_j);
    assert_eq!(
        grade_done.status,
        carrel_rs::jobs::JobStatus::Done,
        "{:?}",
        grade_done.error
    );
    assert_eq!(grade_done.result.unwrap().summary, "Graded cleanly.");
    assert_eq!(p4.calls().len(), 2);
    assert_eq!(p4.calls()[0].provider, "claude");
    assert_eq!(p4.calls()[1].provider, "codex");
    assert_eq!(
        exam_store.load_attempt(attempt_id).unwrap().status,
        carrel_rs::exam::AttemptStatus::Graded
    );
    carrel_rs::agent::fallback::clear_pause("claude");
}

#[tokio::test]
async fn wave7_materials_digest_vision_batch_updates_digest_and_pending() {
    use carrel_rs::{digest, pdf};

    let (dir, _) = build_library();
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    let _reset = PauseReset;
    carrel_rs::agent::fallback::clear_pause("claude");
    let course_dir = dir.path().join("C");
    std::fs::write(course_dir.join("slides.pdf"), b"%PDF-1.4\nfake").unwrap();

    let mut vision_reply = reply("described figure");
    vision_reply.structured = Some(json!({
        "pages": [{"page": 2, "figures": ["State machine diagram from A to B"], "text": "No-text slide OCR"}],
        "summary": "1 page updated"
    }));
    let provider = ScriptedProviderCli::with_reply(Ok(vision_reply));
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let rt = runtime(app_state(dir.path()), &store, &hub, provider.clone()).with_pdf_factory(
        Arc::new(|_| {
            Arc::new(
                pdf::ScriptedPdfEngine::new()
                    .with_pages(
                        "slides.pdf",
                        vec![
                            pdf::Page {
                                n: 1,
                                text: "Introduction text that exceeds the minimum text length threshold cleanly.".to_owned(),
                                ..pdf::Page::default()
                            },
                            pdf::Page {
                                n: 2,
                                text: String::new(),
                                boxes: vec![pdf::BBox {
                                    l: 0.1,
                                    b: 0.1,
                                    r: 0.9,
                                    t: 0.8,
                                }],
                                ..pdf::Page::default()
                            },
                        ],
                    )
                    .with_png("slides.pdf", 2, vec![137, 80, 78, 71, 13, 10, 26, 10]),
            )
        }),
    );

    let mut j = job("materials.digest");
    j.params.insert("file".to_owned(), json!("slides.pdf"));
    let done = rt.enqueue(j);
    assert_eq!(
        done.status,
        carrel_rs::jobs::JobStatus::Done,
        "{:?}",
        done.error
    );
    let md = std::fs::read_to_string(course_dir.join("study/digest/slides.pdf.md")).unwrap();
    assert!(md.contains("No-text slide OCR"), "{md}");
    assert!(
        md.contains("> Figure: State machine diagram from A to B"),
        "{md}"
    );
    let ix = digest::load(&course_dir.join("study"));
    assert!(ix.files["slides.pdf"].figures_pending.is_empty());
    assert!(
        !course_dir
            .join("study/digest/.figures")
            .join(&done.id)
            .exists()
    );
    assert_eq!(provider.calls().len(), 1);
}

#[tokio::test]
async fn wave7_tutor_diagrams_render_repair_and_drop_broken_blocks() {
    let (dir, _) = build_library();
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    write_provider_config(dir.path());
    seed_thread(dir.path());

    let valid_fig = r#"{"version":1,"engine":"plot","title":{"en":"Speedup"},"spec":{"x":{"min":0,"max":4},"y":{"min":0,"max":8},"curves":[{"id":"f","expr":"2*x"}]}}"#;
    let first_reply = format!(
        "First look:\n```fig\n{valid_fig}\n```\nBroken plot:\n```fig\nnot-json\n```\nSecond broken:\n```fig\nalso-broken\n```\nEnd."
    );
    let fixed_fig = r#"{"version":1,"engine":"plot","title":{"en":"Repaired"},"spec":{"x":{"min":0,"max":2},"y":{"min":0,"max":4},"curves":[{"id":"g","expr":"x*x"}]}}"#;
    let repair_reply = format!("```fig\n{fixed_fig}\n```");

    let provider =
        ScriptedProviderCli::with_replies(vec![Ok(reply(&first_reply)), Ok(reply(&repair_reply))]);
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let rt = runtime(app_state(dir.path()), &store, &hub, provider.clone());

    let mut j = job("thread.answer");
    j.params.insert("lesson".to_owned(), json!("0001-a"));
    j.params.insert("thread".to_owned(), json!("t-test"));
    let done = rt.enqueue(j);
    assert_eq!(
        done.status,
        carrel_rs::jobs::JobStatus::Done,
        "{:?}",
        done.error
    );
    assert_eq!(provider.calls().len(), 2);

    let ddir = dir.path().join("C/study/lessons/0001-a/diagrams");
    assert!(ddir.join("t-test-1.fig.json").is_file());
    assert!(ddir.join("t-test-1.svg").is_file());
    assert!(ddir.join("t-test-2.fig.json").is_file());
    assert!(ddir.join("t-test-2.svg").is_file());
    assert!(!ddir.join("t-test-3.fig.json").exists());
    assert!(!ddir.join("t-test-3.svg").exists());

    let result = done.result.unwrap();
    assert!(
        result
            .changed
            .contains(&"study/lessons/0001-a/diagrams/t-test-1.svg".to_owned())
    );
    assert!(
        result
            .changed
            .contains(&"study/lessons/0001-a/diagrams/t-test-2.svg".to_owned())
    );

    let threads: Value = serde_json::from_str(
        &std::fs::read_to_string(dir.path().join("C/study/lessons/0001-a/threads.json")).unwrap(),
    )
    .unwrap();
    let answer = threads["threads"][0]["messages"][1]["text"]
        .as_str()
        .unwrap();
    assert!(answer.contains(r#""src":"t-test-1""#), "{answer}");
    assert!(answer.contains(r#""src":"t-test-2""#), "{answer}");
    assert!(!answer.contains("also-broken"), "{answer}");
    assert!(!answer.contains("not-json"), "{answer}");
}

#[tokio::test]
async fn p0_collect_job_docs_includes_mission_and_syllabus() {
    let (dir, _) = build_library();
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    write_provider_config(cfg.path());
    let study = dir.path().join("C/study");
    std::fs::write(study.join("mission.md"), "Master distributed systems.").unwrap();
    std::fs::write(study.join("syllabus.json"), r#"{"modules":[]}"#).unwrap();

    let provider = ScriptedProviderCli::with_reply(Ok(reply("plan ready")));
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let rt = runtime(app_state(dir.path()), &store, &hub, provider.clone());

    let done = rt.enqueue(job("course.plan"));
    assert_eq!(
        done.status,
        carrel_rs::jobs::JobStatus::Done,
        "{:?}",
        done.error
    );
    let sent = &provider.calls()[0].prompt;
    assert!(
        sent.contains("Master distributed systems."),
        "collect_job_docs must include mission.md: {sent}"
    );
    assert!(
        sent.contains("Mission (`mission.md`)"),
        "expected mission block header: {sent}"
    );
}

#[tokio::test]
async fn p0_real_cli_empty_session_does_not_save_fake_offline_id() {
    let (dir, _) = build_library();
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    write_provider_config(cfg.path());
    seed_thread(dir.path());

    let mut scripted = reply("answer without session id");
    scripted.session = String::new();
    let provider = ScriptedProviderCli::with_reply(Ok(scripted));
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let rt = runtime(app_state(dir.path()), &store, &hub, provider);

    let done = rt.enqueue(job("thread.answer"));
    assert_eq!(
        done.status,
        carrel_rs::jobs::JobStatus::Done,
        "{:?}",
        done.error
    );
    assert!(
        !cfg.path().join("tutor-sessions.json").exists(),
        "must not persist fake offline-{{jid}} session id"
    );
}

#[tokio::test]
async fn p0_live_log_streaming_emits_sse_and_merges_into_get() {
    struct StreamingProvider;
    impl ProviderCli for StreamingProvider {
        fn run(&self, _req: ProviderRequest) -> Result<ProviderReply, String> {
            Err("should use run_streaming".to_owned())
        }
        fn run_streaming(
            &self,
            _req: ProviderRequest,
            on_log: &mut carrel_rs::jobexec::LogSink<'_>,
        ) -> Result<ProviderReply, String> {
            on_log(ProviderLog::new("tool", "Read slides.pdf"));
            Ok(reply("streamed"))
        }
    }

    let (dir, _) = build_library();
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    write_provider_config(cfg.path());

    let hub = Arc::new(EventHub::default());
    let mut rx = hub.subscribe();
    let store = JobStore::default();
    let rt = runtime(
        app_state(dir.path()),
        &store,
        &hub,
        Arc::new(StreamingProvider),
    );

    let done = rt.enqueue(job("bank.build"));
    assert_eq!(
        done.status,
        carrel_rs::jobs::JobStatus::Done,
        "{:?}",
        done.error
    );
    let emitted = events(&mut rx);
    assert!(
        emitted.iter().any(|e| {
            e["type"] == "job.log" && e["id"] == done.id && e["entry"]["text"] == "Read slides.pdf"
        }),
        "expected live job.log SSE frame, got {emitted:?}"
    );
    let saved = store.get(&done.id).unwrap();
    assert!(
        saved
            .log
            .unwrap_or_default()
            .iter()
            .any(|l| l.text == "Read slides.pdf")
    );
}

#[tokio::test]
async fn p0_materials_digest_continues_multi_batch_via_enqueue_async() {
    use carrel_rs::digest;
    use carrel_rs::pdf;

    let (dir, _) = build_library();
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    write_provider_config(cfg.path());
    let course_dir = dir.path().join("C");
    std::fs::write(course_dir.join("slides.pdf"), b"%PDF-1.4\nmulti").unwrap();

    // 14 distinct figure pages -> batch 1 (1..=12), continuation batch 2 (13..=14).
    let mut engine = pdf::ScriptedPdfEngine::new();
    let pages: Vec<pdf::Page> = (1..=14)
        .map(|n| pdf::Page {
            n,
            text: String::new(),
            boxes: vec![pdf::BBox {
                l: 0.05,
                b: 0.05,
                r: 0.4 + (n as f64) * 0.04,
                t: 0.4 + (n as f64) * 0.04,
            }],
            ..pdf::Page::default()
        })
        .collect();
    engine = engine.with_pages("slides.pdf", pages);
    for n in 1..=14 {
        engine = engine.with_png("slides.pdf", n, vec![137, 80, 78, 71, 13, 10, 26, 10]);
    }
    let engine = Arc::new(engine);

    let batch1_pages: Vec<Value> = (1..=12)
        .map(|n| json!({"page": n, "figures": [format!("Fig {n}")], "text": format!("Text {n}")}))
        .collect();
    let batch2_pages: Vec<Value> = (13..=14)
        .map(|n| json!({"page": n, "figures": [format!("Fig {n}")], "text": format!("Text {n}")}))
        .collect();
    let mut r1 = reply("batch1");
    r1.structured = Some(json!({ "pages": batch1_pages }));
    let mut r2 = reply("batch2");
    r2.structured = Some(json!({ "pages": batch2_pages }));
    let provider = ScriptedProviderCli::with_replies(vec![Ok(r1), Ok(r2)]);

    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let rt = Arc::new(
        JobRuntime::new(app_state(dir.path()), store.clone(), hub, provider.clone())
            .with_pdf_factory(Arc::new(move |_| engine.clone())),
    );

    let mut j = job("materials.digest");
    j.params.insert("file".to_owned(), json!("slides.pdf"));
    let first = rt.clone().enqueue_async(j);

    // Wait for both batches to finish.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        let ix = digest::load(&course_dir.join("study"));
        if let Some(entry) = ix.files.get("slides.pdf")
            && entry.figures_pending.is_empty()
            && provider.calls().len() == 2
        {
            break;
        }
        if store
            .get(&first.id)
            .is_some_and(|j| j.status == carrel_rs::jobs::JobStatus::Failed)
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }

    assert_eq!(
        provider.calls().len(),
        2,
        "continuation job must actually execute batch 2 (first={:?})",
        store.get(&first.id)
    );
    let md = std::fs::read_to_string(course_dir.join("study/digest/slides.pdf.md")).unwrap();
    assert!(md.contains("> Figure: Fig 1"), "batch 1 preserved: {md}");
    assert!(md.contains("> Figure: Fig 14"), "batch 2 written: {md}");
    let ix = digest::load(&course_dir.join("study"));
    assert!(ix.files["slides.pdf"].figures_pending.is_empty());
    let status = digest::status_for(&course_dir, &["slides.pdf".to_owned()]).unwrap();
    assert_eq!(status[0].state, "ready");
    assert_eq!(
        store.get(&first.id).unwrap().status,
        carrel_rs::jobs::JobStatus::Done
    );
}

#[tokio::test]
async fn p0_failover_clears_previous_provider_model_and_skips_when_cancelled() {
    let (dir, _) = build_library();
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    let _reset = PauseReset;
    carrel_rs::agent::fallback::clear_pause("claude");
    carrel_rs::agent::fallback::clear_pause("codex");
    std::fs::write(
        cfg.path().join("config.json"),
        r#"{"settings":{"provider":"claude","fallbacks":{"balanced":[{"provider":"codex","model":""}]}}}"#,
    )
    .unwrap();

    let provider = ScriptedProviderCli::with_replies(vec![
        Err("usage limit reached".to_owned()),
        Ok(reply("ok from codex")),
    ]);
    let hub = Arc::new(EventHub::default());
    let store = JobStore::default();
    let rt = runtime(app_state(dir.path()), &store, &hub, provider.clone());

    let mut j = job("bank.build");
    j.provider = "claude".to_owned();
    j.model = "sonnet".to_owned();
    let done = rt.enqueue(j);
    assert_eq!(
        done.status,
        carrel_rs::jobs::JobStatus::Done,
        "{:?}",
        done.error
    );
    let calls = provider.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].provider, "claude");
    assert_eq!(calls[0].model, "sonnet");
    assert_eq!(calls[1].provider, "codex");
    assert_eq!(
        calls[1].model, "",
        "must not leak claude model 'sonnet' into codex on failover"
    );
    carrel_rs::agent::fallback::clear_pause("claude");
}

#[tokio::test]
async fn live_usage_sse_and_failover_activity_are_emitted() {
    struct UsageProvider;
    impl ProviderCli for UsageProvider {
        fn run(&self, _req: ProviderRequest) -> Result<ProviderReply, String> {
            Err("use streaming".to_owned())
        }

        fn run_streaming_with_usage(
            &self,
            req: ProviderRequest,
            on_log: &mut carrel_rs::jobexec::LogSink<'_>,
            on_usage: &mut carrel_rs::jobexec::UsageSink<'_>,
        ) -> Result<ProviderReply, String> {
            if req.provider == "claude" {
                return Err("rate limit exceeded (429)".to_owned());
            }
            on_log(ProviderLog {
                kind: "thinking".into(),
                text: "part 1 ".into(),
                detail: Some(carrel_rs::agent::ActivityDetail::Thinking {
                    delta: true,
                    duration_ms: None,
                }),
            });
            on_log(ProviderLog {
                kind: "thinking".into(),
                text: "part 2".into(),
                detail: Some(carrel_rs::agent::ActivityDetail::Thinking {
                    delta: true,
                    duration_ms: None,
                }),
            });
            on_usage(carrel_rs::jobs::JobUsage {
                input_tokens: 42,
                output_tokens: 11,
                cache_read_tokens: Some(7),
                duration_ms: Some(123),
                ..Default::default()
            });
            Ok(reply("recovered on codex"))
        }
    }

    let (dir, _) = build_library();
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    let _reset = PauseReset;
    carrel_rs::agent::fallback::clear_pause("claude");
    carrel_rs::agent::fallback::clear_pause("codex");
    write_provider_config(cfg.path());

    let hub = Arc::new(EventHub::default());
    let mut rx = hub.subscribe();
    let store = JobStore::default();
    let rt = runtime(app_state(dir.path()), &store, &hub, Arc::new(UsageProvider));

    let mut j = job("bank.build");
    j.provider = "claude".to_owned();
    j.model = "sonnet".to_owned();
    let done = rt.enqueue(j);
    assert_eq!(
        done.status,
        carrel_rs::jobs::JobStatus::Done,
        "{:?}",
        done.error
    );

    let emitted = events(&mut rx);
    assert!(
        emitted.iter().any(|e| {
            e["type"] == "job.log"
                && e["id"] == done.id
                && e["entry"]["activity"] == "failover"
                && e["entry"]["from_provider"] == "claude"
                && e["entry"]["to_provider"] == "codex"
        }),
        "expected structured failover activity SSE frame, got {emitted:?}"
    );
    assert!(
        emitted.iter().any(|e| {
            e["type"] == "job" && e["job"]["id"] == done.id && e["job"]["provider"] == "codex"
        }),
        "expected updated job snapshot SSE on failover, got {emitted:?}"
    );
    assert!(
        emitted.iter().any(|e| {
            e["type"] == "job.usage"
                && e["id"] == done.id
                && e["usage"]["input_tokens"] == 42
                && e["usage"]["output_tokens"] == 11
                && e["usage"]["cache_read_tokens"] == 7
                && e["usage"]["elapsed_ms"] == 123
        }),
        "expected live job.usage SSE frame, got {emitted:?}"
    );
    assert!(
        emitted.iter().any(|e| {
            e["type"] == "job.log"
                && e["id"] == done.id
                && e["entry"]["activity"] == "thinking"
                && e["entry"]["delta"] == true
                && e["entry"]["text"] == "part 1 part 2"
        }),
        "expected coalesced thinking delta SSE frame, got {emitted:?}"
    );
    carrel_rs::agent::fallback::clear_pause("claude");
}

#[tokio::test]
async fn get_app_redacts_http_api_key_and_exposes_has_key() {
    let (dir, _) = build_library();
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    let secret = "sk-live-secret-99999";
    std::fs::write(
        cfg.path().join("config.json"),
        serde_json::json!({
            "settings": {
                "provider": "claude",
                "http_endpoint": "http://127.0.0.1:11434/v1",
                "http_api_key": secret,
                "http_model": "llama-test"
            }
        })
        .to_string(),
    )
    .unwrap();
    let state = app_state(dir.path());
    let router = api::app(state, web_dir());
    let (status, body, _) = request(&router, "GET", "/api/app", &[], "").await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let raw = String::from_utf8_lossy(&body);
    assert!(
        !raw.contains(secret),
        "http_api_key must never appear in GET /api/app"
    );
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert!(v["settings"].get("http_api_key").is_none());
    assert_eq!(v["settings"]["http_has_key"], true);
}

/// Writes a lesson the way an agent does: straight to disk, unreported.
struct WritingProvider {
    study: PathBuf,
    outcome: Result<ProviderReply, String>,
    requests: Mutex<Vec<ProviderRequest>>,
}

impl ProviderCli for WritingProvider {
    fn run(&self, request: ProviderRequest) -> Result<ProviderReply, String> {
        self.requests.lock().unwrap().push(request);
        for lesson in ["0090-other", "0091-mine"] {
            let dir = self.study.join("lessons").join(lesson);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("lesson.en.md"), "# New").unwrap();
        }
        self.outcome.clone()
    }
}

#[tokio::test]
async fn files_the_agent_wrote_refresh_pages_even_when_the_job_fails() {
    let cfg = tempfile::tempdir().unwrap();
    let _env = ConfigEnv::set(cfg.path());
    let _reset = PauseReset;
    std::fs::write(
        cfg.path().join("config.json"),
        r#"{"settings":{"provider":"codex","agent_commands":"all"}}"#,
    )
    .unwrap();
    let mut done = reply("written");
    done.changed = vec!["lessons/0091-mine/lesson.en.md".to_owned()];
    for (outcome, first) in [
        (Ok(done), "lessons/0091-mine/lesson.en.md"),
        (Err("boom".to_owned()), "lessons/0090-other/lesson.en.md"),
    ] {
        let failed = outcome.is_err();
        let (dir, _) = build_library();
        let hub = Arc::new(EventHub::default());
        let mut rx = hub.subscribe();
        let store = JobStore::default();
        let provider = Arc::new(WritingProvider {
            study: dir.path().join("C/study"),
            outcome,
            requests: Mutex::new(Vec::new()),
        });
        let finished = runtime(app_state(dir.path()), &store, &hub, provider.clone())
            .enqueue(job("lesson.create"));
        assert_eq!(finished.error.is_some(), failed);
        assert!(provider.requests.lock().unwrap()[0].allow_commands);
        let changed = finished.result.unwrap().changed;
        assert_eq!(changed.len(), 2, "{changed:?}");
        assert_eq!(changed[0], first);
        let emitted = events(&mut rx);
        for lesson in ["0090-other", "0091-mine"] {
            assert!(
                emitted
                    .contains(&json!({"type":"changed","course":"C","what":"lesson","id":lesson}))
            );
        }
    }
}
