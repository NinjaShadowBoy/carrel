//! Job queue routes. This slice queues jobs in-process; no provider CLI runs.

use crate::api::event_hub::EventHub;
use crate::api::lifecycle_routes::{DeleteQuery, DeleteResponse};
use crate::app::AppState;
use crate::config::Config;
use crate::fsutil::{self, check_rel, valid_name};
use crate::model::{
    AGENT_JOB_TYPES, JOB_TYPES, codex_effort_for, default_model_for, default_tier_for,
    valid_provider,
};
use crate::procutil::CancelToken;
use crate::schema;
use axum::{
    Json,
    extract::rejection::JsonRejection,
    extract::{Path, Query, State},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};

use super::{ApiError, DependentRef};

/// Go's `Settings.RouteFor` + `startJob`: resolve the provider, model, tier and
/// effort a job runs with, so an offline reply does not leave them `unknown`.
pub(crate) fn apply_route(job: &mut Job) {
    let settings = Config::load().settings;
    let setting = |key: &str| settings.get(key).and_then(Value::as_str).unwrap_or("");
    let single_model = setting("model");
    let tier = if single_model.is_empty() {
        let configured = settings
            .get("tiers")
            .and_then(Value::as_object)
            .and_then(|tiers| tiers.get(&job.kind))
            .and_then(Value::as_str)
            .unwrap_or("");
        let default = default_tier_for(&job.kind);
        if matches!(configured, "fast" | "balanced" | "deep") {
            configured
        } else {
            default
        }
    } else {
        ""
    };
    let provider = if single_model.is_empty() {
        settings
            .get("tier_providers")
            .and_then(Value::as_object)
            .and_then(|providers| providers.get(tier))
            .and_then(Value::as_str)
            .filter(|provider| valid_provider(provider))
            .unwrap_or_else(|| setting("provider"))
    } else {
        setting("provider")
    };
    if job.provider.is_empty() {
        job.provider = provider.to_owned();
    }
    if job.model.is_empty() {
        job.model = if single_model.is_empty() {
            settings
                .get("tier_models")
                .and_then(Value::as_object)
                .and_then(|models| models.get(provider))
                .and_then(Value::as_object)
                .and_then(|models| models.get(tier))
                .and_then(Value::as_str)
                .filter(|model| !model.is_empty())
                .unwrap_or_else(|| default_model_for(provider, tier))
                .to_owned()
        } else {
            single_model.to_owned()
        };
    }
    if job.tier.is_none() && !tier.is_empty() {
        job.tier = Some(tier.to_owned());
    }
    if job.effort.is_none() && provider == "codex" && !tier.is_empty() {
        job.effort = Some(codex_effort_for(tier).to_owned());
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct JobRequest {
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub course: String,
    #[serde(default)]
    pub params: Map<String, Value>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct JobResult {
    pub summary: String,
    pub changed: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct JobLogEntry {
    pub t: String,
    pub kind: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct JobUsage {
    pub input_tokens: i64,
    pub output_tokens: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_write_tokens: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached_output: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turns: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub llm_trips: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_estimated: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagrams_rendered: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagrams_redrawn: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lessons_in_syllabus: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jobs: Option<i64>,
}

impl JobUsage {
    pub fn add_from(&mut self, src: &Self) {
        self.input_tokens += src.input_tokens;
        self.output_tokens += src.output_tokens;
        macro_rules! add {
            ($field:ident) => {
                if let Some(value) = src.$field {
                    self.$field = Some(self.$field.unwrap_or(0) + value);
                }
            };
        }
        add!(cache_read_tokens);
        add!(cache_write_tokens);
        add!(cached_output);
        add!(turns);
        add!(llm_trips);
        add!(tool_calls);
        add!(duration_ms);
        add!(diagrams_rendered);
        add!(diagrams_redrawn);
        add!(lessons_in_syllabus);
        add!(jobs);
        if let Some(value) = src.cost_usd {
            self.cost_usd = Some(self.cost_usd.unwrap_or(0.0) + value);
        }
        if src.cost_estimated == Some(true) {
            self.cost_estimated = Some(true);
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Job {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub course: String,
    pub params: Map<String, Value>,
    pub title: String,
    pub status: String,
    pub created: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished: Option<String>,
    pub provider: String,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<JobResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log: Option<Vec<JobLogEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<JobUsage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_by_provider: Option<BTreeMap<String, JobUsage>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_by_model: Option<BTreeMap<String, JobUsage>>,
}

impl Job {
    pub fn new(
        kind: impl Into<String>,
        course: impl Into<String>,
        title: impl Into<String>,
        params: Map<String, Value>,
    ) -> Self {
        Self {
            kind: kind.into(),
            course: course.into(),
            title: title.into(),
            params,
            ..Self::default()
        }
    }
}

static JOB_COUNTER: AtomicU64 = AtomicU64::new(0);

pub use crate::timeutil::now_iso;

pub(crate) fn new_job_id() -> String {
    let stamp = now_iso();
    let compact: String = stamp
        .chars()
        .filter(|c| c.is_ascii_digit())
        .take(15)
        .collect();
    let sequence = JOB_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("j-{compact}-{:04x}", sequence & 0xffff)
}

/// The seam behind the handlers: swapping this for a provider-backed executor
/// is the only change needed to run real jobs. It never shells out today.
pub trait JobExecutor: Send + Sync {
    fn enqueue(&self, job: Job) -> Job;
}

#[derive(Clone, Default)]
pub struct JobStore {
    jobs: Arc<Mutex<Vec<Job>>>,
    store_path: Arc<Option<PathBuf>>,
    /// Serializes disk writes so concurrent mutations never overwrite newer
    /// snapshots with older ones. Lock ordering: ALWAYS `persist_lock` -> `jobs`.
    persist_lock: Arc<Mutex<()>>,
    /// In-memory live log lines streamed while a job is running (leaf lock).
    /// Flushed into `jobs` / `store.json` only on lifecycle transitions.
    live_logs: Arc<Mutex<HashMap<String, Vec<JobLogEntry>>>>,
    /// Cooperative cancel tokens for active jobs (leaf lock).
    cancel_tokens: Arc<Mutex<HashMap<String, CancelToken>>>,
}

const MAX_PERSISTED_JOBS: usize = 500;
const MAX_LIVE_LOG_ENTRIES: usize = 2000;

#[derive(Serialize)]
struct PersistedJobsRef<'a> {
    schema_version: u32,
    jobs: &'a [Job],
}

fn is_active_status(status: &str) -> bool {
    matches!(status, "queued" | "running")
}

/// Keep every active job plus the newest `MAX_PERSISTED_JOBS` finished jobs so
/// the in-memory store stays bounded without ever evicting a live job.
fn prune_locked(jobs: &mut Vec<Job>) {
    let mut finished_seen = 0usize;
    jobs.retain(|job| {
        if is_active_status(&job.status) {
            true
        } else {
            finished_seen += 1;
            finished_seen <= MAX_PERSISTED_JOBS
        }
    });
}

impl JobStore {
    /// Open a persistent job store on disk, checking schema version, backing up
    /// corrupted JSON, and marking leftover active jobs as failed ("app restarted").
    pub fn open(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let mut loaded: Vec<Job> = Vec::new();
        let mut writable = true;
        if path.is_file() {
            match schema::load_checked_json(&path, true) {
                Ok(Some(doc)) => {
                    if let Some(arr) = doc.get("jobs").and_then(Value::as_array) {
                        for item in arr {
                            if let Ok(job) = serde_json::from_value::<Job>(item.clone()) {
                                loaded.push(job);
                            }
                        }
                    }
                }
                Ok(None) => {}
                Err(fsutil::FsError::NewerSchema {
                    found, supported, ..
                }) => {
                    tracing::warn!(
                        path = %path.display(),
                        found,
                        supported,
                        "jobs store schema is newer than supported; leaving untouched"
                    );
                    writable = false;
                }
                Err(err) => {
                    let backup = fsutil::backup_corrupt_file(&path);
                    tracing::warn!(
                        path = %path.display(),
                        error = %err,
                        backup = ?backup,
                        "jobs store corrupted; backed up and starting clean"
                    );
                }
            }
        }
        let now = now_iso();
        let mut recovered = 0usize;
        for job in &mut loaded {
            if is_active_status(&job.status) {
                job.status = "failed".to_owned();
                job.finished = Some(now.clone());
                job.error = Some("app restarted".to_owned());
                recovered += 1;
            }
        }
        prune_locked(&mut loaded);
        let store = Self {
            jobs: Arc::new(Mutex::new(loaded)),
            store_path: Arc::new(writable.then_some(path)),
            persist_lock: Arc::new(Mutex::new(())),
            live_logs: Arc::new(Mutex::new(HashMap::new())),
            cancel_tokens: Arc::new(Mutex::new(HashMap::new())),
        };
        if recovered > 0 {
            tracing::info!(recovered, "marked interrupted jobs after restart");
            store.persist_current();
        }
        store
    }

    fn persist_current(&self) {
        let Some(path) = self.store_path.as_ref() else {
            return;
        };
        let _persist_guard = self.persist_lock.lock().unwrap_or_else(|e| e.into_inner());
        let serialized = {
            let jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
            let payload = PersistedJobsRef {
                schema_version: schema::CURRENT_SCHEMA_VERSION,
                jobs: &jobs,
            };
            serde_json::to_vec_pretty(&payload)
        };
        match serialized {
            Ok(bytes) => {
                if let Err(err) = fsutil::write_atomic(path, &bytes) {
                    tracing::warn!(path = %path.display(), error = %err, "failed to persist jobs store");
                }
            }
            Err(err) => {
                tracing::warn!(path = %path.display(), error = %err, "failed to serialize jobs store");
            }
        }
    }

    pub fn insert(&self, job: Job) {
        {
            let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
            jobs.insert(0, job);
            prune_locked(&mut jobs);
        }
        self.persist_current();
    }

    pub fn list(&self) -> Vec<Job> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .take(100)
            .cloned()
            .map(|mut job| {
                job.log = None;
                job
            })
            .collect()
    }

    /// Append one log entry to the in-memory live buffer without touching `store.json`.
    pub fn append_live_log(&self, id: &str, entry: JobLogEntry) {
        let mut logs = self.live_logs.lock().unwrap_or_else(|e| e.into_inner());
        let buf = logs.entry(id.to_owned()).or_default();
        buf.push(entry);
        if buf.len() > MAX_LIVE_LOG_ENTRIES {
            buf.drain(..buf.len() - MAX_LIVE_LOG_ENTRIES);
        }
    }

    /// Drain buffered live logs for `id` so callers can flush them on a lifecycle transition.
    pub fn drain_live_logs(&self, id: &str) -> Vec<JobLogEntry> {
        self.live_logs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id)
            .unwrap_or_default()
    }

    /// Snapshot buffered live logs for `id` without removing them.
    pub fn live_logs_for(&self, id: &str) -> Vec<JobLogEntry> {
        self.live_logs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
            .unwrap_or_default()
    }

    /// Register (or return) the cooperative cancel token for `id`. If the job
    /// is already marked `cancelled`, the returned token is pre-cancelled.
    pub fn register_cancel(&self, id: &str) -> CancelToken {
        let already_cancelled = self
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|j| j.id == id && j.status == "cancelled");
        let token = self
            .cancel_tokens
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(id.to_owned())
            .or_default()
            .clone();
        if already_cancelled {
            token.cancel();
        }
        token
    }

    /// Signal the cancel token for `id`, if one is registered.
    pub fn signal_cancel(&self, id: &str) {
        if let Some(token) = self
            .cancel_tokens
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
        {
            token.cancel();
        }
    }

    /// Remove the cancel token for `id` after the job completes.
    pub fn remove_cancel(&self, id: &str) {
        self.cancel_tokens
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
    }

    /// True when the job's status is `cancelled` or its cancel token is triggered.
    pub fn is_cancelled(&self, id: &str) -> bool {
        let tok_cancelled = self
            .cancel_tokens
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .is_some_and(CancelToken::is_cancelled);
        if tok_cancelled {
            return true;
        }
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|j| j.id == id && j.status == "cancelled")
    }

    /// Active (`queued` or `running`) jobs belonging to `course`.
    pub fn active_for_course(&self, course: &str) -> Vec<Job> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|job| {
                job.course == course && matches!(job.status.as_str(), "queued" | "running")
            })
            .cloned()
            .collect()
    }

    /// Every active (`queued` or `running`) job across the store.
    pub fn active_all(&self) -> Vec<Job> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|job| matches!(job.status.as_str(), "queued" | "running"))
            .cloned()
            .collect()
    }

    /// Cancel one job by id and broadcast a `job` SSE snapshot.
    pub fn cancel_by_id(&self, id: &str, hub: &EventHub) -> Option<Job> {
        let pending_logs = self.drain_live_logs(id);
        let mut job = self.update(id, |job| {
            if !pending_logs.is_empty() {
                let log = job.log.get_or_insert_with(Vec::new);
                log.extend(pending_logs);
                if log.len() > MAX_LIVE_LOG_ENTRIES {
                    log.drain(..log.len() - MAX_LIVE_LOG_ENTRIES);
                }
            }
            if matches!(job.status.as_str(), "queued" | "running") {
                job.status = "cancelled".to_owned();
                job.finished = Some(now_iso());
                job.error = Some("cancelled".to_owned());
            }
        })?;
        self.signal_cancel(id);
        job.log = None;
        hub.publish(json!({ "type": "job", "job": job }));
        Some(job)
    }

    /// Cancel every active job for `course` and broadcast SSE updates.
    pub fn cancel_for_course(&self, course: &str, hub: &EventHub) -> usize {
        let active: Vec<String> = self
            .active_for_course(course)
            .into_iter()
            .map(|j| j.id)
            .collect();
        let count = active.len();
        for id in active {
            self.cancel_by_id(&id, hub);
        }
        count
    }

    /// Cancel every active job in the store and broadcast SSE updates.
    pub fn cancel_all(&self, hub: &EventHub) -> usize {
        let active: Vec<String> = self.active_all().into_iter().map(|j| j.id).collect();
        let count = active.len();
        for id in active {
            self.cancel_by_id(&id, hub);
        }
        count
    }

    /// Remove a job by id from the store, returning it if it existed.
    pub fn remove(&self, id: &str) -> Option<Job> {
        let removed = {
            let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
            let idx = jobs.iter().position(|job| job.id == id)?;
            jobs.remove(idx)
        };
        self.live_logs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        self.remove_cancel(id);
        self.persist_current();
        Some(removed)
    }

    /// Remove all non-active (`done`, `failed`, `cancelled`) jobs.
    pub fn clear_finished(&self) -> usize {
        let removed = {
            let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
            let before = jobs.len();
            jobs.retain(|job| is_active_status(&job.status));
            before - jobs.len()
        };
        if removed > 0 {
            self.persist_current();
        }
        removed
    }

    /// First job matching `predicate`, without the 100-job cap on `list()`.
    pub(crate) fn find(&self, predicate: impl Fn(&Job) -> bool) -> Option<Job> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|job| predicate(job))
            .cloned()
    }

    /// Every usage-bearing job, without the 100-job cap on `list()`.
    pub(crate) fn with_usage(&self) -> Vec<Job> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|job| job.usage.is_some())
            .cloned()
            .collect()
    }

    pub fn get(&self, id: &str) -> Option<Job> {
        let mut job = self
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|job| job.id == id)
            .cloned()?;
        let live = self.live_logs_for(id);
        if !live.is_empty() {
            let log = job.log.get_or_insert_with(Vec::new);
            log.extend(live);
            if log.len() > MAX_LIVE_LOG_ENTRIES {
                log.drain(..log.len() - MAX_LIVE_LOG_ENTRIES);
            }
        }
        Some(job)
    }

    pub fn update(&self, id: &str, change: impl FnOnce(&mut Job)) -> Option<Job> {
        let updated = {
            let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
            let job = jobs.iter_mut().find(|job| job.id == id)?;
            change(job);
            let updated = job.clone();
            prune_locked(&mut jobs);
            updated
        };
        self.persist_current();
        Some(updated)
    }

    /// Find an active `exam.grade` job for deduplication.
    pub(crate) fn find_active_grade(&self, course: &str, attempt: &str) -> Option<Job> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|job| {
                job.kind == "exam.grade"
                    && job.course == course
                    && matches!(job.status.as_str(), "queued" | "running")
                    && job.params.get("attempt").and_then(Value::as_str) == Some(attempt)
            })
            .cloned()
    }

    /// Find an active `materials.digest` job for per-file deduplication.
    pub(crate) fn find_active_digest(&self, course: &str, file: &str) -> Option<Job> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|job| {
                job.kind == "materials.digest"
                    && job.course == course
                    && matches!(job.status.as_str(), "queued" | "running")
                    && job.params.get("file").and_then(Value::as_str) == Some(file)
            })
            .cloned()
    }
}

