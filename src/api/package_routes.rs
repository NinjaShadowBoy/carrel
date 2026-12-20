//! HTTP routes for offline manifests and `.carrel` packages.

use super::{
    ApiError,
    event_hub::EventHub,
    lifecycle_routes::DeleteResponse,
    upload::{PartData, UploadSpill, from_extension, package_multipart_error, read_part},
};
use crate::app::AppState;
use crate::fsutil;
use crate::library::notebook_export::{self, ExportFormat, NotebookExportError};
use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Extension, FromRequest, Multipart, Path, Query, Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::json;
use std::io::Read as _;
use std::path::PathBuf;
use std::sync::Arc;
use tokio_stream::{StreamExt as _, wrappers::ReceiverStream};

#[path = "packages/mod.rs"]
mod packages;

use packages::{ExportQuery, FormFields, ImportQuery, MAX_BYTES};

pub fn router() -> Router<AppState> {
    // Multipart is streamed from the body, so only these two routes own the
    // 300 MiB cap; the pending-import JSON route keeps the API-wide 32 MiB.
    let imports = Router::new()
        .route("/import/inspect", post(inspect))
        .route("/import", post(import))
        .layer(DefaultBodyLimit::max(MAX_BYTES as usize));
    Router::new()
        .route("/courses/{id}/offline", get(offline))
        .route("/courses/{id}/export", get(export))
        .route("/courses/{id}/export/notebook", get(export_notebook))
        .route("/imports/pending", get(pending).delete(delete_pending))
        .route("/imports/pending/import", post(import_pending))
        .merge(imports)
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
    let (mut temp, filename) =
        tokio::task::spawn_blocking(move || packages::export(&state, &id, query))
            .await
            .map_err(|err| ApiError::BadRequest(format!("export failed: {err}")))??;
    let disposition = format!("attachment; filename=\"{filename}\"");
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(4);
    tokio::task::spawn_blocking(move || {
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            match temp.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if tx
                        .blocking_send(Ok(Bytes::copy_from_slice(&buf[..n])))
                        .is_err()
                    {
                        break;
                    }
                }
                Err(err) => {
                    let _ = tx.blocking_send(Err(err));
                    break;
                }
            }
        }
    });
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/zip"),
            (header::CONTENT_DISPOSITION, disposition.as_str()),
        ],
        Body::from_stream(ReceiverStream::new(rx)),
    )
        .into_response())
}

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

