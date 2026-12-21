use crate::api::ApiError;
use crate::api::event_hub::EventHub;
use crate::api::http_util::{self, DEVICE_COOKIE};
use crate::api::listener::RequestTrust;
use crate::app::AppState;
use crate::config::Config;
use crate::fsutil::FsError;
use crate::model::DeviceAppInfo;
use crate::remote::RemoteState;
use axum::body::Bytes;
use axum::{
    Json,
    extract::{Extension, Query, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Deserialize)]
pub struct AppQuery {
    #[serde(default)]
    refresh: Option<String>,
}

async fn load_info(state: AppState, refresh: bool) -> crate::model::AppInfo {
    let fallback = state.clone();
    tokio::task::spawn_blocking(move || state.info(refresh))
        .await
        .unwrap_or_else(|_| fallback.info(false))
}

pub async fn info(
    State(state): State<AppState>,
    Extension(remote): Extension<Arc<RemoteState>>,
    Query(query): Query<AppQuery>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
) -> Response {
    // Paired devices never force a re-detection.
    let refresh = query
        .refresh
        .as_deref()
        .is_some_and(|value| !value.is_empty());
    let (client_ip, secure) = trust.as_ref().map_or(("", false), |Extension(trust)| {
        (trust.client_ip.as_str(), trust.secure)
    });
    let Some(cookie) = http_util::cookie_value(&headers, DEVICE_COOKIE) else {
        return Json(load_info(state, refresh).await).into_response();
    };
    let Some(device) = remote.authenticate(&cookie, client_ip) else {
        return Json(load_info(state, refresh).await).into_response();
    };

    let mut info = load_info(state, false).await;
    if let Some(library) = &mut info.library {
        library.path.clear();
    }
    info.recent_libraries.clear();
    info.providers = without_provider_paths(&info.providers);
    if let Some(tools) = &mut info.tools {
        strip_sandbox_paths(tools);
    }

    let mut response = Json(DeviceAppInfo {
        info,
        device: Some(device.into_public()),
    })
    .into_response();
    http_util::set_device_cookie(
        response.headers_mut(),
        &cookie,
        http_util::DEVICE_COOKIE_MAX_AGE,
        secure,
    );
    response
}

fn without_provider_paths(providers: &Value) -> Value {
    match providers {
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| match item {
                    Value::Object(fields) => {
                        let mut fields = fields.clone();
                        fields.remove("path");
                        Value::Object(fields)
                    }
                    _ => item.clone(),
                })
                .collect(),
        ),
        _ => providers.clone(),
    }
}

fn strip_sandbox_paths(tools: &mut Value) {
    if let Some(sandbox) = tools.get_mut("sandbox").and_then(Value::as_object_mut) {
        sandbox.remove("path");
        sandbox.remove("binary");
    }
}

pub async fn put_settings(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    body: Bytes,
) -> Result<Response, ApiError> {
    Config::update_settings(&body).map_err(|e| match e {
        FsError::NewerSchema { .. } | FsError::CorruptedJson { .. } => ApiError::from(e),
        other => ApiError::BadRequest(other.to_string()),
    })?;
    hub.publish(json!({ "type": "changed", "what": "settings" }));
    Ok(Json(load_info(state, false).await).into_response())
}

pub async fn delete_settings(
    Extension(hub): Extension<Arc<EventHub>>,
) -> Result<Response, ApiError> {
    let (_previous, defaults) = Config::reset_settings()?;
    hub.publish(json!({ "type": "changed", "what": "settings" }));
    Ok(Json(json!({
        "ok": true,
        "settings": defaults,
    }))
    .into_response())
}

/// Force a fresh sandbox runtime/daemon/image probe, bypassing the 30s cache.
/// Owner-only via `listener_gate` default scope.
pub async fn recheck_sandbox(State(state): State<AppState>) -> Response {
    let sandbox = state.sandbox();
    let status = tokio::task::spawn_blocking(move || {
        crate::sandbox::invalidate_cache();
        sandbox.detect(true)
    })
    .await
    .unwrap_or_else(|_| crate::sandbox::SandboxStatus::unavailable());
    Json(status).into_response()
}

#[derive(Deserialize, Default)]
pub struct UpdateQuery {
    #[serde(default)]
    force: Option<String>,
}

/// Check GitHub Releases for a newer Carrel release (cached 15 min, offline-safe).
/// Owner-only via `listener_gate` default scope.
pub async fn check_update(Query(query): Query<UpdateQuery>) -> Response {
    let force = query
        .force
        .as_deref()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let status = tokio::task::spawn_blocking(move || crate::update::check_latest(force))
        .await
        .unwrap_or_else(|_| crate::update::UpdateStatus {
            status: "error".to_owned(),
            current_version: env!("CARGO_PKG_VERSION").to_owned(),
            latest_version: None,
            release_url: Some(crate::update::RELEASES_PAGE_URL.to_owned()),
            published_at: None,
            notes: None,
            asset: None,
            fallback_asset: None,
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
            error: Some("update check task failed".to_owned()),
        });
    Json(status).into_response()
}