pub struct InProcessExecutor {
    pub store: JobStore,
    pub events: Arc<EventHub>,
}

impl JobExecutor for InProcessExecutor {
    fn enqueue(&self, mut job: Job) -> Job {
        job.id = new_job_id();
        job.status = "queued".to_owned();
        job.created = now_iso();
        apply_route(&mut job);
        self.store.insert(job.clone());
        let mut snapshot = job.clone();
        snapshot.log = None;
        self.events
            .publish(json!({ "type": "job", "job": snapshot }));
        job
    }
}

pub(crate) fn param_str<'a>(params: &'a Map<String, Value>, key: &str) -> &'a str {
    params.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Go's `ChangedParts`: map observed study paths to `(what, id)` pairs in first
/// appearance order, collapsing duplicate pairs.
pub fn changed_parts(paths: &[String]) -> Vec<(String, String)> {
    fn add(out: &mut Vec<(String, String)>, what: &str, id: &str) {
        let pair = (what.to_owned(), id.to_owned());
        if !out.contains(&pair) {
            out.push(pair);
        }
    }
    let mut out = Vec::new();
    for path in paths {
        if path == "syllabus.json" {
            add(&mut out, "syllabus", "");
        } else if path == "glossary.json" {
            add(&mut out, "glossary", "");
        } else if path.starts_with("exam/") {
            add(&mut out, "exam", "");
        } else if let Some(rest) = path.strip_prefix("lessons/") {
            let mut split = rest.splitn(2, '/');
            let lesson = split.next().unwrap_or("");
            if split.next() == Some("threads.json") {
                add(&mut out, "threads", lesson);
            } else {
                add(&mut out, "lesson", lesson);
            }
        } else {
            add(&mut out, "course", "");
        }
    }
    out
}

