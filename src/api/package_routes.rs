//! HTTP routes for offline manifests and `.carrel` packages.

use super::{ApiError, event_hub::EventHub};
use crate::app::AppState;
use axum::{
    Json, Router,
    body::Body,
    extract::{Extension, Path, Query, Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::json;
use std::sync::Arc;

#[path = "packages/mod.rs"]
mod packages;

use packages::{ExportQuery, ImportQuery};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/courses/{id}/offline", get(offline))
        .route("/courses/{id}/export", get(export))
        .route("/import/inspect", post(inspect))
        .route("/import", post(import))
        .route("/imports/pending", get(pending))
        .route("/imports/pending/import", post(import_pending))
}

pub async fn offline(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    Ok(Json(packages::offline(&state, &id)?))
}

pub async fn export(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ExportQuery>,
) -> Result<Response, ApiError> {
    let (bytes, filename) = packages::export(&state, &id, query)?;
    let disposition = format!("attachment; filename=\"{filename}\"");
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/zip"),
            (header::CONTENT_DISPOSITION, disposition.as_str()),
        ],
        Body::from(bytes),
    )
        .into_response())
}

/// Accept raw zip bytes with `application/zip` or no content type.
async fn zip_body(req: Request) -> Result<Vec<u8>, ApiError> {
    let (parts, body) = req.into_parts();
    if let Some(value) = parts.headers.get(header::CONTENT_TYPE) {
        let value = value
            .to_str()
            .map_err(|_| ApiError::BadRequest("invalid Content-Type".into()))?;
        let mime = value
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if mime != "application/zip" && mime != "application/octet-stream" {
            return Err(ApiError::BadRequest(
                "expected application/zip or no Content-Type".to_owned(),
            ));
        }
    }
    let bytes = axum::body::to_bytes(body, usize::MAX)
        .await
        .map_err(|err| ApiError::BadRequest(err.to_string()))?;
    Ok(bytes.to_vec())
}

pub async fn inspect(
    State(state): State<AppState>,
    req: Request,
) -> Result<impl IntoResponse, ApiError> {
    let bytes = zip_body(req).await?;
    Ok(Json(packages::inspect(&state, &bytes)?))
}

/// Mirror Go's `publishImport`: the views refetch on these events.
pub(crate) fn publish_import(hub: &EventHub, result: &crate::model::ImportResult) {
    let course = &result.course;
    match result.kind.as_str() {
        "course" => hub.publish(json!({ "type": "changed", "course": course, "what": "course" })),
        "lesson" => {
            hub.publish(json!({ "type": "changed", "course": course, "what": "syllabus" }));
            let mut event = json!({ "type": "changed", "course": course, "what": "lesson" });
            if let Some(lesson) = result.lesson.as_deref() {
                event["id"] = json!(lesson);
            }
            hub.publish(event);
            if result.added.terms > 0 {
                hub.publish(json!({ "type": "changed", "course": course, "what": "glossary" }));
            }
            if result.added.concepts > 0 || result.added.topics > 0 {
                hub.publish(json!({ "type": "changed", "course": course, "what": "exam" }));
            }
        }
        "exam" => hub.publish(json!({ "type": "changed", "course": course, "what": "exam" })),
        _ => {}
    }
}

pub async fn import(
    State(state): State<AppState>,
    Query(query): Query<ImportQuery>,
    Extension(hub): Extension<Arc<EventHub>>,
    req: Request,
) -> Result<impl IntoResponse, ApiError> {
    let bytes = zip_body(req).await?;
    let result = packages::import(&state, packages::Input::from_query(query), &bytes)?;
    publish_import(&hub, &result);
    Ok(Json(result))
}

pub async fn pending(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    Ok(Json(packages::pending(&state)?))
}

#[derive(Debug, serde::Deserialize)]
pub struct PendingImportBody {
    pub path: String,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub overwrite: bool,
}

pub async fn import_pending(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Json(body): Json<PendingImportBody>,
) -> Result<impl IntoResponse, ApiError> {
    let input = crate::model::PendingImportRequest {
        path: body.path,
        target: body.target,
        name: body.name,
        overwrite: body.overwrite,
    };
    let result = packages::import_pending(&state, input)?;
    publish_import(&hub, &result);
    Ok(Json(result))
}
