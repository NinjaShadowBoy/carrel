use super::ApiError;
use crate::app::AppState;
use crate::library::notebook_export::{self, ExportFormat, NotebookExportError};
use axum::{
    extract::{Path, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Deserialize, Default)]
pub struct NotebookExportQuery {
    #[serde(default)]
    format: Option<String>,
}

/// Export a single UTF-8 context dump ready for Gemini Notebook / NotebookLM.
pub async fn export_notebook(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<NotebookExportQuery>,
) -> Result<Response, ApiError> {
    let format = ExportFormat::parse(query.format.as_deref()).map_err(|err| match err {
        NotebookExportError::InvalidFormat(msg) => ApiError::BadRequest(msg),
        other => ApiError::BadRequest(other.to_string()),
    })?;
    let result = tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(state.library_root_display());
        notebook_export::export_course_notebook(&state.library(), &root, &id, format)
    })
    .await
    .map_err(|err| ApiError::BadRequest(format!("notebook export failed: {err}")))?
    .map_err(|err| match err {
        NotebookExportError::NotFound => ApiError::NotFound("unknown course"),
        NotebookExportError::Restricted => ApiError::ForbiddenWithHint {
            message: err.to_string(),
            hint: "Restricted courses cannot be exported automatically.".to_owned(),
        },
        NotebookExportError::InvalidFormat(msg) => ApiError::BadRequest(msg),
        NotebookExportError::Fs(fs_err) => ApiError::Fs(fs_err),
    })?;
    let disposition = format!("attachment; filename=\"{}\"", result.filename);
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, result.content_type),
            (header::CONTENT_DISPOSITION, disposition.as_str()),
        ],
        result.content,
    )
        .into_response())
}