fn require_name(params: &Map<String, Value>, key: &str) -> Result<(), ApiError> {
    let value = param_str(params, key);
    if !valid_name(value) {
        return Err(ApiError::BadRequest(format!("invalid {key}")));
    }
    Ok(())
}

fn title_for(request: &JobRequest) -> String {
    let lesson = param_str(&request.params, "lesson");
    match request.kind.as_str() {
        "course.plan" => "Planning the course".to_owned(),
        "lesson.create" if !lesson.is_empty() => format!("Writing lesson: {lesson}"),
        "lesson.create" if !param_str(&request.params, "topic").is_empty() => {
            format!("Writing lesson: {}", param_str(&request.params, "topic"))
        }
        "lesson.create" => "Writing the next lesson".to_owned(),
        "lesson.translate" => format!(
            "Translating {lesson} to {}",
            param_str(&request.params, "to")
        ),
        "thread.answer" => format!("Answering a question in {lesson}"),
        "bank.build" => "Building the exam bank".to_owned(),
        "bank.extend" => "Adding questions on weak concepts".to_owned(),
        "exam.grade" => "Grading exam".to_owned(),
        "reference.create" => format!(
            "Writing a reference sheet: {}",
            param_str(&request.params, "topic")
        ),
        "resources.find" => "Finding resources".to_owned(),
        other => other.to_owned(),
    }
}

