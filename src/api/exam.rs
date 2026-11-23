use super::exam_domain::store::Store;
use super::exam_domain::types::{NewOpts, SubmitBody};
use crate::api::ApiError;
use crate::app::AppState;
use crate::fsutil::{self, FsError};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde_json::json;

fn store_for(state: &AppState, id: &str) -> Result<Store, ApiError> {
    if !fsutil::valid_name(id) {
        return Err(ApiError::NotFound("unknown course"));
    }
    let course = state
        .library
        .course(id)?
        .ok_or(ApiError::NotFound("unknown course"))?;
    let root = std::path::Path::new(&state.library_root_display);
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
    Ok((
        StatusCode::OK,
        Json(super::exam_domain::public_attempt(&attempt)),
    ))
}

pub async fn get_attempt(
    State(state): State<AppState>,
    Path((id, aid)): Path<(String, String)>,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let store = store_for(&state, &id)?;
    let attempt = store.load_attempt(&aid).map_err(ApiError::from)?;
    Ok(Json(super::exam_domain::public_attempt(&attempt)))
}

pub async fn start_attempt(
    State(state): State<AppState>,
    Path((id, aid)): Path<(String, String)>,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let store = store_for(&state, &id)?;
    let attempt = store.start(&aid).map_err(ApiError::from)?;
    Ok(Json(super::exam_domain::public_attempt(&attempt)))
}

pub async fn submit_attempt(
    State(state): State<AppState>,
    Path((id, aid)): Path<(String, String)>,
    body: String,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let parsed: SubmitBody =
        serde_json::from_str(&body).map_err(|_| ApiError::Fs(FsError::UnsafePath))?;
    let store = store_for(&state, &id)?;
    let attempt = store.submit(&aid, parsed).map_err(ApiError::from)?;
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
    if !store.has_bank() {
        // still return summary with empty attempts
        let v = json!({"attempts": [], "total_attempts": 0, "total": 0});
        return Ok(Json(v));
    }
    let v = store.summary_value().map_err(ApiError::from)?;
    Ok(Json(v))
}
