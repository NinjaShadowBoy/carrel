//! Tool-install and provider check routes.
//! Owned by the tools wave; add handlers without editing api/mod.rs.

use crate::agent::detect::{
    DetectProbe, OfflineProbe, SignInLauncher, TestOutcome, valid_provider,
};
#[cfg(feature = "quotas")]
use crate::agent::quota::{QuotaWindow, Quotas, observations};
use crate::app::AppState;
use crate::config::config_dir;
use crate::fsutil;
use crate::visual::render::PLANTUML_VERSION;
use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, post},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::sync::Arc;

use super::ApiError;
use super::event_hub::EventHub;
use super::jobs::{Job, JobExecutor};

pub fn router() -> Router<AppState> {
    let router = Router::new()
        .route("/tools/plantuml/install", post(install_plantuml))
        .route("/tools/d2/install", post(install_d2_route))
        .route("/tools/pdf/install", post(install_pdf_route))
        .route("/tools/opencode/install", post(install_opencode))
        .route("/tools/sandbox/pull", post(pull_sandbox_preset))
        .route("/tools/{name}", delete(uninstall_tool))
        .route("/providers/{id}/test", post(test_provider))
        .route("/providers/{id}/signin", post(signin));
    #[cfg(feature = "quotas")]
    let router = router
        .route("/providers/quotas", axum::routing::get(provider_quotas))
        .route("/providers/{id}/quota", post(refresh_provider_quota));
    router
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

#[cfg(feature = "quotas")]
async fn provider_quotas(
    probe: Option<Extension<Arc<dyn DetectProbe>>>,
) -> Result<Json<Quotas>, ApiError> {
    let Some(Extension(probe)) = probe else {
        return Ok(Json(observations()));
    };
    tokio::task::spawn_blocking(move || probe.quota_observations())
        .await
        .map_err(|_| ApiError::BadRequest("Quota read failed".into()))?
        .map(Json)
        .map_err(|error| ApiError::BadRequest(error.to_string()))
}

#[cfg(feature = "quotas")]
async fn refresh_provider_quota(
    Path(id): Path<String>,
    probe: Option<Extension<Arc<dyn DetectProbe>>>,
) -> Result<Json<Vec<QuotaWindow>>, ApiError> {
    if !valid_provider(&id) {
        return Err(ApiError::BadRequest(format!("unknown provider {id}")));
    }
    let Some(Extension(probe)) = probe else {
        return Ok(Json(Vec::new()));
    };
    if !matches!(id.as_str(), "codex" | "copilot" | "opencode") {
        return Ok(Json(Vec::new()));
    }
    static PROBES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let permit = PROBES
        .try_acquire()
        .map_err(|_| ApiError::Conflict("provider quota check is busy".into()))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        Json(probe.refresh_quota(&id))
    })
    .await
    .map_err(|error| ApiError::BadRequest(format!("provider quota check failed: {error}")))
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

#[derive(Deserialize)]
struct PullPresetBody {
    preset: String,
}

async fn pull_sandbox_preset(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    body: String,
) -> Result<Json<Value>, ApiError> {
    let payload: PullPresetBody = serde_json::from_str(&body)
        .map_err(|_| ApiError::BadRequest("invalid JSON body".to_owned()))?;
    let preset = payload.preset.trim().to_owned();
    if !crate::sandbox::is_valid_preset(&preset) {
        return Err(ApiError::BadRequest(format!(
            "unknown sandbox preset {preset:?} (expected one of: {})",
            crate::sandbox::preset_ids().join(", ")
        )));
    }
    let sandbox = state.sandbox();
    let result = tokio::task::spawn_blocking(move || sandbox.pull_preset(&preset))
        .await
        .map_err(|error| ApiError::BadRequest(format!("sandbox pull failed: {error}")))?
        .map_err(|error| match error {
            crate::sandbox::SandboxError::InvalidPreset(p) => {
                ApiError::BadRequest(format!("unknown sandbox preset {p:?}"))
            }
            crate::sandbox::SandboxError::Unavailable(msg) => ApiError::SandboxUnavailable(msg),
            other => ApiError::BadRequest(other.to_string()),
        })?;
    hub.publish(json!({ "type": "changed", "what": "settings" }));
    Ok(Json(json!({
        "ok": result.ok,
        "preset": result.preset,
        "image": result.image,
    })))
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
                    } else if fname.starts_with("plantuml-") && entry.path().is_dir() {
                        fsutil::remove_dir_all_retry(&entry.path())?;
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