fn validate(request: &JobRequest) -> Result<(), ApiError> {
    if !JOB_TYPES.contains(&request.kind.as_str()) {
        return Err(ApiError::BadRequest(format!(
            "unknown job type \"{}\"",
            request.kind
        )));
    }
    if !valid_name(&request.course) {
        return Err(ApiError::BadRequest("invalid course".to_owned()));
    }
    if let Some(attach) = request.params.get("attach") {
        let bad = attach.as_array().is_some_and(|list| {
            list.iter()
                .any(|v| v.as_str().is_none_or(|p| check_rel(p).is_err()))
        });
        if bad {
            return Err(ApiError::BadRequest(
                "attach: path is outside the course folder".to_owned(),
            ));
        }
    }
    match request.kind.as_str() {
        "lesson.translate" | "thread.answer" | "diagram.redraw" => {
            require_name(&request.params, "lesson")?;
        }
        // Go's lesson.create picks the next planned lesson when no id is given.
        "lesson.create" if !param_str(&request.params, "lesson").is_empty() => {
            require_name(&request.params, "lesson")?;
        }
        _ => {}
    }
    match request.kind.as_str() {
        "lesson.translate" => {
            let to = param_str(&request.params, "to");
            if to != "fr" && to != "en" {
                return Err(ApiError::BadRequest("to must be fr or en".to_owned()));
            }
        }
        "thread.answer" => {
            require_name(&request.params, "thread")?;
        }
        "reference.create" if param_str(&request.params, "topic").is_empty() => {
            return Err(ApiError::BadRequest("topic is required".to_owned()));
        }
        "exam.grade" => require_name(&request.params, "attempt")?,
        _ => {}
    }
    Ok(())
}

