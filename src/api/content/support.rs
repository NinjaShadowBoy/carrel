//! Shared path, JSON and time helpers for the course-content routes.

use crate::{api::ApiError, app::AppState, fsutil, timeutil};
use axum::response::Response;
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};

pub fn course_dir(state: &AppState, id: &str) -> Result<PathBuf, ApiError> {
    if state.library().course(id)?.is_none() {
        return Err(ApiError::NotFound("unknown course"));
    }
    let root_display = state.library_root_display();
    Ok(fsutil::safe_join(Path::new(&root_display), id)?)
}

pub fn lesson_dir(state: &AppState, id: &str, lid: &str) -> Result<PathBuf, ApiError> {
    let course = course_dir(state, id)?;
    if !fsutil::valid_name(lid) {
        return Err(ApiError::NotFound("unknown lesson"));
    }
    let dir = fsutil::safe_join(&course.join("study").join("lessons"), lid)?;
    if !dir.is_dir() {
        return Err(ApiError::NotFound("unknown lesson"));
    }
    Ok(dir)
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, ApiError> {
    Ok(fsutil::read_json(path)?)
}

pub fn read_text(path: &Path) -> String {
    fsutil::read_text_or_empty(path)
}

/// UTC fields at second precision: ISO timestamp, compact date and compact time.
pub fn now_parts() -> (String, String, String) {
    timeutil::now_compact_parts()
}

pub fn now_utc() -> String {
    timeutil::now_iso()
}

pub fn file_response(name: &str, bytes: Vec<u8>) -> Response {
    // Shared with GET /api/courses/{id}/file so both paths send Go's headers.
    crate::api::courses::file_response(name, bytes)
}
