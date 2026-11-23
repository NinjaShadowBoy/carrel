//! Tool-install and provider check routes.
//! Owned by the tools wave; add handlers without editing api/mod.rs.

use crate::app::AppState;
use axum::{Extension, Json, Router, extract::Path, http::StatusCode, routing::post};
use serde_json::{Map, Value};
use std::sync::Arc;

#[path = "tools/mod.rs"]
mod tools;

use super::ApiError;
use super::jobs::{Job, JobExecutor};
use tools::{PLANTUML_VERSION, ProviderTest};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/tools/plantuml/install", post(install_plantuml))
        .route("/tools/opencode/install", post(install_opencode))
        .route("/tools/kilo/install", post(install_kilo))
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
    let job = Job {
        id: String::new(),
        kind: kind.to_owned(),
        course: String::new(),
        params,
        title,
        status: String::new(),
        created: String::new(),
        started: None,
        finished: None,
        provider: provider.to_owned(),
        model: String::new(),
        tier: None,
        effort: None,
        after: None,
        result: None,
        error: None,
        log: None,
        usage: None,
        usage_by_provider: None,
        usage_by_model: None,
    };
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

async fn test_provider(Path(id): Path<String>) -> Result<Json<ProviderTest>, ApiError> {
    if !tools::valid_provider(&id) {
        return Err(ApiError::BadRequest(format!("unknown provider {id}")));
    }
    // Go probes the CLI here; this port runs no subprocess, so mirror its
    // deterministic "binary not found" branch.
    Ok(Json(ProviderTest::not_installed(&id)))
}

async fn signin(Path(id): Path<String>) -> Result<StatusCode, ApiError> {
    if !tools::valid_provider(&id) {
        return Err(ApiError::BadRequest(format!("unknown provider {id}")));
    }
    // No terminal handoff exists in this port.
    Ok(StatusCode::NO_CONTENT)
}
