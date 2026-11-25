//! Routes for folder picking, report drafting and debug log readouts.
//! Owned by the system wave; add handlers without editing api/mod.rs.

use crate::app::AppState;
use crate::model::AppInfo;
use axum::{
    Json, Router,
    extract::rejection::JsonRejection,
    extract::{Extension, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use serde::Deserialize;
use std::sync::Arc;

#[path = "system/mod.rs"]
pub mod system;

use super::ApiError;
use super::jobs::JobStore;
use system::{
    ClientError, DebugLogRing, DirList, DirQuery, JobQuery, LogQuery, LogResponse, Report,
};

pub fn router() -> Router<AppState> {
    crate::telemetry::init_from_env();
    // `serve` installs a process ring; embedded/test routers keep isolated rings.
    let ring = system::process_ring_if_set().unwrap_or_else(|| Arc::new(DebugLogRing::default()));
    Router::new()
        .route("/fs/dirs", get(fs_dirs))
        .route("/report", get(report))
        .route("/debug/logs", get(debug_logs))
        .route("/debug/client-error", post(client_error))
        .route("/app/library", post(set_library))
        .layer(Extension(ring))
}

#[derive(Deserialize)]
struct LibraryBody {
    path: String,
    #[serde(default)]
    create: bool,
}

async fn set_library(
    State(state): State<AppState>,
    payload: Result<Json<LibraryBody>, JsonRejection>,
) -> Result<Json<AppInfo>, ApiError> {
    let Json(body) = payload.map_err(|error| ApiError::BadRequest(error.body_text()))?;
    state
        .set_library(&body.path, body.create)
        .map_err(|error| ApiError::BadRequest(error.to_string()))?;
    let info_state = state.clone();
    let info = tokio::task::spawn_blocking(move || info_state.info(false))
        .await
        .unwrap_or_else(|_| state.info(false));
    Ok(Json(info))
}

async fn fs_dirs(Query(query): Query<DirQuery>) -> Result<Json<DirList>, ApiError> {
    Ok(Json(system::list_dirs(
        query.path.as_deref().unwrap_or(""),
    )?))
}

async fn report(
    State(state): State<AppState>,
    Query(query): Query<JobQuery>,
    Extension(store): Extension<JobStore>,
    Extension(ring): Extension<Arc<DebugLogRing>>,
) -> Json<Report> {
    // shortcut: reads the 100-job store snapshot directly; upgrade when report
    // must see jobs past the cap (Go's Report fetches one job by id instead).
    let jobs = store.list();
    Json(system::build_report(
        &state,
        query.job.as_deref().unwrap_or(""),
        &jobs,
        &ring,
    ))
}

async fn debug_logs(
    State(state): State<AppState>,
    Query(query): Query<LogQuery>,
    Extension(ring): Extension<Arc<DebugLogRing>>,
) -> Json<LogResponse> {
    let home = crate::fsutil::home_dir_string();
    let root_display = state.library_root_display();
    let entries = ring
        .recent_where(system::log_limit(query.limit.as_deref()), query.keep())
        .into_iter()
        .map(|mut entry| {
            entry.msg = system::scrub(&entry.msg, &home, &root_display);
            if let Some(attrs) = entry.attrs.as_mut() {
                for value in attrs.values_mut() {
                    *value = system::scrub(value, &home, &root_display);
                }
            }
            entry
        })
        .collect();
    Json(LogResponse {
        entries,
        log_file: crate::telemetry::log_file(),
    })
}

async fn client_error(
    State(state): State<AppState>,
    Extension(ring): Extension<Arc<DebugLogRing>>,
    payload: Result<Json<ClientError>, JsonRejection>,
) -> Result<StatusCode, ApiError> {
    let Json(body) = payload.map_err(|error| ApiError::BadRequest(error.body_text()))?;
    let root_display = state.library_root_display();
    let entry = system::record_client_error(&ring, body, &root_display);
    crate::telemetry::log(entry);
    Ok(StatusCode::NO_CONTENT)
}