/// Read a package from a raw zip/octet-stream body or the `file` field of a
/// multipart form, mirroring Go's `readUpload`. Both shapes share a 300 MiB cap.
/// Parts over 1 MiB stream to the injected spiller without reloading into RAM.
async fn package_body(
    req: Request,
    state: &AppState,
    spill: &dyn UploadSpill,
) -> Result<(PartData, FormFields), ApiError> {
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
            return Err(ApiError::UnsupportedMedia(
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
    if !is_multipart {
        let mut part = spill.begin("body", 1 << 20);
        let mut total = 0u64;
        let mut stream = body.into_data_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(upload_body_error)?;
            total = total.saturating_add(chunk.len() as u64);
            if total > MAX_BYTES {
                return Err(too_large());
            }
            part.push(&chunk).map_err(|error| {
                ApiError::BadRequest(format!("bad upload: failed to spill part: {error}"))
            })?;
        }
        let data = part.finish().map_err(|error| {
            ApiError::BadRequest(format!("bad upload: failed to spill part: {error}"))
        })?;
        return Ok((data, FormFields::default()));
    }

    // Stream file parts straight from the body: no whole-form byte buffer.
    let form_request = Request::from_parts(parts, body);
    let mut multipart = Multipart::from_request(form_request, state)
        .await
        .map_err(|err| ApiError::BadRequest(format!("bad upload: {err}")))?;
    let mut file = None;
    let mut fields = FormFields::default();
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(package_multipart_error)?
    {
        let name = field.name().unwrap_or("").to_owned();
        match name.as_str() {
            // Go keeps the first `file` part; later parts are ignored.
            "file" if file.is_none() => {
                file = Some(read_part(field, 1 << 20, spill, package_multipart_error).await?);
            }
            "target" | "name" | "overwrite" => {
                let value = field.text().await.map_err(package_multipart_error)?;
                // Go's r.MultipartForm.Value[k][0] wins: ignore later duplicates.
                match name.as_str() {
                    "target" if fields.target.is_none() => fields.target = Some(value),
                    "name" if fields.name.is_none() => fields.name = Some(value),
                    "overwrite" if fields.overwrite.is_none() => fields.overwrite = Some(value),
                    _ => {}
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
    spill: Option<Extension<Arc<dyn UploadSpill>>>,
    req: Request,
) -> Result<Response, ApiError> {
    let spill = from_extension(spill);
    let (part, _) = package_body(req, &state, spill.as_ref()).await?;
    let reader = part.into_reader()?;
    let inspected = tokio::task::spawn_blocking(move || packages::inspect_reader(&state, reader))
        .await
        .map_err(|err| ApiError::BadRequest(format!("inspect failed: {err}")))?
        .map_err(ApiError::from)?;
    Ok(Json(inspected).into_response())
}

/// Mirror Go's `publishImport`: the views refetch on these events.
pub fn publish_import(hub: &EventHub, result: &crate::model::ImportResult) {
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
    spill: Option<Extension<Arc<dyn UploadSpill>>>,
    req: Request,
) -> Result<Response, ApiError> {
    let spill = from_extension(spill);
    let (part, fields) = package_body(req, &state, spill.as_ref()).await?;
    let input = packages::Input::from_query_and_form(query, fields);
    let reader = part.into_reader()?;
    let result =
        tokio::task::spawn_blocking(move || packages::import_reader(&state, input, reader))
            .await
            .map_err(|err| ApiError::BadRequest(format!("import failed: {err}")))?
            .map_err(ApiError::from)?;
    publish_import(&hub, &result);
    Ok(Json(result).into_response())
}

pub async fn pending(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    let items = tokio::task::spawn_blocking(move || packages::pending(&state))
        .await
        .map_err(|err| ApiError::BadRequest(format!("pending scan failed: {err}")))?
        .map_err(ApiError::from)?;
    Ok(Json(items))
}

pub async fn import_pending(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Json(input): Json<crate::model::PendingImportRequest>,
) -> Result<Response, ApiError> {
    let result = tokio::task::spawn_blocking(move || packages::import_pending(&state, input))
        .await
        .map_err(|err| ApiError::BadRequest(format!("import failed: {err}")))?
        .map_err(ApiError::from)?;
    publish_import(&hub, &result);
    Ok(Json(result).into_response())
}

#[derive(Deserialize, Default)]
pub struct DeletePendingQuery {
    #[serde(default)]
    path: String,
}

pub async fn delete_pending(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Query(q): Query<DeletePendingQuery>,
) -> Result<Json<DeleteResponse>, ApiError> {
    let rel = q.path.trim();
    if rel.is_empty() || !rel.to_ascii_lowercase().ends_with(".carrel") {
        return Err(ApiError::BadRequest(
            "path must point to a .carrel package".into(),
        ));
    }
    let clean = rel.replace('\\', "/");
    fsutil::check_rel(&clean)?;
    let root = PathBuf::from(state.library_root_display());
    let first = clean.split('/').next().unwrap_or("");
    let restricted = packages::util::restricted_folders(&root);
    if restricted.contains(&first.to_ascii_lowercase()) || packages::util::skip_dir(first) {
        return Err(ApiError::BadRequest(
            "the package is in a restricted folder".into(),
        ));
    }
    let target = fsutil::safe_join(&root, &clean)?;
    if !target.is_file() {
        return Ok(Json(DeleteResponse::idempotent()));
    }
    fsutil::with_path_lock(&target, || -> Result<(), ApiError> {
        let _ = fsutil::backup_file(&target);
        fsutil::remove_if_exists(&target)?;
        Ok(())
    })?;
    hub.publish(json!({ "type": "changed", "what": "course" }));
    Ok(Json(DeleteResponse::permanent(None)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::app_with_events;
    use tower::ServiceExt;

    fn write_course(root: &std::path::Path, id: &str, restricted: bool) {
        let study = root.join(id).join("study");
        std::fs::create_dir_all(study.join("digest")).unwrap();
        std::fs::write(
            study.join("course.json"),
            serde_json::json!({
                "title": "Test Course",
                "short": "TST",
                "languages": ["fr", "en"],
                "primary_language": "en",
                "mode": "materials",
                "restricted": restricted
            })
            .to_string(),
        )
        .unwrap();
    }

    async fn get_export(router: &Router, uri: &str) -> (StatusCode, axum::http::HeaderMap, String) {
        let req = Request::builder()
            .method("GET")
            .uri(uri)
            .header(header::HOST, "127.0.0.1:4517")
            .body(Body::empty())
            .unwrap();
        let resp = router.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let headers = resp.headers().clone();
        let body = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
            .await
            .unwrap();
        (status, headers, String::from_utf8_lossy(&body).into_owned())
    }

    #[tokio::test]
    async fn notebook_export_route_serves_txt_md_and_enforces_gates() {
        let tmp = tempfile::tempdir().unwrap();
        write_course(tmp.path(), "Cloud Fundamentals", false);
        write_course(tmp.path(), "SEC", true);

        let state = AppState::new(tmp.path(), "0.0.0-test").unwrap();
        let router = app_with_events(state, tmp.path().join("web"), Arc::new(EventHub::default()));

        let (status, headers, body) =
            get_export(&router, "/api/courses/Cloud%20Fundamentals/export/notebook").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("text/plain; charset=utf-8")
        );
        assert_eq!(
            headers
                .get(header::CONTENT_DISPOSITION)
                .and_then(|v| v.to_str().ok()),
            Some("attachment; filename=\"cloud-fundamentals-notebooklm.txt\"")
        );
        assert!(body.contains("PROVENANCE CONTRACT"));
        assert!(body.contains("TIER 1 — SOURCE OF TRUTH"));

        let (status, headers, _) = get_export(
            &router,
            "/api/courses/Cloud%20Fundamentals/export/notebook?format=md",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("text/markdown; charset=utf-8")
        );
        assert_eq!(
            headers
                .get(header::CONTENT_DISPOSITION)
                .and_then(|v| v.to_str().ok()),
            Some("attachment; filename=\"cloud-fundamentals-notebooklm.md\"")
        );

        let (status, _, _) = get_export(
            &router,
            "/api/courses/Cloud%20Fundamentals/export/notebook?format=pdf",
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (status, _, _) = get_export(&router, "/api/courses/SEC/export/notebook").await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        let (status, _, _) = get_export(&router, "/api/courses/Missing/export/notebook").await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let (status, _, _) = get_export(&router, "/api/courses/%2e%2e/export/notebook").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
}
