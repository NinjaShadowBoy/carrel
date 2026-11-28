//! Tool-install and provider check routes.
//! Owned by the tools wave; add handlers without editing api/mod.rs.

use crate::agent::detect::{
    DetectProbe, OfflineProbe, SignInLauncher, TestOutcome, valid_provider,
};
use crate::app::AppState;
use crate::config::config_dir;
use crate::fsutil;
use crate::visual::render::PLANTUML_VERSION;
use axum::{
    Extension, Json, Router,
    extract::Path,
    http::StatusCode,
    routing::{delete, post},
};
use serde_json::{Map, Value, json};
use std::sync::Arc;

use super::ApiError;
use super::event_hub::EventHub;
use super::jobs::{Job, JobExecutor};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/tools/plantuml/install", post(install_plantuml))
        .route("/tools/d2/install", post(install_d2_route))
        .route("/tools/pdf/install", post(install_pdf_route))
        .route("/tools/opencode/install", post(install_opencode))
        .route("/tools/kilo/install", post(install_kilo))
        .route("/tools/{name}", delete(uninstall_tool))
        .route("/providers/{id}/test", post(test_provider))
        .route("/providers/{id}/signin", post(signin))
}

/// Build the Go-shaped job and hand it to the shared queue; no CLI runs here.
fn queued_job(
    executor: &Arc<dyn JobExecutor>,
    kind: &str,
    title: String,
    params: Map<String, Value>,
    provider: &str,
) -> Job {
    let mut job = Job::new(kind, "", title, params);
    job.provider = provider.to_owned();
    let queued = executor.enqueue(job);
    tracing::info!(
        job_id = %queued.id,
        job_type = %queued.kind,
        "tool install queued"
    );
    queued
}

async fn install_plantuml(Extension(executor): Extension<Arc<dyn JobExecutor>>) -> Json<Job> {
    let params = [(
        "version".to_owned(),
        Value::String(PLANTUML_VERSION.to_owned()),
    )]
    .into_iter()
    .collect();
    Json(queued_job(
        &executor,
        "tools.plantuml",
        format!("Installing PlantUML {PLANTUML_VERSION}"),
        params,
        "",
    ))
}

async fn install_d2_route(Extension(executor): Extension<Arc<dyn JobExecutor>>) -> Json<Job> {
    Json(queued_job(
        &executor,
        "tools.d2",
        "Installing D2 diagram engine".to_owned(),
        Map::new(),
        "",
    ))
}

async fn install_pdf_route(Extension(executor): Extension<Arc<dyn JobExecutor>>) -> Json<Job> {
    Json(queued_job(
        &executor,
        "tools.pdf",
        "Installing PDF tools (Poppler)".to_owned(),
        Map::new(),
        "",
    ))
}

async fn install_opencode(Extension(executor): Extension<Arc<dyn JobExecutor>>) -> Json<Job> {
    Json(queued_job(
        &executor,
        "tools.opencode",
        "Setting up free AI models (OpenCode)".to_owned(),
        Map::new(),
        "opencode",
    ))
}

async fn install_kilo(Extension(executor): Extension<Arc<dyn JobExecutor>>) -> Json<Job> {
    Json(queued_job(
        &executor,
        "tools.kilo",
        "Setting up free AI models (Kilo Code)".to_owned(),
        Map::new(),
        "kilo",
    ))
}

async fn test_provider(
    Path(id): Path<String>,
    probe: Option<Extension<Arc<dyn DetectProbe>>>,
) -> Result<Json<TestOutcome>, ApiError> {
    if !valid_provider(&id) {
        return Err(ApiError::BadRequest(format!("unknown provider {id}")));
    }
    // Production default stays deterministic; inject a probe to exercise a
    // real CLI without changing the offline contract.
    let outcome = match probe {
        Some(Extension(probe)) => {
            let probe_id = id.clone();
            tokio::task::spawn_blocking(move || probe.test(&probe_id))
                .await
                .map_err(|error| ApiError::BadRequest(format!("provider probe failed: {error}")))?
        }
        None => OfflineProbe.test(&id),
    };
    Ok(Json(outcome))
}

async fn signin(
    Path(id): Path<String>,
    launcher: Option<Extension<Arc<dyn SignInLauncher>>>,
) -> Result<StatusCode, ApiError> {
    if !valid_provider(&id) {
        return Err(ApiError::BadRequest(format!("unknown provider {id}")));
    }
    if let Some(Extension(launcher)) = launcher {
        let provider = id.clone();
        tokio::task::spawn_blocking(move || launcher.sign_in(&provider))
            .await
            .map_err(|error| ApiError::BadRequest(format!("provider sign-in failed: {error}")))?
            .map_err(ApiError::BadRequest)?;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn uninstall_tool(
    Path(name): Path<String>,
    Extension(hub): Extension<Arc<EventHub>>,
) -> Result<Json<Value>, ApiError> {
    let tools = config_dir().join("tools");
    let mut removed = false;
    match name.as_str() {
        "d2" => {
            let dir = tools.join("d2");
            if dir.exists() {
                fsutil::remove_dir_all_retry(&dir)?;
                removed = true;
            }
            let _ = tokio::task::spawn_blocking(|| crate::visual::render::detect_d2(true)).await;
        }
        "plantuml" => {
            if let Ok(entries) = std::fs::read_dir(&tools) {
                for entry in entries.flatten() {
                    let fname = entry.file_name().to_string_lossy().to_ascii_lowercase();
                    if fname.starts_with("plantuml") && fname.ends_with(".jar") {
                        fsutil::remove_file_retry(&entry.path())?;
                        removed = true;
                    }
                }
            }
            let _ =
                tokio::task::spawn_blocking(|| crate::visual::render::detect_plantuml(true)).await;
        }
        "pdf" => {
            let dir = tools.join("poppler");
            if dir.exists() {
                fsutil::remove_dir_all_retry(&dir)?;
                removed = true;
            }
            let _ = tokio::task::spawn_blocking(|| crate::pdf::detect_pdf_tool(true)).await;
        }
        "opencode" => {
            let dir = tools.join("opencode");
            if dir.exists() {
                fsutil::remove_dir_all_retry(&dir)?;
                removed = true;
            }
            crate::agent::opencode::forget_models("opencode");
            crate::agent::detect::invalidate_cache();
        }
        "kilo" => {
            let dir = tools.join("kilo");
            if dir.exists() {
                fsutil::remove_dir_all_retry(&dir)?;
                removed = true;
            }
            crate::agent::opencode::forget_models("kilo");
            crate::agent::detect::invalidate_cache();
        }
        other => {
            return Err(ApiError::BadRequest(format!(
                "unknown managed tool {other}"
            )));
        }
    }
    hub.publish(json!({ "type": "changed", "what": "settings" }));
    Ok(Json(json!({
        "ok": true,
        "tool": name,
        "removed": removed,
        "already_deleted": !removed,
    })))
}
