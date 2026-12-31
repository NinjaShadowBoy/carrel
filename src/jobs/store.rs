//! Job queue state, types, persistence, and in-process executor.

pub use crate::agent::stream::{ActivityDetail, ChecklistItem, LiveUsage, MAX_PREVIEW_BYTES};
use crate::config::Config;
use crate::event_hub::EventHub;
use crate::fsutil;
use crate::model::{codex_effort_for, default_model_for, default_tier_for, valid_provider};
use crate::procutil::CancelToken;
use crate::schema;
pub use crate::timeutil::now_iso;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

/// Lifecycle state of a job, preserving exact `snake_case` wire strings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    #[default]
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

impl fmt::Display for JobStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Go's `Settings.RouteFor` + `startJob`: resolve the provider, model, tier and
/// effort a job runs with, so an offline reply does not leave them `unknown`.
pub fn apply_route(job: &mut Job) {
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
            .get("job_providers")
            .and_then(Value::as_object)
            .and_then(|providers| providers.get(&job.kind))
            .and_then(Value::as_str)
            .filter(|provider| valid_provider(provider))
            .or_else(|| {
                settings
                    .get("tier_providers")
                    .and_then(Value::as_object)
                    .and_then(|providers| providers.get(tier))
                    .and_then(Value::as_str)
                    .filter(|provider| valid_provider(provider))
            })
            .unwrap_or_else(|| setting("provider"))
    } else {
        setting("provider")
    };
    let effective_tier = if tier.is_empty() {
        default_tier_for(&job.kind)
    } else {
        tier
    };
    let provider = if provider == "http"
        && !crate::model::http_allowed_for_job(&settings, &job.kind, effective_tier)
    {
        "claude"
    } else {
        provider
    };
    if job.provider.is_empty() {
        job.provider = provider.to_owned();
    }
    if job.model.is_empty() {
        job.model = if job.provider == "http" {
            crate::agent::http::resolve_config(&settings).model
        } else if single_model.is_empty() {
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

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct JobLogEntry {
    pub t: String,
    pub kind: String,
    pub text: String,
    #[serde(flatten, default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<ActivityDetail>,
}

impl JobLogEntry {
    pub fn clamp_preview(&mut self) {
        if let Some(detail) = self.detail.as_mut() {
            detail.clamp_preview();
        }
    }
}

/// Coalesces consecutive streaming `Thinking`/`Text` `delta: true` entries
/// over a 60 ms / 256 B window so SSE stays smooth without flooding.
#[derive(Clone, Debug, Default)]
pub struct LiveJobBuffer {
    entries: Vec<JobLogEntry>,
    pending: Option<(JobLogEntry, Instant)>,
}

pub const MAX_PERSISTED_LOG_ENTRIES: usize = 250;
pub const COALESCE_WINDOW: Duration = Duration::from_millis(60);
pub const COALESCE_MAX_BYTES: usize = 256;

fn delta_tag(entry: &JobLogEntry) -> Option<u8> {
    match &entry.detail {
        Some(ActivityDetail::Thinking { delta: true, .. }) => Some(1),
        Some(ActivityDetail::Text { delta: true }) => Some(2),
        _ => None,
    }
}

impl LiveJobBuffer {
    fn push_committed(&mut self, mut entry: JobLogEntry) -> JobLogEntry {
        entry.clamp_preview();
        self.entries.push(entry.clone());
        if self.entries.len() > MAX_LIVE_LOG_ENTRIES {
            self.entries
                .drain(..self.entries.len() - MAX_LIVE_LOG_ENTRIES);
        }
        entry
    }

    fn flush_pending(&mut self, out: &mut Vec<JobLogEntry>) {
        if let Some((entry, _)) = self.pending.take() {
            out.push(self.push_committed(entry));
        }
    }

    /// Push one entry; returns any entries ready for immediate SSE broadcast.
    pub fn push(&mut self, mut entry: JobLogEntry, now: Instant) -> Vec<JobLogEntry> {
        entry.clamp_preview();
        let mut out = Vec::new();
        let Some(tag) = delta_tag(&entry) else {
            self.flush_pending(&mut out);
            out.push(self.push_committed(entry));
            return out;
        };

        let same_tag = self
            .pending
            .as_ref()
            .and_then(|(p, _)| delta_tag(p))
            .is_some_and(|t| t == tag);
        if same_tag {
            let exceeds_cap = self
                .pending
                .as_ref()
                .is_some_and(|(p, _)| p.text.len() + entry.text.len() > MAX_PREVIEW_BYTES);
            if exceeds_cap {
                self.flush_pending(&mut out);
                self.pending = Some((entry, now));
            } else if let Some((pending, started)) = self.pending.as_mut() {
                pending.text.push_str(&entry.text);
                pending.t = entry.t;
                if pending.text.len() >= COALESCE_MAX_BYTES
                    || now.duration_since(*started) >= COALESCE_WINDOW
                {
                    self.flush_pending(&mut out);
                }
            }
        } else {
            self.flush_pending(&mut out);
            if entry.text.len() >= COALESCE_MAX_BYTES {
                out.push(self.push_committed(entry));
            } else {
                self.pending = Some((entry, now));
            }
        }
        out
    }

    /// Flush any pending delta whose coalescing window has elapsed.
    pub fn flush_expired(&mut self, now: Instant) -> Vec<JobLogEntry> {
        let expired = self
            .pending
            .as_ref()
            .is_some_and(|(_, started)| now.duration_since(*started) >= COALESCE_WINDOW);
        let mut out = Vec::new();
        if expired {
            self.flush_pending(&mut out);
        }
        out
    }

    /// Flush any pending delta unconditionally (used on attempt/job end).
    pub fn flush_all(&mut self) -> Vec<JobLogEntry> {
        let mut out = Vec::new();
        self.flush_pending(&mut out);
        out
    }

    /// Non-destructive view of all entries including the active coalesced delta.
    pub fn snapshot(&self) -> Vec<JobLogEntry> {
        let mut out = self.entries.clone();
        if let Some((pending, _)) = &self.pending {
            out.push(pending.clone());
        }
        out
    }

    /// Drain all buffered entries, capped to `MAX_PERSISTED_LOG_ENTRIES` (250)
    /// with every tool preview truncated to <= 2048 bytes.
    pub fn drain_for_persist(mut self) -> Vec<JobLogEntry> {
        let _ = self.flush_all();
        for entry in &mut self.entries {
            entry.clamp_preview();
        }
        if self.entries.len() > MAX_PERSISTED_LOG_ENTRIES {
            self.entries
                .drain(..self.entries.len() - MAX_PERSISTED_LOG_ENTRIES);
        }
        self.entries
    }
}

pub(crate) fn cap_persisted_logs(log: &mut Vec<JobLogEntry>) {
    for entry in log.iter_mut() {
        entry.clamp_preview();
    }
    if log.len() > MAX_PERSISTED_LOG_ENTRIES {
        log.drain(..log.len() - MAX_PERSISTED_LOG_ENTRIES);
    }
}

pub use crate::model::JobUsage;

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
    pub status: JobStatus,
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

pub fn new_job_id() -> String {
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
/// is the only change needed to run real jobs.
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
    live_logs: Arc<Mutex<HashMap<String, LiveJobBuffer>>>,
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

/// Keep every active job plus the newest `MAX_PERSISTED_JOBS` finished jobs so
/// the in-memory store stays bounded without ever evicting a live job.
fn prune_locked(jobs: &mut Vec<Job>) {
    let mut finished_seen = 0usize;
    jobs.retain(|job| {
        if job.status.is_active() {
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
            if job.status.is_active() {
                job.status = JobStatus::Failed;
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

    /// One snapshot for the whole library, including jobs older than the UI list.
    pub(crate) fn active_counts(&self) -> HashMap<String, i64> {
        let jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        let mut counts = HashMap::new();
        for job in jobs.iter().filter(|j| j.status.is_active()) {
            *counts.entry(job.course.clone()).or_default() += 1;
        }
        counts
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

    /// Append one log entry directly to the in-memory live buffer without touching `store.json`.
    pub fn append_live_log(&self, id: &str, entry: JobLogEntry) {
        let mut logs = self.live_logs.lock().unwrap_or_else(|e| e.into_inner());
        let buf = logs.entry(id.to_owned()).or_default();
        let _ = buf.flush_all();
        let _ = buf.push_committed(entry);
    }

    /// Push one entry through the coalescing buffer, returning entries ready for SSE.
    pub fn append_live_log_coalesced(&self, id: &str, entry: JobLogEntry) -> Vec<JobLogEntry> {
        let mut logs = self.live_logs.lock().unwrap_or_else(|e| e.into_inner());
        logs.entry(id.to_owned())
            .or_default()
            .push(entry, Instant::now())
    }

    /// Flush any coalesced pending delta for `id` whose window has elapsed.
    pub fn flush_expired_live_logs(&self, id: &str) -> Vec<JobLogEntry> {
        let mut logs = self.live_logs.lock().unwrap_or_else(|e| e.into_inner());
        logs.get_mut(id)
            .map(|buf| buf.flush_expired(Instant::now()))
            .unwrap_or_default()
    }

    /// Flush any coalesced pending delta for `id` unconditionally.
    pub fn flush_all_live_logs(&self, id: &str) -> Vec<JobLogEntry> {
        let mut logs = self.live_logs.lock().unwrap_or_else(|e| e.into_inner());
        logs.get_mut(id)
            .map(LiveJobBuffer::flush_all)
            .unwrap_or_default()
    }

    /// Drain buffered live logs for `id` so callers can flush them on a lifecycle transition.
    pub fn drain_live_logs(&self, id: &str) -> Vec<JobLogEntry> {
        self.live_logs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id)
            .map(LiveJobBuffer::drain_for_persist)
            .unwrap_or_default()
    }

    /// Snapshot buffered live logs for `id` without removing them.
    pub fn live_logs_for(&self, id: &str) -> Vec<JobLogEntry> {
        self.live_logs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .map(LiveJobBuffer::snapshot)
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
            .any(|j| j.id == id && j.status == JobStatus::Cancelled);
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
            .any(|j| j.id == id && j.status == JobStatus::Cancelled)
    }

    /// Active (`queued` or `running`) jobs belonging to `course`.
    pub fn active_for_course(&self, course: &str) -> Vec<Job> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|job| job.course == course && job.status.is_active())
            .cloned()
            .collect()
    }

    /// Every active (`queued` or `running`) job across the store.
    pub fn active_all(&self) -> Vec<Job> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|job| job.status.is_active())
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
                cap_persisted_logs(log);
            }
            if job.status.is_active() {
                job.status = JobStatus::Cancelled;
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

    /// Cancel everything because the app is closing, and wait until the runs
    /// have stopped or `limit` has passed. An agent CLI is its own process
    /// group: without this it goes on writing files and spending quota.
    pub async fn stop_all(&self, hub: &EventHub, limit: std::time::Duration) -> usize {
        let stopped = self.cancel_all(hub);
        let running = || {
            !self
                .cancel_tokens
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty()
        };
        let deadline = tokio::time::Instant::now() + limit;
        while stopped > 0 && running() && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        stopped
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
            jobs.retain(|job| job.status.is_active());
            before - jobs.len()
        };
        if removed > 0 {
            self.persist_current();
        }
        removed
    }

    /// First job matching `predicate`, without the 100-job cap on `list()`.
    pub fn find(&self, predicate: impl Fn(&Job) -> bool) -> Option<Job> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|job| predicate(job))
            .cloned()
    }

    /// Every usage-bearing job, without the 100-job cap on `list()`.
    pub fn with_usage(&self) -> Vec<Job> {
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
    pub fn find_active_grade(&self, course: &str, attempt: &str) -> Option<Job> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|job| {
                job.kind == "exam.grade"
                    && job.course == course
                    && job.status.is_active()
                    && job.params.get("attempt").and_then(Value::as_str) == Some(attempt)
            })
            .cloned()
    }

    /// Find an active `materials.digest` job for per-file deduplication.
    pub fn find_active_digest(&self, course: &str, file: &str) -> Option<Job> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|job| {
                job.kind == "materials.digest"
                    && job.course == course
                    && job.status.is_active()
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
        job.status = JobStatus::Queued;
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

pub fn param_str<'a>(params: &'a Map<String, Value>, key: &str) -> &'a str {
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
        .unwrap_or_else(|| prev.status.as_str().to_owned());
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

pub(crate) fn find_changed_lesson(changed: &[String]) -> &str {
    changed_lesson(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;

    fn make_job(id: &str, status: JobStatus) -> Job {
        let mut job = Job::new("course.plan", "C", id, Map::new());
        job.id = id.to_owned();
        job.status = status;
        job
    }

    #[test]
    fn active_counts_include_old_jobs_and_ignore_completed_jobs() {
        let store = JobStore::default();
        store.insert(make_job("old", JobStatus::Running));
        for n in 0..105 {
            store.insert(make_job(&n.to_string(), JobStatus::Done));
        }
        store.insert(make_job("new", JobStatus::Queued));
        assert_eq!(store.active_counts()["C"], 2);
    }

    #[test]
    #[ignore = "manual course-card CPU benchmark"]
    fn bench_dashboard_job_counts() {
        use std::{hint::black_box, time::Instant};
        let store = JobStore::default();
        for n in 0..100 {
            let mut job = make_job(
                &n.to_string(),
                if n % 10 == 0 {
                    JobStatus::Running
                } else {
                    JobStatus::Done
                },
            );
            job.course = format!("C{}", n % 40);
            store.insert(job);
        }
        let courses: Vec<_> = (0..40).map(|i| format!("C{i}")).collect();
        let start = Instant::now();
        for _ in 0..100 {
            for id in &courses {
                black_box(
                    store
                        .list()
                        .iter()
                        .filter(|j| &j.course == id && j.status.is_active())
                        .count(),
                );
            }
        }
        let old = start.elapsed();
        let start = Instant::now();
        for _ in 0..100 {
            let counts = store.active_counts();
            for id in &courses {
                black_box(counts.get(id).copied().unwrap_or_default());
            }
        }
        eprintln!(
            "40 cards x 100 jobs x 100 refreshes, old: {old:?}, grouped: {:?}",
            start.elapsed()
        );
    }

    #[test]
    fn job_status_serde_round_trip_and_is_active() {
        for (variant, wire, active) in [
            (JobStatus::Queued, "\"queued\"", true),
            (JobStatus::Running, "\"running\"", true),
            (JobStatus::Done, "\"done\"", false),
            (JobStatus::Failed, "\"failed\"", false),
            (JobStatus::Cancelled, "\"cancelled\"", false),
        ] {
            assert_eq!(serde_json::to_string(&variant).unwrap(), wire);
            assert_eq!(serde_json::from_str::<JobStatus>(wire).unwrap(), variant);
            assert_eq!(variant.is_active(), active);
        }
        assert!(serde_json::from_str::<JobStatus>("\"bogus\"").is_err());
    }

    #[test]
    fn job_store_prunes_finished_jobs_while_preserving_active_ones() {
        let store = JobStore::default();
        store.insert(make_job("j-active-1", JobStatus::Running));
        store.insert(make_job("j-active-2", JobStatus::Queued));
        for i in 0..600 {
            store.insert(make_job(&format!("j-done-{i}"), JobStatus::Done));
        }

        let guard = store.jobs.lock().unwrap();
        let active_count = guard.iter().filter(|j| j.status.is_active()).count();
        let finished_count = guard.iter().filter(|j| !j.status.is_active()).count();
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
                    s.insert(make_job(&id, JobStatus::Queued));
                    s.update(&id, |job| {
                        job.status = JobStatus::Done;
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
                assert_eq!(job.status, JobStatus::Done);
                assert_eq!(job.title, format!("finished-{t}-{i}"));
            }
        }
    }

    #[test]
    fn list_strips_logs_while_get_merges_live_logs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store.json");
        let store = JobStore::open(&path);
        let mut job = make_job("j-live", JobStatus::Running);
        job.log = Some(vec![JobLogEntry {
            t: "t0".into(),
            kind: "info".into(),
            text: "persisted".into(),
            detail: None,
        }]);
        store.insert(job);
        let after_insert = std::fs::metadata(&path).unwrap().modified().unwrap();

        store.append_live_log(
            "j-live",
            JobLogEntry {
                t: "t1".into(),
                kind: "tool".into(),
                text: "live line".into(),
                detail: None,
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
    fn live_job_buffer_coalesces_deltas_and_caps_persisted_logs() {
        let mut buf = LiveJobBuffer::default();
        let t0 = Instant::now();
        let d1 = JobLogEntry {
            t: "t1".into(),
            kind: "thinking".into(),
            text: "Hel".into(),
            detail: Some(ActivityDetail::Thinking {
                delta: true,
                duration_ms: None,
            }),
        };
        let d2 = JobLogEntry {
            t: "t2".into(),
            kind: "thinking".into(),
            text: "lo!".into(),
            detail: Some(ActivityDetail::Thinking {
                delta: true,
                duration_ms: None,
            }),
        };
        // Within 60ms / 256B, deltas coalesce instead of flooding SSE.
        assert!(buf.push(d1, t0).is_empty());
        assert!(buf.push(d2, t0 + Duration::from_millis(10)).is_empty());
        let snap = buf.snapshot();
        assert_eq!(snap.len(), 1);
        assert_eq!(snap[0].text, "Hello!");

        // After 60ms window expires, flush_expired emits the coalesced chunk.
        let flushed = buf.flush_expired(t0 + Duration::from_millis(65));
        assert_eq!(flushed.len(), 1);
        assert_eq!(flushed[0].text, "Hello!");

        // >= 256 bytes flushes immediately on push.
        let big_delta = JobLogEntry {
            t: "t3".into(),
            kind: "text".into(),
            text: "a".repeat(COALESCE_MAX_BYTES + 4),
            detail: Some(ActivityDetail::Text { delta: true }),
        };
        let emitted = buf.push(big_delta, t0 + Duration::from_millis(70));
        assert_eq!(emitted.len(), 1);

        // Exceeding MAX_PERSISTED_LOG_ENTRIES (250) and MAX_PREVIEW_BYTES (2048) truncates on drain.
        for i in 0..300 {
            let entry = JobLogEntry {
                t: format!("t-{i}"),
                kind: "tool".into(),
                text: format!("step-{i}"),
                detail: Some(ActivityDetail::Tool {
                    call_id: format!("c-{i}"),
                    name: "Bash".into(),
                    phase: "end".into(),
                    target: None,
                    exit_code: Some(0),
                    duration_ms: Some(12),
                    preview: Some("z".repeat(4000)),
                    parent_call_id: None,
                }),
            };
            buf.push(entry, t0 + Duration::from_millis(80));
        }
        let persisted = buf.drain_for_persist();
        assert_eq!(persisted.len(), MAX_PERSISTED_LOG_ENTRIES);
        assert_eq!(persisted[0].text, "step-50");
        assert_eq!(persisted[249].text, "step-299");
        if let Some(ActivityDetail::Tool {
            preview: Some(p), ..
        }) = &persisted[0].detail
        {
            assert!(p.len() <= MAX_PREVIEW_BYTES);
        } else {
            panic!("expected tool detail");
        }
    }

    #[tokio::test]
    async fn closing_the_app_cancels_tasks_and_waits_for_their_agents() {
        let store = JobStore::default();
        let running: Job = serde_json::from_value(
            json!({"id": "j-1", "type": "lesson.create", "status": "running"}),
        )
        .unwrap();
        store.insert(running);
        let token = store.register_cancel("j-1");
        let agent = store.clone();
        let seen = std::thread::spawn(move || {
            while !token.is_cancelled() {
                std::thread::sleep(Duration::from_millis(5));
            }
            agent.remove_cancel("j-1");
        });
        let hub = EventHub::default();
        assert_eq!(store.stop_all(&hub, Duration::from_secs(5)).await, 1);
        assert!(seen.is_finished() || seen.join().is_ok());
        assert_eq!(store.get("j-1").unwrap().status, JobStatus::Cancelled);
        assert_eq!(store.stop_all(&hub, Duration::from_secs(5)).await, 0);
    }

    #[test]
    fn http_risk_split_policy_protects_agentic_and_grade_jobs() {
        let auto_settings = json!({
            "provider": "claude",
            "http_endpoint": "http://127.0.0.1:11434/v1"
        });
        assert!(crate::model::http_allowed_for_job(
            &auto_settings,
            "materials.classify",
            "fast"
        ));
        assert!(crate::model::http_allowed_for_job(
            &auto_settings,
            "thread.answer",
            "fast"
        ));
        assert!(!crate::model::http_allowed_for_job(
            &auto_settings,
            "exam.grade",
            "fast"
        ));
        assert!(!crate::model::http_allowed_for_job(
            &auto_settings,
            "lesson.create",
            "deep"
        ));

        let explicit_grade = json!({
            "provider": "claude",
            "job_providers": { "exam.grade": "http" }
        });
        assert!(crate::model::http_allowed_for_job(
            &explicit_grade,
            "exam.grade",
            "fast"
        ));
        assert!(!crate::model::http_allowed_for_job(
            &explicit_grade,
            "lesson.create",
            "deep"
        ));
    }
}