#[derive(Clone, Debug, Deserialize, Default)]
pub struct JobsQuery {
    #[serde(default)]
    course: String,
}

pub async fn list(
    axum::extract::Extension(store): axum::extract::Extension<JobStore>,
    Query(query): Query<JobsQuery>,
) -> Json<Vec<Job>> {
    let mut jobs = store.list();
    if !query.course.is_empty() {
        jobs.retain(|job| job.course == query.course);
    }
    Json(jobs)
}

/// Opt-in router extension enabling implicit `materials.classify` / `materials.digest`
/// `after` dependencies on reading jobs (wired by `serve`, off in offline contract tests).
#[derive(Clone, Copy, Debug, Default)]
pub struct ImplicitDigestDeps;

pub async fn create(
    State(state): State<AppState>,
    axum::extract::Extension(store): axum::extract::Extension<JobStore>,
    axum::extract::Extension(executor): axum::extract::Extension<Arc<dyn JobExecutor>>,
    implicit_digests: Option<axum::extract::Extension<ImplicitDigestDeps>>,
    payload: Result<Json<JobRequest>, JsonRejection>,
) -> Result<Json<Job>, ApiError> {
    let Json(request) = payload.map_err(|error| ApiError::BadRequest(error.body_text()))?;
    validate(&request)?;
    if state
        .library()
        .course(&request.course)
        .map_err(ApiError::from)?
        .is_none()
    {
        return Err(ApiError::BadRequest("unknown course".to_owned()));
    }
    let mut job = Job::new(
        &request.kind,
        &request.course,
        title_for(&request),
        request.params.clone(),
    );
    if implicit_digests.is_some()
        && matches!(
            request.kind.as_str(),
            "course.plan" | "lesson.create" | "bank.build" | "bank.extend" | "reference.create"
        )
    {
        if let Some(classify) = store.find(|candidate| {
            candidate.kind == "materials.classify"
                && candidate.course == request.course
                && matches!(candidate.status.as_str(), "queued" | "running")
        }) {
            job.after.get_or_insert_with(Vec::new).push(classify.id);
        }
        let digests = crate::api::authoring_routes::jobs::ensure_digests_for_course(
            &state,
            &request.course,
            &store,
            executor.as_ref(),
        )?;
        if !digests.is_empty() {
            job.after.get_or_insert_with(Vec::new).extend(digests);
        }
    }
    // The runtime executes inline, so its snapshot is the response payload.
    let job = executor.enqueue(job);
    tracing::info!(
        job_id = %job.id,
        job_type = %job.kind,
        course = %job.course,
        "job queued"
    );
    Ok(Json(job))
}

