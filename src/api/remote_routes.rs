//! Remote device, pairing, invite, session and guest management routes.
//! The same routes are mounted on the owner and phone listeners by `api::listener`.

use crate::api::event_hub::EventHub;
use crate::api::jobs::JobStore;
use crate::api::listener::ListenerMode;
use crate::api::remote_domain::{
    FunnelBody, GuestsResponse, PairBody, PutRemoteBody, RemoteError, RemoteState, RuntimeUpdate,
    ScopeBody,
};
use crate::app::AppState;
use crate::config::Config;
use axum::{
    Json, Router,
    extract::{Extension, Path, Request},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use serde_json::{Value, json};
use std::sync::Arc;

pub const DEVICE_COOKIE: &str = "carrel_device";
const COOKIE_MAX_AGE: u64 = 30 * 24 * 60 * 60;
const DEFAULT_DAILY_AI: i64 = 20;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/remote/pair", post(post_pair))
        .route("/remote/session", delete(delete_session))
        .merge(owner_router())
}

/// Management routes are owner-only: a paired device presenting its cookie
/// cannot reach them, which is the default-deny half of the Go scope model.
fn owner_router() -> Router<AppState> {
    Router::new()
        .route("/remote", get(get_remote).put(put_remote))
        .route("/remote/pairing", post(post_pairing).delete(delete_pairing))
        .route("/remote/invites", post(post_invite))
        .route("/remote/invites/{iid}", delete(delete_invite))
        .route("/remote/devices/{did}", delete(delete_device))
        .route("/remote/tailscale/setup", post(post_tailscale_setup))
        .route("/remote/tailscale/funnel", post(post_tailscale_funnel))
        .route("/remote/guests", get(get_guests))
        .route("/remote/guests/{learner}", delete(delete_guest))
        .layer(middleware::from_fn(deny_paired_device))
}

async fn deny_paired_device(headers: HeaderMap, request: Request, next: Next) -> Response {
    if cookie_value(&headers, DEVICE_COOKIE).is_some() {
        return error_response(StatusCode::FORBIDDEN, RemoteError::Forbidden.message());
    }
    next.run(request).await
}

fn error_response(status: StatusCode, message: &str) -> Response {
    let mut response = (status, Json(json!({ "error": message }))).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    response
}

fn mapped(error: RemoteError) -> Response {
    let status = match error {
        RemoteError::Off | RemoteError::Full | RemoteError::TooManyInvites => StatusCode::CONFLICT,
        RemoteError::BadCode | RemoteError::Forbidden => StatusCode::FORBIDDEN,
        RemoteError::Locked => StatusCode::TOO_MANY_REQUESTS,
        RemoteError::InvalidLearner | RemoteError::InvalidPort => StatusCode::BAD_REQUEST,
        RemoteError::Store => StatusCode::INTERNAL_SERVER_ERROR,
    };
    error_response(status, error.message())
}

