//! Lesson progress, skipped lessons, tutor threads and tutor reset.

use super::{store, support};
use crate::{
    api::{
        ApiError,
        event_hub::EventHub,
        jobs::{GUEST_AI_LIMIT_MESSAGE, Job, JobExecutor, JobStore, check_guest_ai},
        lessons::learner_from_request,
        listener::RequestTrust,
        remote_domain::{RemoteState, valid_learner},
    },
    app::AppState,
    config::{Config, config_dir},
    fsutil::{self, FsError},
    library::tutor,
    model::TutorSession,
};
use axum::{
    Json,
    extract::{Extension, Path, State},
    http::HeaderMap,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path as StdPath,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct QuizResult {
    answer: Value,
    correct: Option<bool>,
    at: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct LessonProgress {
    status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    opened: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    completed: Option<String>,
    quiz: BTreeMap<String, QuizResult>,
}

#[derive(Debug, Deserialize)]
pub struct QuizInput {
    #[serde(default)]
    answer: Value,
    #[serde(default)]
    correct: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct ProgressUpdate {
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    quiz: Option<BTreeMap<String, QuizInput>>,
}

#[derive(Debug, Deserialize)]
pub struct SkippedBody {
    #[serde(default)]
    lessons: Option<Vec<String>>,
    #[serde(default)]
    skip: bool,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct SkippedDoc {
    lessons: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    updated: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Anchor {
    quote: String,
    prefix: String,
    suffix: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Message {
    role: String,
    text: String,
    at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    job: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Thread {
    id: String,
    kind: String,
    lang: String,
    anchor: Option<Anchor>,
    status: String,
    messages: Vec<Message>,
    created: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ThreadsFile {
    threads: Vec<Thread>,
}

#[derive(Debug, Deserialize)]
pub struct NewThreadBody {
    #[serde(default)]
    kind: String,
    #[serde(default)]
    lang: String,
    #[serde(default)]
    anchor: Option<Anchor>,
    #[serde(default)]
    text: String,
}

#[derive(Debug, Deserialize)]
pub struct MessageBody {
    #[serde(default)]
    text: String,
}

static THREAD_SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn thread_id() -> String {
    let (_, date, time) = support::now_parts();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = THREAD_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("t-{date}-{time}-{:04x}", (nanos as u64 ^ seq) as u16)
}

/// Go's startThreadJob: a persisted thread always gets a `thread.answer` job.
fn answer_job(course: &str, lid: &str, tid: &str, learner: &str) -> Job {
    let mut params = Map::new();
    params.insert("lesson".into(), Value::String(lid.into()));
    params.insert("thread".into(), Value::String(tid.into()));
    if !learner.is_empty() {
        params.insert("learner".into(), Value::String(learner.into()));
    }
    Job {
        id: String::new(),
        kind: "thread.answer".into(),
        course: course.into(),
        params,
        title: format!("Answering a question in {lid}"),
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

/// Go's `PersonalLessonDir`: guests keep progress and threads under the config
/// dir, outside the library; the owner uses the lesson folder itself.
fn personal_lesson_dir(
    state: &AppState,
    course: &str,
    lid: &str,
    learner: &str,
) -> Result<std::path::PathBuf, ApiError> {
    let dir = support::lesson_dir(state, course, lid)?;
    if learner.is_empty() {
        return Ok(dir);
    }
    if !valid_learner(learner) {
        return Err(ApiError::BadRequest("invalid learner".into()));
    }
    let personal = config_dir()
        .join("guests")
        .join(learner)
        .join(course)
        .join("lessons")
        .join(lid);
    fs::create_dir_all(&personal).map_err(FsError::Io)?;
    Ok(personal)
}

impl AppState {
    /// Go's `lessons.MarkOpened`: the first open stamps `opened` and moves
    /// `new` to `reading`. A guest's progress lives outside the library.
    pub fn mark_lesson_opened(
        &self,
        course: &str,
        lid: &str,
        learner: &str,
    ) -> Result<(Value, bool), ApiError> {
        let dir = personal_lesson_dir(self, course, lid, learner)?;
        let path = fsutil::safe_join(&dir, "progress.json")?;
        store::with_lock(&path, || {
            let mut progress: LessonProgress = support::read_json(&path)?.unwrap_or_default();
            if progress.status.is_empty() {
                progress.status = "new".into();
            }
            let changed = if progress.opened.is_some() && progress.status != "new" {
                false
            } else {
                let now = support::now_utc();
                if progress.opened.is_none() {
                    progress.opened = Some(now);
                }
                if progress.status == "new" {
                    progress.status = "reading".into();
                }
                store::write_json(&path, &progress)?;
                true
            };
            let value = serde_json::to_value(&progress).map_err(FsError::Json)?;
            Ok((value, changed))
        })
    }
}

pub async fn put_progress(
    State(state): State<AppState>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Path((id, lid)): Path<(String, String)>,
    Json(update): Json<ProgressUpdate>,
) -> Result<Json<LessonProgress>, ApiError> {
    let client_ip = trust
        .as_ref()
        .map_or("", |Extension(trust)| trust.client_ip.as_str());
    let learner = learner_from_request(&headers, &remote, client_ip);
    let dir = personal_lesson_dir(&state, &id, &lid, &learner)?;
    let path = fsutil::safe_join(&dir, "progress.json")?;
    let progress = store::with_lock(&path, || {
        let mut progress: LessonProgress = support::read_json(&path)?.unwrap_or_default();
        if progress.status.is_empty() {
            progress.status = "new".into();
        }
        let now = support::now_utc();
        if let Some(status) = update.status.as_deref() {
            match status {
                "new" | "reading" | "done" => {}
                _ => {
                    return Err(ApiError::BadRequest(
                        "status must be new, reading or done".into(),
                    ));
                }
            }
            progress.status = status.to_owned();
            if status == "done" {
                if progress.completed.is_none() {
                    progress.completed = Some(now.clone());
                }
            } else {
                progress.completed = None;
            }
            if progress.opened.is_none() && status != "new" {
                progress.opened = Some(now.clone());
            }
        }
        if let Some(quiz) = update.quiz {
            for (qid, answer) in quiz {
                progress.quiz.insert(
                    qid,
                    QuizResult {
                        answer: answer.answer,
                        correct: answer.correct,
                        at: now.clone(),
                    },
                );
            }
        }
        store::write_json(&path, &progress)?;
        Ok(progress)
    })?;
    Ok(Json(progress))
}

/// Go's `library.MergedSyllabus`: syllabus.json plus lesson folders found on
/// disk (the derived "other" module). Only ids are needed for validation.
fn merged_lesson_ids(course: &StdPath) -> Result<BTreeSet<String>, ApiError> {
    let study = course.join("study");
    let mut known = BTreeSet::new();
    if let Some(doc) = support::read_json::<Value>(&study.join("syllabus.json"))? {
        for lid in doc
            .get("modules")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .flat_map(|module| {
                module
                    .get("lessons")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
            })
            .filter_map(|lesson| lesson.get("id").and_then(Value::as_str))
        {
            known.insert(lid.to_owned());
        }
    }
    if let Ok(entries) = fs::read_dir(study.join("lessons")) {
        for entry in entries {
            let entry = entry.map_err(FsError::from)?;
            if !entry.file_type().map_err(FsError::from)?.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if fsutil::valid_name(&name) && !name.starts_with('.') {
                known.insert(name);
            }
        }
    }
    Ok(known)
}

pub async fn put_skipped(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<SkippedBody>,
) -> Result<Json<Value>, ApiError> {
    let course = support::course_dir(&state, &id)?;
    let known = merged_lesson_ids(&course)?;
    for lid in body.lessons.as_deref().unwrap_or(&[]) {
        if !known.contains(lid) {
            return Err(ApiError::BadRequest(format!("unknown lesson {lid}")));
        }
    }
    let path = fsutil::safe_join(&course, "study/skipped.json")?;
    let skipped = store::with_lock(&path, || {
        let mut doc: SkippedDoc = support::read_json(&path)?.unwrap_or_default();
        let mut ids: BTreeSet<String> = doc.lessons.into_iter().collect();
        for lid in body.lessons.as_deref().unwrap_or(&[]) {
            if body.skip {
                ids.insert(lid.to_owned());
            } else {
                ids.remove(lid);
            }
        }
        let list: Vec<String> = ids.into_iter().collect();
        if list.is_empty() {
            store::remove_if_exists(&path)?;
        } else {
            doc.lessons = list.clone();
            doc.updated = Some(support::now_utc());
            store::write_json(&path, &doc)?;
        }
        Ok(list)
    })?;
    Ok(Json(json!({ "skipped": skipped })))
}

fn threads_path(
    state: &AppState,
    id: &str,
    lid: &str,
    learner: &str,
) -> Result<std::path::PathBuf, ApiError> {
    let dir = personal_lesson_dir(state, id, lid, learner)?;
    Ok(fsutil::safe_join(&dir, "threads.json")?)
}

fn load_threads(path: &std::path::Path) -> Result<ThreadsFile, ApiError> {
    Ok(support::read_json(path)?.unwrap_or_default())
}

/// Go's `finishThread` plus the local half of `runTutor`: records the provider
/// result on the thread and advances the lesson's machine-local tutor session.
pub(crate) fn finish_thread(
    state: &AppState,
    course: &str,
    lid: &str,
    tid: &str,
    learner: &str,
    job_id: &str,
    result: Result<&str, &str>,
) -> Result<(), ApiError> {
    if !fsutil::valid_name(tid) {
        return Err(ApiError::BadRequest("invalid thread id".into()));
    }
    let path = threads_path(state, course, lid, learner)?;
    let now = support::now_utc();
    let answer = store::with_lock(&path, || {
        let mut file = load_threads(&path)?;
        let Some(thread) = file.threads.iter_mut().find(|thread| thread.id == tid) else {
            // shortcut: a deleted thread is a no-op here; Go fails the job.
            tracing::warn!(job_id = %job_id, thread = %tid, "thread vanished before the answer");
            return Ok(None);
        };
        match result {
            Err(error) => {
                thread.status = "error".into();
                thread.error = Some(error.to_owned());
                store::write_json(&path, &file)?;
                Ok(None)
            }
            Ok(text) if text.trim().is_empty() => {
                thread.status = "error".into();
                thread.error = Some("the tutor returned an empty answer".into());
                store::write_json(&path, &file)?;
                Ok(None)
            }
            Ok(text) => {
                thread.messages.push(Message {
                    role: "tutor".into(),
                    text: text.to_owned(),
                    at: now.clone(),
                    job: Some(job_id.to_owned()),
                });
                thread.status = "answered".into();
                thread.error = None;
                store::write_json(&path, &file)?;
                Ok(Some(text.to_owned()))
            }
        }
    })?;
    if answer.is_none() {
        return Ok(());
    }

    let course_dir = fsutil::safe_join(StdPath::new(&state.library_root_display()), course)?;
    let lesson_dir = support::lesson_dir(state, course, lid)?;
    let stamp = tutor::lesson_stamp(&lesson_dir);
    let provider = Config::load()
        .settings
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let key = tutor::key(&course_dir, lid, learner);
    let session = match tutor::get(&key)? {
        Some(existing) if tutor::fresh(&existing, &provider, &stamp) => TutorSession {
            turns: existing.turns + 1,
            updated: now.clone(),
            ..existing
        },
        _ => TutorSession {
            provider,
            // Offline providers return no session id; the job id identifies the turn.
            id: format!("offline-{job_id}"),
            stamp,
            turns: 1,
            started: now.clone(),
            updated: now,
        },
    };
    if let Err(error) = tutor::put(&key, &session) {
        tracing::warn!(job_id = %job_id, error = %error, "could not save tutor session");
    }
    Ok(())
}

pub async fn post_thread(
    State(state): State<AppState>,
    Extension(store): Extension<JobStore>,
    Extension(executor): Extension<Arc<dyn JobExecutor>>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Path((id, lid)): Path<(String, String)>,
    Json(body): Json<NewThreadBody>,
) -> Result<Json<Thread>, ApiError> {
    let client_ip = trust
        .as_ref()
        .map_or("", |Extension(trust)| trust.client_ip.as_str());
    let learner = learner_from_request(&headers, &remote, client_ip);
    if !matches!(
        body.kind.as_str(),
        "" | "ask" | "explain" | "diagram" | "example"
    ) {
        return Err(ApiError::BadRequest(
            "kind must be ask, explain, diagram or example".into(),
        ));
    }
    let kind = if body.kind.is_empty() {
        "ask"
    } else {
        body.kind.as_str()
    };
    if body.text.is_empty() && kind == "ask" {
        return Err(ApiError::BadRequest("text is required".into()));
    }
    let primary = state
        .library()
        .course(&id)?
        .map(|course| course.primary_language)
        .unwrap_or_else(|| "en".into());
    let lang = if matches!(body.lang.as_str(), "fr" | "en") {
        body.lang.clone()
    } else {
        primary
    };
    let now = support::now_utc();
    let thread = Thread {
        id: thread_id(),
        kind: kind.to_owned(),
        lang,
        anchor: body.anchor,
        status: "pending".into(),
        messages: vec![Message {
            role: "learner".into(),
            text: body.text,
            at: now.clone(),
            job: None,
        }],
        created: now,
        error: None,
    };
    let path = threads_path(&state, &id, &lid, &learner)?;
    let mut thread = store::with_lock(&path, || {
        let mut file = load_threads(&path)?;
        file.threads.push(thread.clone());
        store::write_json(&path, &file)?;
        Ok(thread)
    })?;
    if check_guest_ai(&store, &learner).is_err() {
        finish_thread(
            &state,
            &id,
            &lid,
            &thread.id,
            &learner,
            "",
            Err(GUEST_AI_LIMIT_MESSAGE),
        )?;
        thread.status = "error".into();
        thread.error = Some(GUEST_AI_LIMIT_MESSAGE.to_owned());
        return Ok(Json(thread));
    }
    let queued = executor.enqueue(answer_job(&id, &lid, &thread.id, &learner));
    tracing::info!(
        job_id = %queued.id,
        job_type = %queued.kind,
        course = %id,
        "thread.answer queued"
    );
    Ok(Json(thread))
}

pub async fn post_message(
    State(state): State<AppState>,
    Extension(store): Extension<JobStore>,
    Extension(executor): Extension<Arc<dyn JobExecutor>>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Path((id, lid, tid)): Path<(String, String, String)>,
    Json(body): Json<MessageBody>,
) -> Result<Json<Thread>, ApiError> {
    let client_ip = trust
        .as_ref()
        .map_or("", |Extension(trust)| trust.client_ip.as_str());
    let learner = learner_from_request(&headers, &remote, client_ip);
    if body.text.is_empty() {
        return Err(ApiError::BadRequest("text is required".into()));
    }
    if !fsutil::valid_name(&tid) {
        return Err(ApiError::BadRequest("invalid thread id".into()));
    }
    let path = threads_path(&state, &id, &lid, &learner)?;
    let mut thread = store::with_lock(&path, || {
        let mut file = load_threads(&path)?;
        let Some(thread) = file.threads.iter_mut().find(|thread| thread.id == tid) else {
            return Err(ApiError::NotFound("unknown thread"));
        };
        thread.messages.push(Message {
            role: "learner".into(),
            text: body.text,
            at: support::now_utc(),
            job: None,
        });
        thread.status = "pending".into();
        thread.error = None;
        let updated = thread.clone();
        store::write_json(&path, &file)?;
        Ok(updated)
    })?;
    if check_guest_ai(&store, &learner).is_err() {
        finish_thread(
            &state,
            &id,
            &lid,
            &thread.id,
            &learner,
            "",
            Err(GUEST_AI_LIMIT_MESSAGE),
        )?;
        thread.status = "error".into();
        thread.error = Some(GUEST_AI_LIMIT_MESSAGE.to_owned());
        return Ok(Json(thread));
    }
    let queued = executor.enqueue(answer_job(&id, &lid, &thread.id, &learner));
    tracing::info!(
        job_id = %queued.id,
        job_type = %queued.kind,
        course = %id,
        "thread.answer queued"
    );
    Ok(Json(thread))
}

pub async fn delete_thread(
    State(state): State<AppState>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Path((id, lid, tid)): Path<(String, String, String)>,
) -> Result<Json<Value>, ApiError> {
    let client_ip = trust
        .as_ref()
        .map_or("", |Extension(trust)| trust.client_ip.as_str());
    let learner = learner_from_request(&headers, &remote, client_ip);
    if !fsutil::valid_name(&tid) {
        return Err(ApiError::BadRequest("invalid thread id".into()));
    }
    let path = threads_path(&state, &id, &lid, &learner)?;
    store::with_lock(&path, || {
        let mut file = load_threads(&path)?;
        let Some(index) = file.threads.iter().position(|thread| thread.id == tid) else {
            return Err(ApiError::NotFound("thread not found"));
        };
        file.threads.remove(index);
        store::write_json(&path, &file)
    })?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete_tutor(
    State(state): State<AppState>,
    Extension(events): Extension<Arc<EventHub>>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Path((id, lid)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let client_ip = trust
        .as_ref()
        .map_or("", |Extension(trust)| trust.client_ip.as_str());
    let learner = learner_from_request(&headers, &remote, client_ip);
    support::lesson_dir(&state, &id, &lid)?;
    let course_dir = support::course_dir(&state, &id)?;
    crate::library::tutor::delete(&crate::library::tutor::key(&course_dir, &lid, &learner))?;
    events.publish(json!({
        "type": "changed",
        "course": id,
        "what": "threads",
        "id": lid,
    }));
    Ok(Json(json!({ "ok": true })))
}