pub async fn get(
    axum::extract::Extension(store): axum::extract::Extension<JobStore>,
    Path(id): Path<String>,
) -> Result<Json<Job>, ApiError> {
    if !valid_name(&id) {
        return Err(ApiError::NotFound("unknown job"));
    }
    let mut job = store.get(&id).ok_or(ApiError::NotFound("unknown job"))?;
    if job.log.as_ref().is_some_and(Vec::is_empty) {
        job.log = None;
    }
    Ok(Json(job))
}

pub async fn cancel(
    axum::extract::Extension(store): axum::extract::Extension<JobStore>,
    axum::extract::Extension(hub): axum::extract::Extension<Arc<EventHub>>,
    Path(id): Path<String>,
) -> Result<Json<Job>, ApiError> {
    if !valid_name(&id) {
        return Err(ApiError::NotFound("unknown job"));
    }
    let mut job = store
        .update(&id, |job| {
            if matches!(job.status.as_str(), "queued" | "running") {
                job.status = "cancelled".to_owned();
                if job.started.is_none() {
                    job.finished = Some(now_iso());
                    job.error = Some("cancelled".to_owned());
                }
            }
        })
        .ok_or(ApiError::NotFound("unknown job"))?;
    store.signal_cancel(&id);
    // Go's Cancel returns and publishes a withLog=false snapshot: omit the log
    // here without erasing the entries stored on the job.
    job.log = None;
    hub.publish(json!({ "type": "job", "job": job }));
    Ok(Json(job))
}

#[derive(Clone, Debug, Deserialize, Default)]
pub struct ResumeRequest {
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
}

fn clip_text(text: &str, max: usize) -> String {
    let trimmed = text.trim();
    let mut chars = trimmed.chars();
    let mut out: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

fn changed_lesson(changed: &[String]) -> &str {
    for path in changed {
        if let Some(rest) = path.strip_prefix("lessons/")
            && let Some((lesson, tail)) = rest.split_once('/')
            && !lesson.is_empty()
            && tail != "threads.json"
            && tail != "progress.json"
        {
            return lesson;
        }
    }
    ""
}

/// Go's `handoffNote`: what the previous attempt did, so the new provider
/// continues instead of starting over.
pub fn handoff_note(prev: &Job) -> String {
    let mut out = String::from("\n\n# Earlier attempt (handed over to you)\n\n");
    let who = prev.provider.clone();
    let why = prev
        .error
        .clone()
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| prev.status.clone());
    out.push_str(&format!(
        "This task already ran once, with {}{}, and stopped: {}\n\n",
        who,
        if prev.model.is_empty() {
            String::new()
        } else {
            format!(" ({})", prev.model)
        },
        clip_text(&why, 400)
    ));
    let steps: Vec<String> = prev
        .log
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .filter(|entry| matches!(entry.kind.as_str(), "tool" | "text"))
        .map(|entry| {
            format!(
                "- {}: {}",
                entry.kind,
                clip_text(&entry.text, 300).replace('\n', " ")
            )
        })
        .collect();
    let steps = if steps.len() > 25 {
        &steps[steps.len() - 25..]
    } else {
        &steps
    };
    if !steps.is_empty() {
        out.push_str("Its last steps, oldest first:\n\n");
        out.push_str(&steps.join("\n"));
        out.push_str("\n\n");
    }
    if let Some(changed) = prev.result.as_ref()
        && !changed.changed.is_empty()
    {
        out.push_str("Study files it changed: ");
        out.push_str(&changed.changed.join(", "));
        out.push_str("\n\n");
    }
    out.push_str(
        "Continue from where it stopped. Its work is in the study files: check them, keep what is \
correct, fix what is broken and finish the rest. Do not start over, and do not redo work that is done.\n",
    );
    out
}