/// Go's `guestDailyAI`: settings win, negatives mean no AI tasks.
pub(crate) fn guest_daily_ai() -> i64 {
    Config::load()
        .settings
        .get("guest_daily_ai")
        .and_then(Value::as_i64)
        .unwrap_or(DEFAULT_DAILY_AI)
        .max(0)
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

fn set_cookie(response: &mut Response, value: &str, max_age: u64) -> Result<(), StatusCode> {
    let cookie =
        format!("{DEVICE_COOKIE}={value}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age}");
    match HeaderValue::from_str(&cookie) {
        Ok(header) => {
            response.headers_mut().append(header::SET_COOKIE, header);
            Ok(())
        }
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

async fn get_remote(Extension(remote): Extension<Arc<RemoteState>>) -> Response {
    Json(remote.status()).into_response()
}

async fn put_remote(
    Extension(remote): Extension<Arc<RemoteState>>,
    Json(body): Json<PutRemoteBody>,
) -> Response {
    let update = RuntimeUpdate {
        enabled: body.enabled,
        port: body.port,
        hosts: body.hosts,
        local_only: body.local_only,
    };
    match remote.set_runtime(update) {
        Ok(()) => Json(remote.status()).into_response(),
        Err(error) => mapped(error),
    }
}

fn check_scope_body(remote: &RemoteState, body: &ScopeBody) -> Result<(), RemoteError> {
    if !remote.runtime().enabled {
        return Err(RemoteError::Off);
    }
    if !body.learner.is_empty() && !crate::api::remote_domain::valid_learner(&body.learner) {
        return Err(RemoteError::InvalidLearner);
    }
    Ok(())
}

async fn post_pairing(
    Extension(remote): Extension<Arc<RemoteState>>,
    Json(body): Json<ScopeBody>,
) -> Response {
    if let Err(error) = check_scope_body(&remote, &body) {
        return mapped(error);
    }
    match remote.new_pairing(&body.scope, &body.learner) {
        Ok(pairing) => Json(pairing).into_response(),
        Err(error) => mapped(error),
    }
}

async fn delete_pairing(Extension(remote): Extension<Arc<RemoteState>>) -> StatusCode {
    remote.cancel_pairing();
    StatusCode::NO_CONTENT
}

async fn post_invite(
    Extension(remote): Extension<Arc<RemoteState>>,
    Json(body): Json<ScopeBody>,
) -> Response {
    if let Err(error) = check_scope_body(&remote, &body) {
        return mapped(error);
    }
    match remote.new_invite(&body.scope, &body.learner) {
        Ok(invite) => Json(invite).into_response(),
        Err(error) => mapped(error),
    }
}

async fn delete_invite(
    Path(iid): Path<String>,
    Extension(remote): Extension<Arc<RemoteState>>,
) -> Response {
    match remote.revoke_invite(&iid) {
        Ok(true) => Json(remote.status()).into_response(),
        Ok(false) => error_response(StatusCode::NOT_FOUND, "unknown invite"),
        Err(error) => mapped(error),
    }
}

async fn delete_device(
    Path(did): Path<String>,
    Extension(remote): Extension<Arc<RemoteState>>,
) -> Response {
    match remote.revoke_device(&did) {
        Ok(true) => Json(remote.status()).into_response(),
        Ok(false) => error_response(StatusCode::NOT_FOUND, "unknown device"),
        Err(error) => mapped(error),
    }
}

async fn post_pair(
    Extension(remote): Extension<Arc<RemoteState>>,
    Extension(events): Extension<Arc<EventHub>>,
    headers: HeaderMap,
    gated: Option<Extension<ListenerMode>>,
    Json(body): Json<PairBody>,
) -> Response {
    // shortcut: raw funnel/proxy headers are read only by ungated direct-router
    // tests; the real listener always inserts ListenerMode, so they are ignored.
    let from_internet = gated.is_none()
        && headers
            .get("tailscale-funnel-request")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.trim() == "?1");
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    match remote.pair(
        &body.code,
        &body.name,
        user_agent,
        "",
        from_internet.then_some("guest"),
    ) {
        Ok((device, cookie)) => {
            let device_id = device.id.clone();
            let mut response = Json(device).into_response();
            let secure = gated.is_none()
                && headers
                    .get("x-forwarded-proto")
                    .and_then(|value| value.to_str().ok())
                    .is_some_and(|value| value.eq_ignore_ascii_case("https"));
            let value = if secure {
                format!("{cookie}; Secure")
            } else {
                cookie
            };
            match set_cookie(&mut response, &value, COOKIE_MAX_AGE) {
                Ok(()) => {
                    events.publish(json!({"type": "changed", "what": "devices", "id": device_id}));
                    response
                }
                Err(status) => error_response(status, "cannot build device cookie"),
            }
        }
        Err(error) => mapped(error),
    }
}

async fn delete_session(
    Extension(remote): Extension<Arc<RemoteState>>,
    Extension(events): Extension<Arc<EventHub>>,
    headers: HeaderMap,
) -> Response {
    let Some(cookie) = cookie_value(&headers, DEVICE_COOKIE) else {
        return error_response(StatusCode::BAD_REQUEST, "not a paired device");
    };
    let Some(device) = remote.authenticate(cookie, "") else {
        return error_response(StatusCode::BAD_REQUEST, "not a paired device");
    };
    if let Err(error) = remote.revoke_device(&device.id) {
        return mapped(error);
    }
    events.publish(json!({"type": "changed", "what": "devices", "id": device.id}));
    let mut response = StatusCode::NO_CONTENT.into_response();
    match set_cookie(&mut response, "", 0) {
        Ok(()) => response,
        Err(status) => error_response(status, "cannot build device cookie"),
    }
}

async fn get_guests(
    Extension(remote): Extension<Arc<RemoteState>>,
    jobs: Option<Extension<JobStore>>,
) -> Response {
    let mut guests = remote.guests();
    if let Some(Extension(store)) = jobs {
        for guest in &mut guests {
            guest.ai_used_today = store.count_today_for_learner(&guest.learner) as i64;
        }
    }
    Json(GuestsResponse {
        guests,
        daily_ai: guest_daily_ai(),
    })
    .into_response()
}

async fn delete_guest(
    Path(learner): Path<String>,
    Extension(remote): Extension<Arc<RemoteState>>,
    Extension(events): Extension<Arc<EventHub>>,
) -> Response {
    if !crate::api::remote_domain::valid_learner(&learner) {
        return mapped(RemoteError::InvalidLearner);
    }
    let revoked_ids: Vec<String> = remote
        .guests()
        .into_iter()
        .find(|guest| guest.learner == learner)
        .map(|guest| guest.devices.into_iter().map(|device| device.id).collect())
        .unwrap_or_default();
    match remote.delete_guest(&learner) {
        Ok(true) => {
            for id in revoked_ids {
                events.publish(json!({"type": "changed", "what": "devices", "id": id}));
            }
            Json(json!({ "ok": true })).into_response()
        }
        Ok(false) => error_response(StatusCode::NOT_FOUND, "unknown guest"),
        Err(error) => mapped(error),
    }
}

fn stub_job(kind: &str, title: &str) -> Response {
    Json(json!({
        "id": "tailscale-stub",
        "type": kind,
        "course": "",
        "params": {},
        "title": title,
        "status": "done",
        "created": "1970-01-01T00:00:00Z",
        "provider": "",
        "model": "",
        "result": { "summary": "Tailscale is stubbed in the Rust port; no CLI runs", "changed": [] }
    }))
    .into_response()
}

async fn post_tailscale_setup() -> Response {
    stub_job("tools.tailscale", "Tailscale setup (stub)")
}

async fn post_tailscale_funnel(
    Extension(remote): Extension<Arc<RemoteState>>,
    Json(body): Json<FunnelBody>,
) -> Response {
    if body.on {
        stub_job("tools.funnel", "Opening the guest address (stub)")
    } else {
        // The funnel never opened, so status is unchanged.
        Json(remote.status()).into_response()
    }
}
