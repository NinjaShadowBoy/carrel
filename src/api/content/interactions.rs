//! Lesson progress, skipped lessons, tutor threads and tutor reset.

use super::support;
use crate::{
    api::{
        ApiError, check_if_match,
        event_hub::EventHub,
        jobs::{GUEST_AI_LIMIT_MESSAGE, Job, JobExecutor, JobStore, check_guest_ai},
        json_with_etag,
        lessons::learner_from_request,
        listener::RequestTrust,
    },
    app::AppState,
    config::{Config, config_dir},
    fsutil::{self, FsError},
    model::TutorSession,
    remote::{RemoteState, valid_learner},
    trash::StagingTx,
    tutor,
};
use axum::{
    Json,
    extract::{Extension, Path, State},
    http::HeaderMap,
    response::Response,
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
    Job::new(
        "thread.answer",
        course,
        format!("Answering a question in {lid}"),
        params,
    )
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
        fsutil::with_path_lock(&path, || -> Result<(Value, bool), ApiError> {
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
                fsutil::write_json_atomic(&path, &progress)?;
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
    let progress = fsutil::with_path_lock(&path, || -> Result<LessonProgress, ApiError> {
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
        fsutil::write_json_atomic(&path, &progress)?;
        Ok(progress)
    })?;
    Ok(Json(progress))
}

pub async fn put_skipped(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path(id): Path<String>,
    Json(body): Json<SkippedBody>,
) -> Result<Json<Value>, ApiError> {
    let course = support::course_dir(&state, &id)?;
    let known: BTreeSet<String> = state
        .library()
        .syllabus(&id)?
        .modules
        .into_iter()
        .flat_map(|module| module.lessons.into_iter().map(|lesson| lesson.id))
        .collect();
    for lid in body.lessons.as_deref().unwrap_or(&[]) {
        if !known.contains(lid) {
            return Err(ApiError::BadRequest(format!("unknown lesson {lid}")));
        }
    }
    let path = fsutil::safe_join(&course, "study/skipped.json")?;
    let skipped = fsutil::with_path_lock(&path, || -> Result<Vec<String>, ApiError> {
        let mut doc: SkippedDoc = support::read_json(&path).ok().flatten().unwrap_or_default();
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
            fsutil::remove_if_exists(&path)?;
        } else {
            doc.lessons = list.clone();
            doc.updated = Some(support::now_utc());
            fsutil::write_json_atomic(&path, &doc)?;
        }
        Ok(list)
    })?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "syllabus" }));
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

/// Session a resumed `thread.answer` should continue, if the stored session is
/// still fresh for this provider and lesson revision.
pub(crate) fn tutor_session(
    state: &AppState,
    course: &str,
    lid: &str,
    learner: &str,
    provider: &str,
) -> Result<(String, bool), ApiError> {
    let lesson_dir = support::lesson_dir(state, course, lid)?;
    let course_dir = fsutil::safe_join(StdPath::new(&state.library_root_display()), course)?;
    let key = tutor::key(&course_dir, lid, learner);
    let Some(existing) = tutor::get(&key)? else {
        return Ok((String::new(), false));
    };
    let stamp = tutor::lesson_stamp(&lesson_dir);
    if tutor::fresh(&existing, provider, &stamp) {
        Ok((existing.id, true))
    } else {
        Ok((String::new(), false))
    }
}

/// The current thread as prompt context: its anchor and all its messages, the
/// same input a resumed session needs for this question (Go's `jobContext`).
pub(crate) fn thread_context(
    state: &AppState,
    course: &str,
    lid: &str,
    tid: &str,
    learner: &str,
) -> Result<Option<Value>, ApiError> {
    if !fsutil::valid_name(tid) {
        return Err(ApiError::BadRequest("invalid thread id".into()));
    }
    let path = threads_path(state, course, lid, learner)?;
    let thread = load_threads(&path)?
        .threads
        .into_iter()
        .find(|thread| thread.id == tid);
    thread
        .map(|thread| {
            serde_json::to_value(thread).map_err(|error| ApiError::BadRequest(error.to_string()))
        })
        .transpose()
}

/// Go's `fsutil.Lock("tutor|" + tutorKey)`: questions on one lesson run one at
/// a time. Uses the same per-path lock helper as the app-owned files.
pub fn with_tutor_lock<T>(
    state: &AppState,
    course: &str,
    lid: &str,
    learner: &str,
    f: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let course_dir = fsutil::safe_join(StdPath::new(&state.library_root_display()), course)
        .map_err(|error| error.to_string())?;
    let key = format!("tutor|{}", tutor::key(&course_dir, lid, learner));
    fsutil::with_path_lock(&config_dir().join(key), f)
}