/// Pure counterpart of Go's `ResumeJob` validation and successor build.
pub fn resume_job(prev: &Job, body: &ResumeRequest) -> Result<Job, ApiError> {
    if !AGENT_JOB_TYPES.contains(&prev.kind.as_str()) {
        return Err(ApiError::BadRequest("only AI tasks can be resumed".into()));
    }
    if !matches!(prev.status.as_str(), "failed" | "cancelled") {
        return Err(ApiError::BadRequest(
            "only a failed or cancelled task can be resumed".into(),
        ));
    }
    let provider = body.provider.trim();
    if !provider.is_empty() && !valid_provider(provider) {
        return Err(ApiError::BadRequest(format!(
            "unknown provider \"{provider}\""
        )));
    }
    let mut params = prev.params.clone();
    params.insert("resume_of".to_owned(), Value::String(prev.id.clone()));
    if prev.kind == "lesson.create" {
        let lesson = if param_str(&params, "lesson").is_empty() {
            changed_lesson(
                prev.result
                    .as_ref()
                    .map(|result| result.changed.as_slice())
                    .unwrap_or(&[]),
            )
        } else {
            param_str(&params, "lesson")
        };
        if !lesson.is_empty() {
            params.insert("lesson".to_owned(), Value::String(lesson.to_owned()));
        }
        params.insert("repair".to_owned(), Value::Bool(true));
    }
    let mut job = Job::new(&prev.kind, &prev.course, &prev.title, params);
    job.provider = provider.to_owned();
    job.model = body.model.trim().to_owned();
    Ok(job)
}

pub async fn resume(
    State(state): State<AppState>,
    axum::extract::Extension(store): axum::extract::Extension<JobStore>,
    axum::extract::Extension(executor): axum::extract::Extension<Arc<dyn JobExecutor>>,
    axum::extract::Extension(hub): axum::extract::Extension<Arc<EventHub>>,
    Path(id): Path<String>,
    payload: Result<Json<ResumeRequest>, JsonRejection>,
) -> Result<Json<Job>, ApiError> {
    if !valid_name(&id) {
        return Err(ApiError::NotFound("unknown job"));
    }
    let Json(body) = payload.map_err(|error| ApiError::BadRequest(error.body_text()))?;
    let prev = store.get(&id).ok_or(ApiError::NotFound("unknown job"))?;
    let next = resume_job(&prev, &body)?;
    if next.kind == "exam.grade"
        && let Some(active) =
            store.find_active_grade(&next.course, param_str(&next.params, "attempt"))
    {
        return Ok(Json(active));
    }
    if next.kind == "thread.answer" {
        let lesson = param_str(&next.params, "lesson");
        crate::api::content_routes::interactions::reset_thread(
            &state,
            &next.course,
            lesson,
            param_str(&next.params, "thread"),
        )?;
        let mut event = json!({ "type": "changed", "course": next.course, "what": "threads" });
        if !lesson.is_empty() {
            event["id"] = json!(lesson);
        }
        hub.publish(event);
    }
    let queued = executor.enqueue(next);
    Ok(Json(queued))
}

pub async fn delete_one(
    axum::extract::Extension(store): axum::extract::Extension<JobStore>,
    axum::extract::Extension(hub): axum::extract::Extension<Arc<EventHub>>,
    Path(id): Path<String>,
    Query(q): Query<DeleteQuery>,
) -> Result<Json<DeleteResponse>, ApiError> {
    if !valid_name(&id) {
        return Err(ApiError::BadRequest("invalid job id".into()));
    }
    let Some(existing) = store.get(&id) else {
        return Ok(Json(DeleteResponse::idempotent()));
    };
    if matches!(existing.status.as_str(), "queued" | "running") {
        if !q.force {
            return Err(ApiError::HasDependents {
                message: format!(
                    "Task \"{}\" is still active. Confirm to cancel and remove it.",
                    existing.title
                ),
                dependents: vec![DependentRef {
                    kind: "job".into(),
                    id: existing.id.clone(),
                    label: existing.title.clone(),
                }],
            });
        }
        store.cancel_by_id(&id, &hub);
    }
    let Some(_removed) = store.remove(&id) else {
        return Ok(Json(DeleteResponse::idempotent()));
    };
    hub.publish(json!({ "type": "changed", "what": "jobs" }));
    Ok(Json(DeleteResponse::permanent(None)))
}

