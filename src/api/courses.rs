use crate::{
    api::{ApiError, course_cards, jobs::JobStore, listener::RequestTrust},
    app::AppState,
    fsutil,
    remote::RemoteState,
};
use axum::{
    Json,
    extract::{Extension, Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
pub struct FileQuery {
    path: String,
}

pub async fn list(
    State(state): State<AppState>,
    Extension(store): Extension<JobStore>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
) -> Result<impl IntoResponse, ApiError> {
    let learner = super::lessons::request_learner(&headers, &remote, trust.as_ref());
    let mut cards = state.courses()?;
    for card in &mut cards {
        course_cards::enrich_card_for(&state, card, &store, &learner);
    }
    Ok(Json(cards))
}

pub async fn detail(
    State(state): State<AppState>,
    Extension(store): Extension<JobStore>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let learner = super::lessons::request_learner(&headers, &remote, trust.as_ref());
    let Some(mut detail) = state.course_detail(&id)? else {
        return Err(ApiError::NotFound("unknown course"));
    };
    course_cards::enrich_card_for(&state, &mut detail.card, &store, &learner);
    detail.weak_concepts = course_cards::weak_concepts_for_learner(&state, &id, &learner);
    let root_display = state.library_root_display();
    let dir = fsutil::safe_join(std::path::Path::new(&root_display), &id)?;
    Ok(super::json_with_etag(
        detail,
        &super::lifecycle_routes::course_etag(&dir),
    ))
}

pub async fn file(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Query(q): Query<FileQuery>,
) -> Result<impl IntoResponse, ApiError> {
    if state.library().course(&id)?.is_none() {
        return Err(ApiError::NotFound("unknown course"));
    }
    let root_display = state.library_root_display();
    let root = std::path::Path::new(&root_display);
    let course_dir = fsutil::safe_join(root, &id)?;
    let target = fsutil::safe_join(&course_dir, &q.path)?;
    let rel = target
        .strip_prefix(&course_dir)
        .map_err(|_| ApiError::Fs(fsutil::FsError::UnsafePath))?;
    if rel
        .components()
        .find_map(|component| match component {
            std::path::Component::Normal(first) => Some(first),
            _ => None,
        })
        .is_some_and(|first| first.to_string_lossy().eq_ignore_ascii_case("study"))
    {
        return Err(ApiError::BadRequest(
            "study files cannot be served from /file".to_owned(),
        ));
    }
    let meta = std::fs::metadata(&target).map_err(fsutil::FsError::from)?;
    if meta.is_dir() {
        return Err(ApiError::NotFound("not found"));
    }
    let last_modified = meta.modified().ok();
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let ims = headers
        .get(header::IF_MODIFIED_SINCE)
        .and_then(|v| v.to_str().ok());
    serve_file_path(&q.path, &target, meta.len(), last_modified, range, ims)
}

/// Course-file bytes with Go's MIME, CSP and `Content-Disposition` headers.
/// Kept here so the `/file` route and shared content assets use one source.
pub fn file_response(name: &str, bytes: Vec<u8>) -> Response {
    let (ct, disposition, csp) = file_headers(name);
    let mut response = (StatusCode::OK, bytes).into_response();
    apply_file_headers(&mut response, ct, disposition, None, csp, None);
    response
}

fn serve_file_path(
    name: &str,
    path: &std::path::Path,
    total: u64,
    last_modified: Option<std::time::SystemTime>,
    range: Option<&str>,
    if_modified_since: Option<&str>,
) -> Result<Response, ApiError> {
    let (ct, disposition, csp) = file_headers(name);
    let lm_header = last_modified
        .map(httpdate::fmt_http_date)
        .and_then(|lm| HeaderValue::from_str(&lm).ok());

    let (mut response, content_range) = if let (Some(lm), Some(ims)) =
        (last_modified, if_modified_since)
        && !modified_since(lm, ims)
    {
        (StatusCode::NOT_MODIFIED.into_response(), None)
    } else if let Some(range) = range {
        match parse_single_range(range, total) {
            Some((start, end)) => {
                use std::io::{Read, Seek, SeekFrom};
                let mut file = std::fs::File::open(path).map_err(fsutil::FsError::from)?;
                file.seek(SeekFrom::Start(start))
                    .map_err(fsutil::FsError::from)?;
                let len = (end - start + 1) as usize;
                let mut slice = vec![0u8; len];
                file.read_exact(&mut slice).map_err(fsutil::FsError::from)?;
                (
                    (StatusCode::PARTIAL_CONTENT, slice).into_response(),
                    Some(format!("bytes {start}-{end}/{total}")),
                )
            }
            None => (
                StatusCode::RANGE_NOT_SATISFIABLE.into_response(),
                Some(format!("bytes */{total}")),
            ),
        }
    } else {
        let bytes = std::fs::read(path).map_err(fsutil::FsError::from)?;
        ((StatusCode::OK, bytes).into_response(), None)
    };

    apply_file_headers(
        &mut response,
        ct,
        disposition,
        lm_header.as_ref(),
        csp,
        content_range,
    );
    Ok(response)
}

fn apply_file_headers(
    response: &mut Response,
    ct: &'static str,
    disposition: HeaderValue,
    lm_header: Option<&HeaderValue>,
    csp: Option<HeaderValue>,
    content_range: Option<String>,
) {
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(ct));
    headers.insert(header::CONTENT_DISPOSITION, disposition);
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Some(cr) = content_range
        && let Ok(v) = HeaderValue::from_str(&cr)
    {
        headers.insert(header::CONTENT_RANGE, v);
    }
    if let Some(lm) = lm_header.cloned() {
        headers.insert(header::LAST_MODIFIED, lm);
    }
    if let Some(csp) = csp {
        headers.insert(header::CONTENT_SECURITY_POLICY, csp);
    }
}

fn file_headers(name: &str) -> (&'static str, HeaderValue, Option<HeaderValue>) {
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
    let csp = match ext {
        "svg" => Some(HeaderValue::from_static(
            "default-src 'none'; style-src 'unsafe-inline'; img-src data:",
        )),
        "xml" => Some(HeaderValue::from_static("default-src 'none'; sandbox")),
        _ => None,
    };
    (ct, disposition, csp)
}

fn parse_single_range(header: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let parsed = http_range_header::parse_range_header(header.trim()).ok()?;
    let ranges = parsed.validate(total).ok()?;
    if ranges.len() != 1 {
        return None;
    }
    Some((*ranges[0].start(), *ranges[0].end()))
}

fn modified_since(last_modified: std::time::SystemTime, ims: &str) -> bool {
    let Ok(ims_time) = httpdate::parse_http_date(ims.trim()) else {
        return true;
    };
    let lm = last_modified
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let ims_secs = ims_time
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    lm > ims_secs
}

const RFC5987_SET: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

fn percent_encode(name: &str) -> String {
    percent_encoding::utf8_percent_encode(name, RFC5987_SET).to_string()
}
