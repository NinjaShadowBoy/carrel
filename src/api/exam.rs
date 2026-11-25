use crate::api::ApiError;
use crate::api::event_hub::EventHub;
use crate::api::jobs::{Job, JobExecutor, JobStore, check_guest_ai};
use crate::api::listener::RequestTrust;
use crate::app::AppState;
use crate::exam::store::Store;
use crate::exam::types::{NewOpts, SubmitBody};
use crate::fsutil::{self, FsError};
use crate::remote::RemoteState;
use axum::{
    Json,
    extract::{Extension, Path, State},
    http::{HeaderMap, StatusCode},
};
use serde_json::{Map, Value, json};
use std::sync::Arc;

pub(crate) fn store_for(state: &AppState, id: &str) -> Result<Store, ApiError> {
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
    let exam_dir = course_dir.join("study").join("exam");
    Ok(Store::new(exam_dir, id.to_owned(), course.primary_language))
}

pub async fn new_attempt(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: String,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let opts: NewOpts =
        serde_json::from_str(&body).map_err(|_| ApiError::Fs(FsError::UnsafePath))?;
    let store = store_for(&state, &id)?;
    if !store.has_bank() {
        return Err(ApiError::Fs(FsError::UnsafePath));
    }
    let attempt = store.new_attempt(opts).map_err(ApiError::from)?;
    Ok((StatusCode::OK, Json(crate::exam::public_attempt(&attempt))))
}

pub async fn get_attempt(
    State(state): State<AppState>,
    Path((id, aid)): Path<(String, String)>,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let store = store_for(&state, &id)?;
    let attempt = store.load_attempt(&aid).map_err(ApiError::from)?;
    Ok(Json(crate::exam::public_attempt(&attempt)))
}

pub async fn start_attempt(
    State(state): State<AppState>,
    Path((id, aid)): Path<(String, String)>,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let store = store_for(&state, &id)?;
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
    let parsed: SubmitBody =
        serde_json::from_str(&body).map_err(|_| ApiError::Fs(FsError::UnsafePath))?;
    let store = store_for(&state, &id)?;
    let attempt = store.submit(&aid, parsed).map_err(ApiError::from)?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "exam" }));
    let auto_grade = crate::config::Config::load()
        .settings
        .get("auto_grade")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if auto_grade && crate::exam::grading::has_pending(&attempt) {
        let client_ip = trust
            .as_ref()
            .map_or("", |Extension(trust)| trust.client_ip.as_str());
        let learner = super::lessons::learner_from_request(&headers, &remote, client_ip);
        if check_guest_ai(&store_jobs, &learner).is_ok()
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
    }
    // after submit return full attempt (not public redacted)
    Ok(Json(serde_json::to_value(&attempt).unwrap_or(json!({}))))
}

pub async fn abandon_attempt(
    State(state): State<AppState>,
    Path((id, aid)): Path<(String, String)>,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let store = store_for(&state, &id)?;
    store.abandon(&aid).map_err(ApiError::from)?;
    Ok(Json(json!({"ok": true})))
}

pub async fn summary(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let store = store_for(&state, &id)?;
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
