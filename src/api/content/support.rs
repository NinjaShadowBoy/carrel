//! Shared path, JSON and time helpers for the course-content routes.

use crate::{
    api::ApiError,
    app::AppState,
    fsutil::{self, FsError},
};
use axum::{
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::de::DeserializeOwned;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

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
    match fs::read(path) {
        Ok(bytes) => {
            let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
            Ok(Some(serde_json::from_slice(bytes).map_err(FsError::from)?))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(FsError::Io(e).into()),
    }
}

pub fn read_text(path: &Path) -> String {
    fs::read_to_string(path)
        .map(|s| s.trim_start_matches('\u{feff}').to_owned())
        .unwrap_or_default()
}

/// UTC fields at second precision: ISO timestamp, compact date and compact time.
pub fn now_parts() -> (String, String, String) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs();
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    let time = format!("{:02}{:02}", rem / 3600, (rem % 3600) / 60);
    let date = format!("{year:04}{month:02}{day:02}");
    let iso = format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    );
    (iso, date, time)
}

pub fn now_utc() -> String {
    now_parts().0
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

pub fn file_response(name: &str, bytes: Vec<u8>) -> Response {
    let lower = name.to_ascii_lowercase();
    let ct = if lower.ends_with(".svg") {
        "image/svg+xml"
    } else if lower.ends_with(".json") {
        "application/json; charset=utf-8"
    } else if lower.ends_with(".pdf") {
        "application/pdf"
    } else if [
        ".md", ".txt", ".puml", ".iuml", ".tex", ".csv", ".html", ".htm",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
    {
        "text/plain; charset=utf-8"
    } else {
        "application/octet-stream"
    };
    let mut response = (StatusCode::OK, bytes).into_response();
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(ct));
    if lower.ends_with(".svg") {
        response.headers_mut().insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(
                "default-src 'none'; style-src 'unsafe-inline'; img-src data:",
            ),
        );
    }
    response
}
