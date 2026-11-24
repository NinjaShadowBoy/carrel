//! Job queue routes. This slice queues jobs in-process; no provider CLI runs.

use crate::api::event_hub::EventHub;
use crate::api::listener::RequestTrust;
use crate::api::remote_domain::{RemoteState, valid_learner};
use crate::api::remote_routes::guest_daily_ai;
use crate::app::AppState;
use crate::fsutil::valid_name;
use axum::{
    Json,
    extract::rejection::JsonRejection,
    extract::{Extension, Path, Query, State},
    http::HeaderMap,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::time::{SystemTime, UNIX_EPOCH};

use super::ApiError;
use super::lessons::learner_from_request;

pub(crate) const GUEST_AI_LIMIT_MESSAGE: &str =
    "today's AI questions for guests are used up; they come back tomorrow";

const JOB_TYPES: &[&str] = &[
    "course.plan",
    "lesson.create",
    "lesson.translate",
    "thread.answer",
    "diagram.redraw",
    "bank.build",
    "bank.extend",
    "exam.grade",
    "reference.create",
    "resources.find",
    "materials.digest",
    "materials.classify",
];

#[derive(Clone, Debug, Deserialize)]
pub struct JobRequest {
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub course: String,
    #[serde(default)]
    pub params: Map<String, Value>,
}

#[derive(Clone, Debug, Serialize)]
pub struct JobResult {
    pub summary: String,
    pub changed: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct JobLogEntry {
    pub t: String,
    pub kind: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, Serialize)]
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

#[derive(Clone, Debug, Serialize)]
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

static JOB_COUNTER: AtomicU64 = AtomicU64::new(0);

/// RFC3339 UTC timestamp, built from `std` because the crate has no date dependency.
pub(crate) fn now_iso() -> String {
    fn is_leap(year: u32) -> bool {
        year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let (mut year, mut day) = (1970_u32, days);
    loop {
        let length = if is_leap(year) { 366 } else { 365 };
        if day < length {
            break;
        }
        day -= length;
        year += 1;
    }
    let february = if is_leap(year) { 29 } else { 28 };
    let months = [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut month = 0;
    while day >= months[month] {
        day -= months[month];
        month += 1;
    }
    format!(
        "{year:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        month + 1,
        day + 1,
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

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
}

impl JobStore {
    pub(crate) fn insert(&self, job: Job) {
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        jobs.insert(0, job);
    }

    pub(crate) fn list(&self) -> Vec<Job> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .take(100)
            .cloned()
            .collect()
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

    pub(crate) fn get(&self, id: &str) -> Option<Job> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|job| job.id == id)
            .cloned()
    }

    pub(crate) fn update(&self, id: &str, change: impl FnOnce(&mut Job)) -> Option<Job> {
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        let job = jobs.iter_mut().find(|job| job.id == id)?;
        change(job);
        Some(job.clone())
    }

    /// Jobs started today for one guest profile (`params.learner`).
    pub(crate) fn count_today_for_learner(&self, learner: &str) -> usize {
        let created = now_iso();
        let day = created.split('T').next().unwrap_or("");
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|job| {
                job.created.starts_with(day)
                    && job.params.get("learner").and_then(Value::as_str) == Some(learner)
            })
            .count()
    }

    /// Go's `FindActive` for the one job `GradeAttempt` deduplicates on.
    pub(crate) fn find_active_grade(
        &self,
        course: &str,
        attempt: &str,
        learner: &str,
    ) -> Option<Job> {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|job| {
                job.kind == "exam.grade"
                    && job.course == course
                    && matches!(job.status.as_str(), "queued" | "running")
                    && job.params.get("attempt").and_then(Value::as_str) == Some(attempt)
                    && job
                        .params
                        .get("learner")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        == learner
            })
            .cloned()
    }

    /// Go's `FindActive` for the per-file `materials.digest` deduplication.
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

/// Go's `App.checkGuestAI`: only guests with no AI tasks left are refused.
pub(crate) fn check_guest_ai(store: &JobStore, learner: &str) -> Result<(), ApiError> {
    if learner.is_empty() {
        return Ok(());
    }
    let used = store.count_today_for_learner(learner) as i64;
    let left = (guest_daily_ai() - used).max(0);
    if left == 0 {
        return Err(ApiError::BadRequest(GUEST_AI_LIMIT_MESSAGE.to_owned()));
    }
    Ok(())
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
                .any(|v| v.as_str().is_none_or(|p| !valid_name(p)))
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
            let learner = param_str(&request.params, "learner");
            if !learner.is_empty() && !valid_learner(learner) {
                return Err(ApiError::BadRequest("invalid learner".into()));
            }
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
    axum::extract::Extension(remote): axum::extract::Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Query(query): Query<JobsQuery>,
) -> Json<Vec<Job>> {
    let mut jobs = store.list();
    if !query.course.is_empty() {
        jobs.retain(|job| job.course == query.course);
    }
    let client_ip = trust
        .as_ref()
        .map_or("", |Extension(trust)| trust.client_ip.as_str());
    let learner = learner_from_request(&headers, &remote, client_ip);
    if !learner.is_empty() {
        // Guests (Go's `callerOf(r).learner()`) see only their own tasks.
        jobs.retain(|job| {
            job.params.get("learner").and_then(Value::as_str) == Some(learner.as_str())
        });
    }
    Json(jobs)
}

pub async fn create(
    State(state): State<AppState>,
    axum::extract::Extension(store): axum::extract::Extension<JobStore>,
    axum::extract::Extension(executor): axum::extract::Extension<Arc<dyn JobExecutor>>,
    payload: Result<Json<JobRequest>, JsonRejection>,
) -> Result<Json<Job>, ApiError> {
    let Json(request) = payload.map_err(|error| ApiError::BadRequest(error.body_text()))?;
    validate(&request)?;
    if matches!(request.kind.as_str(), "thread.answer" | "exam.grade") {
        check_guest_ai(&store, param_str(&request.params, "learner"))?;
    }
    if state
        .library()
        .course(&request.course)
        .map_err(ApiError::from)?
        .is_none()
    {
        return Err(ApiError::BadRequest("unknown course".to_owned()));
    }
    let job = Job {
        id: String::new(),
        kind: request.kind.clone(),
        course: request.course.clone(),
        params: request.params.clone(),
        title: title_for(&request),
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
    };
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
    axum::extract::Extension(remote): axum::extract::Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Path(id): Path<String>,
) -> Result<Json<Job>, ApiError> {
    if !valid_name(&id) {
        return Err(ApiError::NotFound("unknown job"));
    }
    let mut job = store.get(&id).ok_or(ApiError::NotFound("unknown job"))?;
    let client_ip = trust
        .as_ref()
        .map_or("", |Extension(trust)| trust.client_ip.as_str());
    let learner = learner_from_request(&headers, &remote, client_ip);
    if !learner.is_empty()
        && job.params.get("learner").and_then(Value::as_str) != Some(learner.as_str())
    {
        return Err(ApiError::NotFound("unknown job"));
    }
    // Go's `Get` uses withLog=true: keep recorded entries, omit an empty log.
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

pub async fn resume(
    axum::extract::Extension(store): axum::extract::Extension<JobStore>,
    axum::extract::Extension(executor): axum::extract::Extension<Arc<dyn JobExecutor>>,
    Path(id): Path<String>,
    payload: Result<Json<ResumeRequest>, JsonRejection>,
) -> Result<Json<Job>, ApiError> {
    if !valid_name(&id) {
        return Err(ApiError::NotFound("unknown job"));
    }
    let Json(body) = payload.map_err(|error| ApiError::BadRequest(error.body_text()))?;
    let prev = store.get(&id).ok_or(ApiError::NotFound("unknown job"))?;
    if !matches!(prev.status.as_str(), "failed" | "cancelled") {
        return Err(ApiError::BadRequest(
            "only a failed or cancelled task can be resumed".to_owned(),
        ));
    }
    let mut params = prev.params.clone();
    params.insert("resume_of".to_owned(), Value::String(prev.id.clone()));
    let next = Job {
        id: String::new(),
        kind: prev.kind.clone(),
        course: prev.course.clone(),
        params,
        title: prev.title.clone(),
        status: String::new(),
        created: String::new(),
        started: None,
        finished: None,
        provider: body.provider,
        model: body.model,
        tier: None,
        effort: None,
        after: None,
        result: None,
        error: None,
        log: None,
        usage: None,
        usage_by_provider: None,
        usage_by_model: None,
    };
    if matches!(next.kind.as_str(), "thread.answer" | "exam.grade") {
        check_guest_ai(&store, param_str(&next.params, "learner"))?;
    }
    let queued = executor.enqueue(next);
    Ok(Json(queued))
}
