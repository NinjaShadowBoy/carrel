use crate::api::event_hub::EventHub;
use crate::api::http_util::{self, DEVICE_COOKIE};
use crate::api::jobs::JobStore;
use crate::api::listener::RequestTrust;
use crate::api::remote_routes::guest_daily_ai;
use crate::api::{ApiError, check_if_match, json_with_etag};
use crate::app::AppState;
use crate::config::{self, Config};
use crate::fsutil::FsError;
use crate::model::DeviceAppInfo;
use crate::remote::RemoteState;
use crate::trash::StagingTx;
use axum::body::Bytes;
use axum::{
    Json,
    extract::{Extension, Query, State},
    http::{HeaderMap, HeaderValue, header},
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
    Extension(store): Extension<JobStore>,
    Query(query): Query<AppQuery>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
) -> Response {
    // Paired devices never force a re-detection: Go calls Info(false) for them.
    let refresh = query
        .refresh
        .as_deref()
        .is_some_and(|value| !value.is_empty());
    let (client_ip, secure) = trust.as_ref().map_or(("", false), |Extension(trust)| {
        (trust.client_ip.as_str(), trust.secure)
    });
    let etag = Config::etag();
    let Some(cookie) = http_util::cookie_value(&headers, DEVICE_COOKIE) else {
        return json_with_etag(load_info(state, refresh).await, &etag);
    };
    let Some(device) = remote.authenticate(&cookie, client_ip) else {
        return json_with_etag(load_info(state, refresh).await, &etag);
    };

    let mut info = load_info(state, false).await;
    if let Some(library) = &mut info.library {
        library.path.clear();
    }
    info.recent_libraries.clear();
    // Copy first: the provider list is the detection cache in Go.
    info.providers = without_provider_paths(&info.providers);

    let used = device
        .learner
        .as_deref()
        .map(|learner| store.count_today_for_learner(learner))
        .unwrap_or(0);
    let guest_ai_left = (device.scope == "guest").then(|| (guest_daily_ai() - used as i64).max(0));
    let mut response = Json(DeviceAppInfo {
        info,
        device: Some(device.into_public()),
        guest_ai_left,
    })
    .into_response();
    if let Ok(val) = HeaderValue::from_str(&etag) {
        response.headers_mut().insert(header::ETAG, val);
    }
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

pub async fn put_settings(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ApiError> {
    check_if_match(&headers, &Config::etag())?;
    Config::update_settings(&body).map_err(|e| match e {
        FsError::NewerSchema { .. } | FsError::CorruptedJson { .. } => ApiError::from(e),
        other => ApiError::BadRequest(other.to_string()),
    })?;
    hub.publish(json!({ "type": "changed", "what": "settings" }));
    Ok(json_with_etag(load_info(state, false).await, &Config::etag()))
}

pub async fn delete_settings(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    check_if_match(&headers, &Config::etag())?;
    let previous = Config::load().settings;
    let defaults = Config::reset_settings()?;
    let mut tx = StagingTx::begin(
        &config::config_dir(),
        "config",
        "settings",
        "",
        "settings",
        "App settings",
    )?;
    tx.add_restore_settings(previous)?;
    tx.add_changed_event(json!({ "type": "changed", "what": "settings" }));
    let staged = tx.commit()?;
    hub.publish(json!({ "type": "changed", "what": "settings" }));
    let _ = state;
    Ok(json_with_etag(
        json!({
            "ok": true,
            "settings": defaults,
            "undo_token": staged.token,
            "expires_at": staged.expires_at,
        }),
        &Config::etag(),
    ))
}
