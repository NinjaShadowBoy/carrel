use crate::{api::ApiError, app::AppState, fsutil};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::IntoResponse,
};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct FileQuery {
    path: String,
}

pub async fn list(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    Ok(Json(state.courses()?))
}

pub async fn detail(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    state
        .course_detail(&id)?
        .map(Json)
        .ok_or(ApiError::NotFound("unknown course"))
}

pub async fn file(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<FileQuery>,
) -> Result<impl IntoResponse, ApiError> {
    if state.library().course(&id)?.is_none() {
        return Err(ApiError::NotFound("unknown course"));
    }
    let root_display = state.library_root_display();
    let root = std::path::Path::new(&root_display);
    let course_dir = fsutil::safe_join(root, &id)?;
    let target = fsutil::safe_join(&course_dir, &q.path)?;
    let meta = std::fs::metadata(&target).map_err(fsutil::FsError::from)?;
    if meta.is_dir() {
        return Err(ApiError::NotFound("not found"));
    }
    let bytes = std::fs::read(&target).map_err(fsutil::FsError::from)?;
    let ct = content_type(&q.path);
    Ok((StatusCode::OK, [(header::CONTENT_TYPE, ct)], bytes))
}

fn content_type(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".md") || lower.ends_with(".txt") {
        "text/plain; charset=utf-8"
    } else if lower.ends_with(".pdf") {
        "application/pdf"
    } else {
        "application/octet-stream"
    }
}
