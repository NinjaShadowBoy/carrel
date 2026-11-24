use crate::api::jobs::JobStore;
use crate::api::listener::RequestTrust;
use crate::api::remote_domain::RemoteState;
use crate::api::remote_routes::{DEVICE_COOKIE, guest_daily_ai};
use crate::app::AppState;
use crate::config::Config;
use crate::model::{DeviceAppInfo, PublicDevice};
use axum::body::Bytes;
use axum::{
    Json,
    extract::{Extension, State},
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Response},
};
use serde_json::Value;
use std::sync::Arc;

/// 30 days of idle use, matching `remote::IdleExpiry` in the Go app.
const COOKIE_MAX_AGE: u64 = 30 * 24 * 60 * 60;

pub async fn info(
    State(state): State<AppState>,
    Extension(remote): Extension<Arc<RemoteState>>,
    Extension(store): Extension<JobStore>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
) -> Response {
    // shortcut: offline provider re-detection is unported, so ?refresh=1 is
    // accepted on the owner path but has no work to trigger.
    let (client_ip, secure) = trust.as_ref().map_or(("", false), |Extension(trust)| {
        (trust.client_ip.as_str(), trust.secure)
    });
    let Some(cookie) = cookie_value(&headers, DEVICE_COOKIE) else {
        return Json(state.info()).into_response();
    };
    let Some(device) = remote.authenticate(cookie, client_ip) else {
        return Json(state.info()).into_response();
    };

    let mut info = state.info();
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
    let public = PublicDevice {
        id: device.id,
        name: device.name,
        scope: device.scope,
        created: device.created,
        last_seen: device.last_seen,
        last_ip: device.last_ip,
        user_agent: device.user_agent,
        learner: device.learner,
    };
    let mut response = Json(DeviceAppInfo {
        info,
        device: Some(public),
        guest_ai_left,
    })
    .into_response();
    slide_cookie(&mut response, cookie, secure);
    response
}

fn cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .filter_map(|part| part.trim().split_once('='))
        .find_map(|(key, value)| (key == name).then_some(value.trim()))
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

fn slide_cookie(response: &mut Response, cookie: &str, secure: bool) {
    // Secure only from a trusted forwarded HTTPS request; never log the cookie.
    let mut header = format!(
        "{DEVICE_COOKIE}={cookie}; Path=/; HttpOnly; SameSite=Strict; Max-Age={COOKIE_MAX_AGE}"
    );
    if secure {
        header.push_str("; Secure");
    }
    if let Ok(value) = HeaderValue::from_str(&header) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
}

pub async fn put_settings(
    State(state): State<AppState>,
    body: Bytes,
) -> Result<Json<crate::model::AppInfo>, crate::api::ApiError> {
    Config::update_settings(&body).map_err(|e| crate::api::ApiError::BadRequest(e.to_string()))?;
    Ok(Json(state.info()))
}
