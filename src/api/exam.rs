use crate::api::event_hub::EventHub;
use crate::api::jobs::{Job, JobExecutor, JobStore, check_guest_ai};
use crate::api::lifecycle_routes::{DeleteQuery, DeleteResponse};
use crate::api::listener::RequestTrust;
use crate::api::{ApiError, DependentRef, check_if_match, json_with_etag};
use crate::app::AppState;
use crate::exam::store::Store;
use crate::exam::types::{NewOpts, SubmitBody};
use crate::fsutil::{self, FsError};
use crate::remote::RemoteState;
use crate::trash::StagingTx;
use axum::{
    Json,
    extract::{Extension, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::sync::Arc;

pub(crate) fn store_for_learner(
    state: &AppState,
    id: &str,
    learner: &str,
) -> Result<Store, ApiError> {
    if !fsutil::valid_name(id) {
        return Err(ApiError::NotFound("unknown course"));
    }
    let library = state.library();
    let course = library
        .course(id)?
        .ok_or(ApiError::NotFound("unknown course"))?;
    let root_display = state.library_root_display();
    let root = std::path::Path::new(&root_display);
    let course_dir = fsutil::safe_join(root, id)?;
    let bank_dir = course_dir.join("study").join("exam");
    let learner = learner.trim();
    if learner.is_empty() {
        return Ok(Store::new(bank_dir, id.to_owned(), course.primary_language));
    }
    if !crate::remote::valid_learner(learner) {
        return Err(ApiError::BadRequest("invalid learner".to_owned()));
    }
    let data_dir = crate::config::config_dir()
        .join("guests")
        .join(learner)
        .join(id)
        .join("exam");
    Ok(Store::new_for_guest(
        data_dir,
        bank_dir,
        id.to_owned(),
        course.primary_language,
    ))
}

pub(crate) fn store_for(state: &AppState, id: &str) -> Result<Store, ApiError> {
    store_for_learner(state, id, "")
}

pub async fn new_attempt(
    State(state): State<AppState>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Path(id): Path<String>,
    body: String,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let opts: NewOpts = if body.trim().is_empty() {
        NewOpts::default()
    } else {
        serde_json::from_str(&body)
            .map_err(|e| ApiError::BadRequest(format!("invalid JSON body: {e}")))?
    };
    let learner = super::lessons::request_learner(&headers, &remote, trust.as_ref());
    let store = store_for_learner(&state, &id, &learner)?;
    if !store.has_bank() {
        return Err(ApiError::BadRequest("exam bank does not exist".to_owned()));
    }
    let attempt = store.new_attempt(opts).map_err(ApiError::from)?;
    Ok((StatusCode::OK, Json(crate::exam::public_attempt(&attempt))))
}

pub async fn get_attempt(
    State(state): State<AppState>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Path((id, aid)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let learner = super::lessons::request_learner(&headers, &remote, trust.as_ref());
    let store = store_for_learner(&state, &id, &learner)?;
    let attempt = store.load_attempt(&aid).map_err(ApiError::from)?;
    let etag = fsutil::etag_for_files(&[&store.attempt_path(&aid)?]);
    Ok(json_with_etag(crate::exam::public_attempt(&attempt), &etag))
}

pub async fn update_attempt(
    State(state): State<AppState>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Path((id, aid)): Path<(String, String)>,
    body: String,
) -> Result<Response, ApiError> {
    let parsed: SubmitBody = if body.trim().is_empty() {
        SubmitBody::default()
    } else {
        serde_json::from_str(&body)
            .map_err(|e| ApiError::BadRequest(format!("invalid JSON body: {e}")))?
    };
    let learner = super::lessons::request_learner(&headers, &remote, trust.as_ref());
    let store = store_for_learner(&state, &id, &learner)?;
    let path = store.attempt_path(&aid)?;
    if !path.is_file() {
        return Err(ApiError::NotFound("attempt does not exist"));
    }
    check_if_match(&headers, &fsutil::etag_for_files(&[&path]))?;
    let attempt = store.update_draft(&aid, parsed).map_err(|e| match e {
        FsError::Invalid(msg) if !msg.contains("does not exist") => ApiError::BadRequest(msg),
        other => ApiError::from(other),
    })?;
    let etag = fsutil::etag_for_files(&[&path]);
    Ok(json_with_etag(crate::exam::public_attempt(&attempt), &etag))
}

pub async fn delete_attempt(
    State(state): State<AppState>,
    Extension(jobs): Extension<JobStore>,
    Extension(hub): Extension<Arc<EventHub>>,
    headers: HeaderMap,
    Path((id, aid)): Path<(String, String)>,
    Query(q): Query<DeleteQuery>,
) -> Result<Json<DeleteResponse>, ApiError> {
    let store = store_for(&state, &id)?;
    let path = store
        .attempt_path(&aid)
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    if !path.is_file() {
        return Ok(Json(DeleteResponse::idempotent()));
    }
    check_if_match(&headers, &fsutil::etag_for_files(&[&path]))?;

    let active_jobs: Vec<Job> = jobs
        .active_for_course(&id)
        .into_iter()
        .filter(|j| {
            j.kind == "exam.grade"
                && j.params.get("attempt").and_then(Value::as_str) == Some(aid.as_str())
        })
        .collect();
    if !active_jobs.is_empty() && !q.force {
        return Err(ApiError::HasDependents {
            message: format!(
                "Attempt \"{aid}\" is currently being graded ({} active job(s)). Confirm to cancel and delete.",
                active_jobs.len()
            ),
            dependents: active_jobs
                .into_iter()
                .map(|j| DependentRef {
                    kind: "job".into(),
                    id: j.id,
                    label: j.title,
                })
                .collect(),
        });
    }
    for j in &active_jobs {
        jobs.cancel_by_id(&j.id, &hub);
    }

    let root = PathBuf::from(state.library_root_display());
    let scans_dir = store.dir.join("scans").join(&aid);
    let attempt_rel = format!("{id}/study/exam/attempts/{aid}.json");
    let scans_rel = format!("{id}/study/exam/scans/{aid}");
    let progress_rel = format!("{id}/study/exam/progress.json");
    let staged = store.with_attempts_lock(|| -> Result<crate::trash::UndoManifest, ApiError> {
        let mut tx = StagingTx::begin(
            &root,
            "library",
            "attempt",
            &id,
            &aid,
            &format!("Exam attempt {aid}"),
        )?;
        tx.add_changed_event(json!({ "type": "changed", "course": id, "what": "exam" }));
        tx.move_path(&attempt_rel)?;
        if scans_dir.is_dir() {
            tx.move_path(&scans_rel)?;
        }
        tx.snapshot_file(&progress_rel)?;
        let _ = store.recompute();
        Ok(tx.commit()?)
    })?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "exam" }));
    Ok(Json(DeleteResponse::staged(
        staged.token,
        staged.expires_at,
        (!active_jobs.is_empty()).then_some(active_jobs.len()),
    )))
}

