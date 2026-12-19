//! Job queue routes. Shared domain types live in [`crate::jobs::store`].

pub use crate::jobs::store::{
    InProcessExecutor, Job, JobExecutor, JobLogEntry, JobRequest, JobResult, JobStatus, JobStore,
    JobUsage, apply_route, changed_parts, handoff_note, new_job_id, now_iso, param_str,
};

use crate::api::event_hub::EventHub;
use crate::api::lifecycle_routes::{DeleteQuery, DeleteResponse};
use crate::app::AppState;
use crate::fsutil::{check_rel, valid_name};
use crate::model::{AGENT_JOB_TYPES, JOB_TYPES, valid_provider};
use axum::{
    Json,
    extract::rejection::JsonRejection,
    extract::{Path, Query, State},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::sync::Arc;

use super::{ApiError, DependentRef};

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
                && candidate.status.is_active()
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
            if job.status.is_active() {
                job.status = JobStatus::Cancelled;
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

/// Pure counterpart of Go's `ResumeJob` validation and successor build.
pub fn resume_job(prev: &Job, body: &ResumeRequest) -> Result<Job, ApiError> {
    if !AGENT_JOB_TYPES.contains(&prev.kind.as_str()) {
        return Err(ApiError::BadRequest("only AI tasks can be resumed".into()));
    }
    if !matches!(prev.status, JobStatus::Failed | JobStatus::Cancelled) {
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
            crate::jobs::store::find_changed_lesson(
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
    if existing.status.is_active() {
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
