use crate::api::http_util::{self, DEVICE_COOKIE};
use crate::api::jobs::JobStore;
use crate::api::listener::RequestTrust;
use crate::api::remote_routes::guest_daily_ai;
use crate::app::AppState;
use crate::config::Config;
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
use serde_json::Value;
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
    body: Bytes,
) -> Result<Json<crate::model::AppInfo>, crate::api::ApiError> {
    Config::update_settings(&body).map_err(|e| crate::api::ApiError::BadRequest(e.to_string()))?;
    Ok(Json(load_info(state, false).await))
}