/// Drop a lesson's stale provider session after a failed continuation, so the
/// next question starts fresh (Go's `Tutors.Delete(key)` in `runTutor`).
pub(crate) fn drop_tutor_session(
    state: &AppState,
    course: &str,
    lid: &str,
    learner: &str,
) -> Result<(), ApiError> {
    let course_dir = fsutil::safe_join(StdPath::new(&state.library_root_display()), course)?;
    let key = tutor::key(&course_dir, lid, learner);
    tutor::delete(&key)?;
    Ok(())
}

/// Put a failed thread back into `pending` when its job is resumed.
pub(crate) fn reset_thread(
    state: &AppState,
    course: &str,
    lid: &str,
    tid: &str,
    learner: &str,
) -> Result<(), ApiError> {
    if !fsutil::valid_name(tid) {
        return Err(ApiError::BadRequest("invalid thread id".into()));
    }
    let path = threads_path(state, course, lid, learner)?;
    fsutil::with_path_lock(&path, || {
        let mut file = load_threads(&path)?;
        let thread = file
            .threads
            .iter_mut()
            .find(|thread| thread.id == tid)
            .ok_or(ApiError::NotFound("unknown thread"))?;
        thread.status = "pending".into();
        thread.error = None;
        fsutil::write_json_atomic(&path, &file)?;
        Ok(())
    })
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
    let provider = Config::load()
        .settings
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    finish_thread_with_session(
        state, course, lid, tid, learner, job_id, result, &provider, "", false,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn finish_thread_with_session(
    state: &AppState,
    course: &str,
    lid: &str,
    tid: &str,
    learner: &str,
    job_id: &str,
    result: Result<&str, &str>,
    provider: &str,
    session: &str,
    resume: bool,
) -> Result<(), ApiError> {
    if !fsutil::valid_name(tid) {
        return Err(ApiError::BadRequest("invalid thread id".into()));
    }
    let path = threads_path(state, course, lid, learner)?;
    let now = support::now_utc();
    let answer = fsutil::with_path_lock(&path, || -> Result<Option<String>, ApiError> {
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
                fsutil::write_json_atomic(&path, &file)?;
                Ok(None)
            }
            Ok(text) if text.trim().is_empty() => {
                thread.status = "error".into();
                thread.error = Some("the tutor returned an empty answer".into());
                fsutil::write_json_atomic(&path, &file)?;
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
                fsutil::write_json_atomic(&path, &file)?;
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
    let key = tutor::key(&course_dir, lid, learner);
    let existing = tutor::get(&key)?;
    let session_record = match existing {
        Some(previous) if resume && tutor::fresh(&previous, provider, &stamp) => TutorSession {
            id: if session.is_empty() {
                previous.id.clone()
            } else {
                session.to_owned()
            },
            provider: provider.to_owned(),
            stamp: stamp.clone(),
            turns: previous.turns + 1,
            updated: now.clone(),
            ..previous
        },
        _ => TutorSession {
            provider: provider.to_owned(),
            // Offline providers return no session id; the job id identifies the turn.
            id: if session.is_empty() {
                format!("offline-{job_id}")
            } else {
                session.to_owned()
            },
            stamp,
            turns: 1,
            started: now.clone(),
            updated: now,
        },
    };
    if let Err(error) = tutor::put(&key, &session_record) {
        tracing::warn!(job_id = %job_id, error = %error, "could not save tutor session");
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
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
    let thread = fsutil::with_path_lock(&path, || -> Result<Thread, ApiError> {
        let mut file = load_threads(&path)?;
        file.threads.push(thread.clone());
        fsutil::write_json_atomic(&path, &file)?;
        Ok(thread)
    })?;
    enqueue_or_fail_thread(
        &state,
        &store,
        executor.as_ref(),
        &id,
        &lid,
        &learner,
        thread,
    )
}

#[allow(clippy::too_many_arguments)]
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
    let thread = fsutil::with_path_lock(&path, || -> Result<Thread, ApiError> {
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
        fsutil::write_json_atomic(&path, &file)?;
        Ok(updated)
    })?;
    enqueue_or_fail_thread(
        &state,
        &store,
        executor.as_ref(),
        &id,
        &lid,
        &learner,
        thread,
    )
}

fn enqueue_or_fail_thread(
    state: &AppState,
    store: &JobStore,
    executor: &dyn JobExecutor,
    id: &str,
    lid: &str,
    learner: &str,
    mut thread: Thread,
) -> Result<Json<Thread>, ApiError> {
    if check_guest_ai(store, learner).is_err() {
        finish_thread(
            state,
            id,
            lid,
            &thread.id,
            learner,
            "",
            Err(GUEST_AI_LIMIT_MESSAGE),
        )?;
        thread.status = "error".into();
        thread.error = Some(GUEST_AI_LIMIT_MESSAGE.to_owned());
        return Ok(Json(thread));
    }
    let queued = executor.enqueue(answer_job(id, lid, &thread.id, learner));
    tracing::info!(
        job_id = %queued.id,
        job_type = %queued.kind,
        course = %id,
        "thread.answer queued"
    );
    Ok(Json(thread))
}

#[derive(Debug, Deserialize)]
pub struct UpdateThreadBody {
    #[serde(default)]
    text: String,
    #[serde(default)]
    message_index: Option<usize>,
}

#[allow(clippy::too_many_arguments)]
pub async fn put_thread(
    State(state): State<AppState>,
    Extension(events): Extension<Arc<EventHub>>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Path((id, lid, tid)): Path<(String, String, String)>,
    Json(body): Json<UpdateThreadBody>,
) -> Result<Response, ApiError> {
    let client_ip = trust
        .as_ref()
        .map_or("", |Extension(trust)| trust.client_ip.as_str());
    let learner = learner_from_request(&headers, &remote, client_ip);
    let text = body.text.trim();
    if text.is_empty() {
        return Err(ApiError::BadRequest("text is required".into()));
    }
    if !fsutil::valid_name(&tid) {
        return Err(ApiError::BadRequest("invalid thread id".into()));
    }
    let path = threads_path(&state, &id, &lid, &learner)?;
    check_if_match(&headers, &fsutil::etag_for_files(&[&path]))?;
    let updated = fsutil::with_path_lock(&path, || -> Result<Thread, ApiError> {
        let mut file = load_threads(&path)?;
        let Some(thread) = file.threads.iter_mut().find(|thread| thread.id == tid) else {
            return Err(ApiError::NotFound("thread not found"));
        };
        let target_idx = match body.message_index {
            Some(idx) if idx < thread.messages.len() => idx,
            Some(_) => return Err(ApiError::BadRequest("invalid message_index".into())),
            None => thread
                .messages
                .iter()
                .rposition(|m| m.role == "learner")
                .unwrap_or(0),
        };
        if let Some(msg) = thread.messages.get_mut(target_idx) {
            msg.text = text.to_owned();
            msg.at = support::now_utc();
        } else {
            thread.messages.push(Message {
                role: "learner".into(),
                text: text.to_owned(),
                at: support::now_utc(),
                job: None,
            });
        }
        let cloned = thread.clone();
        fsutil::write_json_atomic(&path, &file)?;
        Ok(cloned)
    })?;
    events.publish(json!({
        "type": "changed",
        "course": id,
        "what": "threads",
        "id": lid,
    }));
    Ok(json_with_etag(updated, &fsutil::etag_for_files(&[&path])))
}

pub async fn delete_thread(
    State(state): State<AppState>,
    Extension(events): Extension<Arc<EventHub>>,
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
    let (root, scope, rel_path) = if learner.is_empty() {
        (
            std::path::PathBuf::from(state.library_root_display()),
            "library",
            format!("{id}/study/lessons/{lid}/threads.json"),
        )
    } else {
        (
            config_dir(),
            "config",
            format!("guests/{learner}/{id}/lessons/{lid}/threads.json"),
        )
    };
    let staged =
        fsutil::with_path_lock(&path, || -> Result<crate::trash::UndoManifest, ApiError> {
            let mut file = load_threads(&path)?;
            let Some(index) = file.threads.iter().position(|thread| thread.id == tid) else {
                return Err(ApiError::NotFound("thread not found"));
            };
            let mut tx = StagingTx::begin(&root, scope, "thread", &id, &tid, "Lesson thread")?;
            tx.add_changed_event(json!({
                "type": "changed",
                "course": id,
                "what": "threads",
                "id": lid,
            }));
            tx.snapshot_file(&rel_path)?;
            file.threads.remove(index);
            fsutil::write_json_atomic(&path, &file)?;
            Ok(tx.commit()?)
        })?;
    events.publish(json!({
        "type": "changed",
        "course": id,
        "what": "threads",
        "id": lid,
    }));
    Ok(Json(json!({
        "ok": true,
        "undo_token": staged.token,
        "expires_at": staged.expires_at,
    })))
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
    tutor::delete(&tutor::key(&course_dir, &lid, &learner))?;
    events.publish(json!({
        "type": "changed",
        "course": id,
        "what": "threads",
        "id": lid,
    }));
    Ok(Json(json!({ "ok": true })))
}
