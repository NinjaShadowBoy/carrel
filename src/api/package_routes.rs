//! HTTP routes for offline manifests and `.carrel` packages.

use super::{ApiError, event_hub::EventHub};
use crate::app::AppState;
use axum::{
    Json, Router,
    body::Body,
    extract::{
        DefaultBodyLimit, Extension, FromRequest, Multipart, Path, Query, Request, State,
        multipart::MultipartError,
    },
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::json;
use std::sync::Arc;

#[path = "packages/mod.rs"]
mod packages;

use packages::{ExportQuery, FormFields, ImportQuery, MAX_BYTES};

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

fn too_large() -> ApiError {
    ApiError::TooLarge("the package is larger than 300 MB".to_owned())
}

fn upload_body_error(err: axum::Error) -> ApiError {
    // `to_bytes` reports an exceeded limit as a `LengthLimitError` source.
    if std::error::Error::source(&err)
        .is_some_and(|source| source.to_string() == "length limit exceeded")
    {
        too_large()
    } else {
        ApiError::BadRequest(format!("bad upload: {err}"))
    }
}

fn upload_multipart_error(err: MultipartError) -> ApiError {
    if err.status() == StatusCode::PAYLOAD_TOO_LARGE {
        too_large()
    } else {
        ApiError::BadRequest(format!("bad upload: {err}"))
    }
}

/// Read a package from a raw zip/octet-stream body or the `file` field of a
/// multipart form, mirroring Go's `readUpload`. Both shapes share a 300 MiB cap.
async fn package_body(req: Request, state: &AppState) -> Result<(Vec<u8>, FormFields), ApiError> {
    let (parts, body) = req.into_parts();
    let content_type = parts.headers.get(header::CONTENT_TYPE).cloned();
    let mime = content_type
        .as_ref()
        .and_then(|value| value.to_str().ok())
        .map(|value| {
            value
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        })
        .unwrap_or_default();
    let is_multipart = match mime.as_str() {
        "" | "application/zip" | "application/octet-stream" => false,
        "multipart/form-data" => true,
        _ => {
            return Err(ApiError::BadRequest(
                "expected application/zip, application/octet-stream or multipart/form-data"
                    .to_owned(),
            ));
        }
    };
    if parts
        .headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .is_some_and(|len| len > MAX_BYTES)
    {
        return Err(too_large());
    }
    let bytes = axum::body::to_bytes(body, MAX_BYTES as usize)
        .await
        .map_err(upload_body_error)?;
    if !is_multipart {
        return Ok((bytes.to_vec(), FormFields::default()));
    }

    let mut builder = Request::builder().method("POST").uri("/");
    if let Some(value) = &content_type {
        builder = builder.header(header::CONTENT_TYPE, value.clone());
    }
    let mut form_request = builder.body(Body::from(bytes)).map_err(|_| {
        ApiError::BadRequest("bad upload: invalid multipart Content-Type".to_owned())
    })?;
    // `Multipart` otherwise applies axum's 2 MiB default body limit.
    DefaultBodyLimit::disable().apply(&mut form_request);
    let mut multipart = Multipart::from_request(form_request, state)
        .await
        .map_err(|err| ApiError::BadRequest(format!("bad upload: {err}")))?;
    let mut file = None;
    let mut fields = FormFields::default();
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(upload_multipart_error)?
    {
        let name = field.name().unwrap_or("").to_owned();
        match name.as_str() {
            // Go keeps the first `file` part; later parts are ignored.
            "file" if file.is_none() => {
                file = Some(
                    field
                        .bytes()
                        .await
                        .map_err(upload_multipart_error)?
                        .to_vec(),
                );
            }
            "target" | "name" | "overwrite" => {
                let value = field.text().await.map_err(upload_multipart_error)?;
                match name.as_str() {
                    "target" => fields.target = Some(value),
                    "name" => fields.name = Some(value),
                    _ => fields.overwrite = Some(value),
                }
            }
            _ => {}
        }
    }
    let file =
        file.ok_or_else(|| ApiError::BadRequest("the form has no \"file\" field".to_owned()))?;
    Ok((file, fields))
}

pub async fn inspect(
    State(state): State<AppState>,
    req: Request,
) -> Result<impl IntoResponse, ApiError> {
    let (bytes, _) = package_body(req, &state).await?;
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
    let (bytes, fields) = package_body(req, &state).await?;
    let input = packages::Input::from_query_and_form(query, fields);
    let result = packages::import(&state, input, &bytes)?;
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
