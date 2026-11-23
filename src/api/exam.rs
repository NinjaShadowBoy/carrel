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
use std::collections::HashMap;

fn store_for(state: &AppState, id: &str) -> Result<Store, ApiError> {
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
    let today: String = super::exam_domain::store::now_iso()
        .chars()
        .take(10)
        .collect();
    if !store.has_bank() {
        let empty = super::exam_domain::summary::empty_summary(&id, &today);
        return Ok(Json(
            serde_json::to_value(empty).map_err(|error| ApiError::Fs(FsError::Json(error)))?,
        ));
    }
    let syllabus = state.library().syllabus(&id).map_err(ApiError::from)?;
    let mut lessons: HashMap<String, Vec<String>> = HashMap::new();
    for module in &syllabus.modules {
        for lesson in &module.lessons {
            for concept in &lesson.concepts {
                lessons
                    .entry(concept.clone())
                    .or_default()
                    .push(lesson.id.clone());
            }
        }
    }
    let v = store.summary_value(&lessons).map_err(ApiError::from)?;
    Ok(Json(v))
}
