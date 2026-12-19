//! Routes for folder picking, report drafting and debug log readouts.
//! Owned by the system wave; add handlers without editing api/mod.rs.

use crate::app::AppState;
use crate::config::Config;
use crate::fsutil::FsError;
use crate::model::AppInfo;
use axum::{
    Json, Router,
    extract::rejection::JsonRejection,
    extract::{Extension, Query, State},
    http::StatusCode,
    routing::{delete, get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

#[path = "system/mod.rs"]
pub mod system;

use super::event_hub::EventHub;
use super::jobs::JobStore;
use super::lifecycle_routes::DeleteQuery;
use super::{ApiError, DependentRef};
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
        .route("/app/library", post(set_library).delete(close_library))
        .route("/app/library/recent", delete(remove_recent_library))
        .route("/app/shutdown", post(shutdown))
        .layer(Extension(ring))
}

/// Handle that lets the HTTP layer ask the server to drain and stop.
/// Installed by `server::start`; owner-only because it is a `POST`.
#[derive(Clone)]
pub struct ShutdownSignal(pub tokio::sync::watch::Sender<bool>);

/// Answer first, then flip the signal: graceful shutdown waits for in-flight
/// requests, so the JSON reply is flushed before the server drains.
async fn shutdown(Extension(signal): Extension<ShutdownSignal>) -> Json<Value> {
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        let _ = signal.0.send(true);
    });
    Json(json!({"ok": true}))
}

#[derive(Deserialize)]
struct LibraryBody {
    path: String,
    #[serde(default)]
    create: bool,
    #[serde(default)]
    force: bool,
}

#[derive(Deserialize, Default)]
struct RecentQuery {
    #[serde(default)]
    path: String,
}

async fn set_library(
    State(state): State<AppState>,
    Extension(store): Extension<JobStore>,
    Extension(hub): Extension<Arc<EventHub>>,
    payload: Result<Json<LibraryBody>, JsonRejection>,
) -> Result<Json<AppInfo>, ApiError> {
    let Json(body) = payload.map_err(|error| ApiError::BadRequest(error.body_text()))?;
    let active = store.active_all();
    if !active.is_empty() && !body.force {
        return Err(ApiError::HasDependents {
            message: format!(
                "{} task(s) are still running in the current library. Cancel them to switch libraries.",
                active.len()
            ),
            dependents: active
                .into_iter()
                .map(|j| DependentRef {
                    kind: "job".into(),
                    id: j.id,
                    label: j.title,
                })
                .collect(),
        });
    }
    state
        .set_library(&body.path, body.create)
        .map_err(|error| match error {
            FsError::Locked { .. } => ApiError::from(error),
            other => ApiError::BadRequest(other.to_string()),
        })?;
    if !active.is_empty() && body.force {
        for job in &active {
            store.cancel_by_id(&job.id, &hub);
        }
    }
    hub.publish(json!({ "type": "changed", "what": "library" }));
    let info_state = state.clone();
    let info = tokio::task::spawn_blocking(move || info_state.info(false))
        .await
        .unwrap_or_else(|_| state.info(false));
    Ok(Json(info))
}

async fn close_library(
    State(state): State<AppState>,
    Extension(store): Extension<JobStore>,
    Extension(hub): Extension<Arc<EventHub>>,
    Query(q): Query<DeleteQuery>,
) -> Result<Json<Value>, ApiError> {
    let active = store.active_all();
    if !active.is_empty() && !q.force {
        return Err(ApiError::HasDependents {
            message: format!(
                "{} task(s) are still running. Confirm to cancel them and close the library.",
                active.len()
            ),
            dependents: active
                .into_iter()
                .map(|j| DependentRef {
                    kind: "job".into(),
                    id: j.id,
                    label: j.title,
                })
                .collect(),
        });
    }
    if !active.is_empty() && q.force {
        store.cancel_all(&hub);
    }
    state.close_library();
    hub.publish(json!({ "type": "changed", "what": "library" }));
    Ok(Json(json!({ "ok": true })))
}

async fn remove_recent_library(
    Extension(hub): Extension<Arc<EventHub>>,
    Query(q): Query<RecentQuery>,
) -> Result<Json<Value>, ApiError> {
    if q.path.trim().is_empty() {
        return Err(ApiError::BadRequest("path is required".into()));
    }
    let before = Config::load().recent_libraries.len();
    let recent = Config::remove_recent_library(q.path.trim())?;
    let removed = recent.len() < before;
    if removed {
        hub.publish(json!({ "type": "changed", "what": "settings" }));
    }
    Ok(Json(json!({
        "ok": true,
        "removed": removed,
        "recent_libraries": recent,
    })))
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

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    #[tokio::test]
    async fn shutdown_route_flips_the_signal() {
        let (tx, rx) = tokio::sync::watch::channel(false);
        let router = Router::new()
            .route("/app/shutdown", post(shutdown))
            .layer(Extension(ShutdownSignal(tx)));
        let response = router
            .oneshot(Request::post("/app/shutdown").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            let mut rx = rx;
            rx.wait_for(|requested| *requested).await.unwrap();
        })
        .await
        .expect("shutdown signal");
    }
}