pub async fn clear_finished_jobs(
    axum::extract::Extension(store): axum::extract::Extension<JobStore>,
    axum::extract::Extension(hub): axum::extract::Extension<Arc<EventHub>>,
) -> Result<Json<Value>, ApiError> {
    let removed = store.clear_finished();
    hub.publish(json!({ "type": "changed", "what": "jobs" }));
    Ok(Json(json!({ "ok": true, "removed": removed })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;

    fn make_job(id: &str, status: &str) -> Job {
        let mut job = Job::new("course.plan", "C", id, Map::new());
        job.id = id.to_owned();
        job.status = status.to_owned();
        job
    }

    #[test]
    fn job_store_prunes_finished_jobs_while_preserving_active_ones() {
        let store = JobStore::default();
        store.insert(make_job("j-active-1", "running"));
        store.insert(make_job("j-active-2", "queued"));
        for i in 0..600 {
            store.insert(make_job(&format!("j-done-{i}"), "done"));
        }

        let guard = store.jobs.lock().unwrap();
        let active_count = guard.iter().filter(|j| is_active_status(&j.status)).count();
        let finished_count = guard
            .iter()
            .filter(|j| !is_active_status(&j.status))
            .count();
        assert_eq!(active_count, 2);
        assert_eq!(finished_count, MAX_PERSISTED_JOBS);
        assert!(guard.iter().any(|j| j.id == "j-active-1"));
        assert!(guard.iter().any(|j| j.id == "j-active-2"));
        assert!(guard.iter().any(|j| j.id == "j-done-599"));
        assert!(!guard.iter().any(|j| j.id == "j-done-0"));
    }

    #[test]
    fn concurrent_inserts_and_updates_persist_without_lost_updates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store.json");
        let store = JobStore::open(&path);

        let threads = 6usize;
        let per_thread = 10usize;
        let barrier = Arc::new(Barrier::new(threads));
        let mut handles = Vec::new();
        for t in 0..threads {
            let s = store.clone();
            let b = Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                b.wait();
                for i in 0..per_thread {
                    let id = format!("j-t{t}-{i}");
                    s.insert(make_job(&id, "queued"));
                    s.update(&id, |job| {
                        job.status = "done".to_owned();
                        job.title = format!("finished-{t}-{i}");
                    });
                }
            }));
        }
        for handle in handles {
            handle.join().unwrap();
        }

        let reloaded = JobStore::open(&path);
        for t in 0..threads {
            for i in 0..per_thread {
                let id = format!("j-t{t}-{i}");
                let job = reloaded
                    .get(&id)
                    .unwrap_or_else(|| panic!("missing persisted job {id}"));
                assert_eq!(job.status, "done");
                assert_eq!(job.title, format!("finished-{t}-{i}"));
            }
        }
    }

    #[test]
    fn list_strips_logs_while_get_merges_live_logs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store.json");
        let store = JobStore::open(&path);
        let mut job = make_job("j-live", "running");
        job.log = Some(vec![JobLogEntry {
            t: "t0".into(),
            kind: "info".into(),
            text: "persisted".into(),
        }]);
        store.insert(job);
        let after_insert = std::fs::metadata(&path).unwrap().modified().unwrap();

        store.append_live_log(
            "j-live",
            JobLogEntry {
                t: "t1".into(),
                kind: "tool".into(),
                text: "live line".into(),
            },
        );
        // Live log buffering must not rewrite store.json.
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            after_insert
        );

        let listed = store.list();
        assert_eq!(listed.len(), 1);
        assert!(listed[0].log.is_none(), "list() must strip job.log");

        let detail = store.get("j-live").unwrap();
        let logs = detail.log.unwrap();
        assert_eq!(logs.len(), 2);
        assert_eq!(logs[0].text, "persisted");
        assert_eq!(logs[1].text, "live line");
    }

    #[test]
    fn validate_allows_nested_attach_and_rejects_escape() {
        let mut params = Map::new();
        params.insert("attach".into(), json!(["slides/ch1.pdf", "notes.md"]));
        let ok_req = JobRequest {
            kind: "course.plan".into(),
            course: "C".into(),
            params,
        };
        assert!(validate(&ok_req).is_ok());

        let mut bad_params = Map::new();
        bad_params.insert("attach".into(), json!(["../secret.pdf"]));
        let bad_req = JobRequest {
            kind: "course.plan".into(),
            course: "C".into(),
            params: bad_params,
        };
        assert!(validate(&bad_req).is_err());
    }
}
