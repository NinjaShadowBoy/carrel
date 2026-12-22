//! Lesson progress, skipped lessons, tutor threads and tutor reset.

use super::support;
use crate::{
    api::{
        ApiError,
        event_hub::EventHub,
        jobs::{Job, JobExecutor},
    },
    app::AppState,
    fsutil::{self, FsError},
    tutor::{self, Anchor, Message, Thread, ThreadStatus, ThreadsFile},
};
use axum::{
    Json,
    extract::{Extension, Path, State},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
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
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    prior_days: BTreeSet<String>,
}

impl QuizResult {
    // Keep a day of retrieval when tomorrow's retry replaces the answer.
    // Same-day retries count once, including saves from another device.
    fn replace(&mut self, input: QuizInput, now: &str) {
        if let Some(previous) = self.at.get(..10)
            && crate::timeutil::parse_date(previous).is_some()
        {
            self.prior_days.insert(previous.to_owned());
        }
        self.prior_days.remove(&now[..10]);
        self.at = now.to_owned();
        self.answer = input.answer;
        self.correct = input.correct;
    }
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

/// Start a `thread.answer` job for a persisted thread.
fn answer_job(course: &str, lid: &str, tid: &str) -> Job {
    let mut params = Map::new();
    params.insert("lesson".into(), Value::String(lid.into()));
    params.insert("thread".into(), Value::String(tid.into()));
    Job::new(
        "thread.answer",
        course,
        format!("Answering a question in {lid}"),
        params,
    )
}

impl AppState {
    /// The first open stamps `opened` and moves `new` to `reading`.
    pub fn mark_lesson_opened(&self, course: &str, lid: &str) -> Result<(Value, bool), ApiError> {
        let dir = support::lesson_dir(self, course, lid)?;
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
    Path((id, lid)): Path<(String, String)>,
    Json(update): Json<ProgressUpdate>,
) -> Result<Json<LessonProgress>, ApiError> {
    let dir = support::lesson_dir(&state, &id, &lid)?;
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
                progress.quiz.entry(qid).or_default().replace(answer, &now);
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

fn threads_path(state: &AppState, id: &str, lid: &str) -> Result<std::path::PathBuf, ApiError> {
    let dir = support::lesson_dir(state, id, lid)?;
    Ok(fsutil::safe_join(&dir, "threads.json")?)
}

fn load_threads(path: &std::path::Path) -> Result<ThreadsFile, ApiError> {
    Ok(support::read_json(path)?.unwrap_or_default())
}

/// Serialize tutor questions per lesson.
pub fn with_tutor_lock<T>(
    state: &AppState,
    course: &str,
    lid: &str,
    f: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let root = state.library_root_display();
    tutor::with_tutor_lock(StdPath::new(&root), course, lid, f)
}

/// Put a failed thread back into `pending` when its job is resumed.
pub(crate) fn reset_thread(
    state: &AppState,
    course: &str,
    lid: &str,
    tid: &str,
) -> Result<(), ApiError> {
    if !fsutil::valid_name(tid) {
        return Err(ApiError::BadRequest("invalid thread id".into()));
    }
    let path = threads_path(state, course, lid)?;
    fsutil::with_path_lock(&path, || {
        let mut file = load_threads(&path)?;
        let thread = file
            .threads
            .iter_mut()
            .find(|thread| thread.id == tid)
            .ok_or(ApiError::NotFound("unknown thread"))?;
        thread.status = ThreadStatus::Pending;
        thread.error = None;
        fsutil::write_json_atomic(&path, &file)?;
        Ok(())
    })
}

pub async fn post_thread(
    State(state): State<AppState>,
    Extension(executor): Extension<Arc<dyn JobExecutor>>,
    Path((id, lid)): Path<(String, String)>,
    Json(body): Json<NewThreadBody>,
) -> Result<Json<Thread>, ApiError> {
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
        status: ThreadStatus::Pending,
        messages: vec![Message {
            role: "learner".into(),
            text: body.text,
            at: now.clone(),
            job: None,
        }],
        created: now,
        error: None,
    };
    let path = threads_path(&state, &id, &lid)?;
    let thread = fsutil::with_path_lock(&path, || -> Result<Thread, ApiError> {
        let mut file = load_threads(&path)?;
        file.threads.push(thread.clone());
        fsutil::write_json_atomic(&path, &file)?;
        Ok(thread)
    })?;
    let queued = executor.enqueue(answer_job(&id, &lid, &thread.id));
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
    Extension(executor): Extension<Arc<dyn JobExecutor>>,
    Path((id, lid, tid)): Path<(String, String, String)>,
    Json(body): Json<MessageBody>,
) -> Result<Json<Thread>, ApiError> {
    if body.text.is_empty() {
        return Err(ApiError::BadRequest("text is required".into()));
    }
    if !fsutil::valid_name(&tid) {
        return Err(ApiError::BadRequest("invalid thread id".into()));
    }
    let path = threads_path(&state, &id, &lid)?;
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
        thread.status = ThreadStatus::Pending;
        thread.error = None;
        let updated = thread.clone();
        fsutil::write_json_atomic(&path, &file)?;
        Ok(updated)
    })?;
    let queued = executor.enqueue(answer_job(&id, &lid, &thread.id));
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

pub async fn put_thread(
    State(state): State<AppState>,
    Extension(events): Extension<Arc<EventHub>>,
    Path((id, lid, tid)): Path<(String, String, String)>,
    Json(body): Json<UpdateThreadBody>,
) -> Result<Response, ApiError> {
    let text = body.text.trim();
    if text.is_empty() {
        return Err(ApiError::BadRequest("text is required".into()));
    }
    if !fsutil::valid_name(&tid) {
        return Err(ApiError::BadRequest("invalid thread id".into()));
    }
    let path = threads_path(&state, &id, &lid)?;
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
    Ok(Json(updated).into_response())
}

pub async fn delete_thread(
    State(state): State<AppState>,
    Extension(events): Extension<Arc<EventHub>>,
    Path((id, lid, tid)): Path<(String, String, String)>,
) -> Result<Json<Value>, ApiError> {
    if !fsutil::valid_name(&tid) {
        return Err(ApiError::BadRequest("invalid thread id".into()));
    }
    let path = threads_path(&state, &id, &lid)?;
    fsutil::with_path_lock(&path, || -> Result<(), ApiError> {
        let mut file = load_threads(&path)?;
        let Some(index) = file.threads.iter().position(|thread| thread.id == tid) else {
            return Err(ApiError::NotFound("thread not found"));
        };
        file.threads.remove(index);
        fsutil::write_json_atomic(&path, &file)?;
        Ok(())
    })?;
    events.publish(json!({
        "type": "changed",
        "course": id,
        "what": "threads",
        "id": lid,
    }));
    Ok(Json(json!({ "ok": true })))
}

pub async fn delete_tutor(
    State(state): State<AppState>,
    Extension(events): Extension<Arc<EventHub>>,
    Path((id, lid)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    support::lesson_dir(&state, &id, &lid)?;
    let course_dir = support::course_dir(&state, &id)?;
    let key = tutor::key(&course_dir, &lid);
    with_tutor_lock(&state, &id, &lid, || {
        tutor::delete(&key).map_err(|e| e.to_string())?;
        Ok(())
    })
    .map_err(ApiError::BadRequest)?;
    events.publish(json!({
        "type": "changed",
        "course": id,
        "what": "threads",
        "id": lid,
    }));
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiz_retry_keeps_each_previous_day_once_without_retaining_answers() {
        let mut result: QuizResult = serde_json::from_value(json!({
            "at": "2026-03-31T23:59:59Z", "correct": false, "answer": "old"
        }))
        .unwrap();
        for day in ["04-01", "04-01", "04-02"] {
            result.replace(
                QuizInput {
                    answer: json!("new"),
                    correct: Some(true),
                },
                &format!("2026-{day}T00:01:00Z"),
            );
        }
        assert_eq!(
            serde_json::to_value(result).unwrap(),
            json!({
                "at": "2026-04-02T00:01:00Z", "correct": true, "answer": "new",
                "prior_days": ["2026-03-31", "2026-04-01"]
            })
        );
    }
}
