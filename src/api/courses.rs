use crate::{
    api::{ApiError, course_cards, jobs::JobStore},
    app::AppState,
    fsutil,
};
use axum::{
    Json,
    extract::{Extension, Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct FileQuery {
    path: String,
}

pub async fn list(
    State(state): State<AppState>,
    Extension(store): Extension<JobStore>,
) -> Result<impl IntoResponse, ApiError> {
    let mut cards = state.courses()?;
    for card in &mut cards {
        course_cards::enrich_card(&state, card, &store);
    }
    Ok(Json(cards))
}

pub async fn detail(
    State(state): State<AppState>,
    Extension(store): Extension<JobStore>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let Some(mut detail) = state.course_detail(&id)? else {
        return Err(ApiError::NotFound("unknown course"));
    };
    course_cards::enrich_card(&state, &mut detail.card, &store);
    detail.weak_concepts = course_cards::weak_concepts_for(&state, &id);
    Ok(Json(detail))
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
    Ok(file_response(&q.path, bytes))
}

/// Course-file bytes with Go's MIME, CSP and `Content-Disposition` headers.
/// Kept here so the `/file` route and shared content assets use one source.
pub fn file_response(name: &str, bytes: Vec<u8>) -> Response {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let lower = base.to_ascii_lowercase();
    let ext = lower.rsplit_once('.').map_or("", |(_, ext)| ext);
    let ct = match ext {
        "svg" => "image/svg+xml",
        "json" => "application/json; charset=utf-8",
        "md" | "puml" | "iuml" | "txt" | "tex" | "java" | "ex" | "exs" | "go" | "py" | "c"
        | "h" | "sql" | "csv" | "html" | "htm" => "text/plain; charset=utf-8",
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "xml" => "text/xml; charset=utf-8",
        "zip" => "application/zip",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    };
    let disposition = format!("inline; filename*=UTF-8''{}", percent_encode(base));
    let disposition = HeaderValue::from_str(&disposition)
        .unwrap_or_else(|_| HeaderValue::from_static("inline; filename=\"file\""));
    let mut response = (StatusCode::OK, bytes).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(ct));
    headers.insert(header::CONTENT_DISPOSITION, disposition);
    if ext == "svg" {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(
                "default-src 'none'; style-src 'unsafe-inline'; img-src data:",
            ),
        );
    }
    response
}

fn percent_encode(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for byte in name.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}