pub async fn start_attempt(
    State(state): State<AppState>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Path((id, aid)): Path<(String, String)>,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let learner = super::lessons::request_learner(&headers, &remote, trust.as_ref());
    let store = store_for_learner(&state, &id, &learner)?;
    let attempt = store.start(&aid).map_err(ApiError::from)?;
    Ok(Json(crate::exam::public_attempt(&attempt)))
}

#[allow(clippy::too_many_arguments)]
pub async fn submit_attempt(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Extension(remote): Extension<Arc<RemoteState>>,
    Extension(executor): Extension<Arc<dyn JobExecutor>>,
    Extension(store_jobs): Extension<JobStore>,
    Path((id, aid)): Path<(String, String)>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    body: String,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let parsed: SubmitBody = if body.trim().is_empty() {
        SubmitBody::default()
    } else {
        serde_json::from_str(&body)
            .map_err(|e| ApiError::BadRequest(format!("invalid JSON body: {e}")))?
    };
    let learner = super::lessons::request_learner(&headers, &remote, trust.as_ref());
    let store = store_for_learner(&state, &id, &learner)?;
    let attempt = store.submit(&aid, parsed).map_err(ApiError::from)?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "exam" }));
    let auto_grade = crate::config::Config::load()
        .settings
        .get("auto_grade")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if auto_grade
        && crate::exam::grading::has_pending(&attempt)
        && check_guest_ai(&store_jobs, &learner).is_ok()
        && store_jobs.find_active_grade(&id, &aid, &learner).is_none()
    {
        let mut params = Map::new();
        params.insert("attempt".into(), Value::String(aid.clone()));
        if !learner.is_empty() {
            params.insert("learner".into(), Value::String(learner));
        }
        let queued = executor.enqueue(Job::new("exam.grade", &id, "Grading exam", params));
        tracing::info!(
            job_id = %queued.id,
            job_type = %queued.kind,
            course = %id,
            attempt_id = %aid,
            "exam.grade queued"
        );
    }
    // after submit return full attempt (not public redacted)
    Ok(Json(serde_json::to_value(&attempt).unwrap_or(json!({}))))
}

pub async fn abandon_attempt(
    State(state): State<AppState>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Path((id, aid)): Path<(String, String)>,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let learner = super::lessons::request_learner(&headers, &remote, trust.as_ref());
    let store = store_for_learner(&state, &id, &learner)?;
    store.abandon(&aid).map_err(ApiError::from)?;
    Ok(Json(json!({"ok": true})))
}

pub async fn summary(
    State(state): State<AppState>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Path(id): Path<String>,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let learner = super::lessons::request_learner(&headers, &remote, trust.as_ref());
    let store = store_for_learner(&state, &id, &learner)?;
    let today: String = crate::exam::store::now_iso().chars().take(10).collect();
    if !store.has_bank() {
        let empty = crate::exam::summary::empty_summary(&id, &today);
        return Ok(Json(
            serde_json::to_value(empty).map_err(|error| ApiError::Fs(FsError::Json(error)))?,
        ));
    }
    let syllabus = state.library().syllabus(&id).map_err(ApiError::from)?;
    let lessons = syllabus.concept_lessons_map();
    let v = store.summary_value(&lessons).map_err(ApiError::from)?;
    Ok(Json(v))
}
