//! Remote device, pairing, invite, session and guest management routes.
//! The same routes are mounted on the owner and phone listeners by `api::listener`.

use crate::api::event_hub::EventHub;
use crate::api::jobs::JobStore;
use crate::api::listener::RequestTrust;
use crate::app::AppState;
use crate::config::Config;
use crate::remote::{
    FunnelBody, GuestsResponse, PairBody, PutRemoteBody, RemoteError, RemoteState, RuntimeUpdate,
    ScopeBody,
};
use axum::{
    Json, Router,
    extract::{Extension, Path, RawQuery, Request},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use serde_json::{Value, json};
use std::sync::Arc;
use tracing::warn;

pub use super::http_util::DEVICE_COOKIE;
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
        .route(
            "/remote/devices/{did}",
            axum::routing::put(put_device).delete(delete_device),
        )
        .route("/remote/tailscale/setup", post(post_tailscale_setup))
        .route("/remote/tailscale/funnel", post(post_tailscale_funnel))
        .route("/remote/guests", get(get_guests))
        .route("/remote/guests/{learner}", delete(delete_guest))
        .layer(middleware::from_fn(deny_paired_device))
}

async fn deny_paired_device(headers: HeaderMap, request: Request, next: Next) -> Response {
    if super::http_util::cookie_value(&headers, DEVICE_COOKIE).is_some() {
        return error_response(StatusCode::FORBIDDEN, RemoteError::Forbidden.message());
    }
    next.run(request).await
}

fn error_response(status: StatusCode, message: &str) -> Response {
    let code = match status {
        StatusCode::CONFLICT => "CONFLICT",
        StatusCode::FORBIDDEN => "FORBIDDEN",
        StatusCode::TOO_MANY_REQUESTS => "RATE_LIMITED",
        StatusCode::BAD_REQUEST => "BAD_REQUEST",
        StatusCode::NOT_FOUND => "NOT_FOUND",
        _ => "INTERNAL_ERROR",
    };
    let hint = match status {
        StatusCode::CONFLICT => "Check remote access status and try again.",
        StatusCode::FORBIDDEN => "Check your pairing code or device scope.",
        StatusCode::TOO_MANY_REQUESTS => "Wait a few minutes before retrying pairing.",
        _ => "Check settings and try again.",
    };
    let mut response = (
        status,
        Json(json!({
            "error": message,
            "code": code,
            "message": message,
            "hint": hint
        })),
    )
        .into_response();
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
        RemoteError::Store | RemoteError::Entropy => StatusCode::INTERNAL_SERVER_ERROR,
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

async fn status_response(remote: Arc<RemoteState>, refresh: bool) -> Response {
    let r = Arc::clone(&remote);
    let status = tokio::task::spawn_blocking(move || r.status_refreshed(refresh))
        .await
        .unwrap_or_else(|_| remote.status_refreshed(false));
    Json(status).into_response()
}

async fn get_remote(
    Extension(remote): Extension<Arc<RemoteState>>,
    RawQuery(query): RawQuery,
) -> Response {
    let refresh = query.as_deref().is_some_and(|query| {
        query
            .split('&')
            .find_map(|pair| {
                let (key, value) = pair.split_once('=')?;
                (key == "refresh").then_some(value)
            })
            .is_some_and(|value| !value.is_empty())
    });
    status_response(remote, refresh).await
}

async fn put_remote(
    Extension(remote): Extension<Arc<RemoteState>>,
    Json(body): Json<PutRemoteBody>,
) -> Response {
    // Keep the old runtime so a failed config write leaves both in sync.
    let before = remote.runtime();
    let update = RuntimeUpdate {
        enabled: body.enabled,
        port: body.port,
        hosts: body.hosts,
        local_only: body.local_only,
    };
    if let Err(error) = remote.set_runtime(update) {
        return mapped(error);
    }
    if let Err(error) = remote.persist_config() {
        if let Err(rollback) = remote.set_runtime(RuntimeUpdate {
            enabled: Some(before.enabled),
            port: Some(before.port),
            hosts: Some(before.hosts.clone()),
            local_only: Some(before.local_only),
        }) {
            warn!(?rollback, "cannot roll back remote runtime");
        }
        return mapped(error);
    }
    remote.sync_controller(body.enabled);
    Json(remote.status()).into_response()
}

fn check_scope_body(remote: &RemoteState, body: &ScopeBody) -> Result<(), RemoteError> {
    if !remote.runtime().enabled {
        return Err(RemoteError::Off);
    }
    if !body.learner.is_empty() && !crate::remote::valid_learner(&body.learner) {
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

#[derive(serde::Deserialize, Default)]
struct RenameDeviceBody {
    #[serde(default)]
    name: String,
}

async fn put_device(
    Path(did): Path<String>,
    Extension(remote): Extension<Arc<RemoteState>>,
    Extension(events): Extension<Arc<EventHub>>,
    Json(body): Json<RenameDeviceBody>,
) -> Response {
    if body.name.trim().is_empty() {
        return error_response(StatusCode::BAD_REQUEST, "device name is required");
    }
    match remote.rename_device(&did, &body.name) {
        Ok(Some(_)) => {
            events.publish(json!({"type": "changed", "what": "devices", "id": did}));
            Json(remote.status()).into_response()
        }
        Ok(None) => error_response(StatusCode::NOT_FOUND, "unknown device"),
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
    trust: Option<Extension<RequestTrust>>,
    Json(body): Json<PairBody>,
) -> Response {
    let (client_ip, from_internet, secure) = trust
        .as_ref()
        .map_or(("", false, false), |Extension(trust)| {
            (trust.client_ip.as_str(), trust.from_internet, trust.secure)
        });
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    match remote.pair(
        &body.code,
        &body.name,
        user_agent,
        client_ip,
        from_internet.then_some("guest"),
    ) {
        Ok((device, cookie)) => {
            let device_id = device.id.clone();
            let mut response = Json(device).into_response();
            super::http_util::set_device_cookie(
                response.headers_mut(),
                &cookie,
                super::http_util::DEVICE_COOKIE_MAX_AGE,
                secure,
            );
            events.publish(json!({"type": "changed", "what": "devices", "id": device_id}));
            response
        }
        Err(error) => mapped(error),
    }
}

async fn delete_session(
    Extension(remote): Extension<Arc<RemoteState>>,
    Extension(events): Extension<Arc<EventHub>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
) -> Response {
    let (client_ip, secure) = trust.as_ref().map_or(("", false), |Extension(trust)| {
        (trust.client_ip.as_str(), trust.secure)
    });
    let Some(cookie) = super::http_util::cookie_value(&headers, DEVICE_COOKIE) else {
        return error_response(StatusCode::BAD_REQUEST, "not a paired device");
    };
    let Some(device) = remote.authenticate(&cookie, client_ip) else {
        return error_response(StatusCode::BAD_REQUEST, "not a paired device");
    };
    if let Err(error) = remote.revoke_device(&device.id) {
        return mapped(error);
    }
    events.publish(json!({"type": "changed", "what": "devices", "id": device.id}));
    let mut response = StatusCode::NO_CONTENT.into_response();
    super::http_util::set_device_cookie(response.headers_mut(), "", 0, secure);
    response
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
    if !crate::remote::valid_learner(&learner) {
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
        Ok(false) => Json(json!({ "ok": true })).into_response(),
        Err(error) => mapped(error),
    }
}

fn tailscale_job(kind: &str, title: &str, id: &str, summary: String) -> Response {
    Json(json!({
        "id": id,
        "type": kind,
        "course": "",
        "params": {},
        "title": title,
        "status": "done",
        "created": "1970-01-01T00:00:00Z",
        "provider": "",
        "model": "",
        "result": { "summary": summary, "changed": [] }
    }))
    .into_response()
}

/// Go's `startTailscaleJob` first turns phone access on; the offline stub has
/// no listener to enable, and the live listener arrives with the Wave E controller.
#[allow(clippy::result_large_err)] // axum responses are returned ready to send.
fn ensure_tailscale_ready(remote: &RemoteState, stub: bool) -> Result<u16, Response> {
    if !stub && !remote.runtime().enabled {
        let before = remote.runtime();
        if let Err(error) = remote.set_runtime(RuntimeUpdate {
            enabled: Some(true),
            ..Default::default()
        }) {
            return Err(mapped(error));
        }
        if let Err(error) = remote.persist_config() {
            let _ = remote.set_runtime(RuntimeUpdate {
                enabled: Some(before.enabled),
                ..Default::default()
            });
            return Err(mapped(error));
        }
    }
    remote.sync_controller(Some(true));
    Ok(remote.runtime().port)
}

async fn run_setup(
    remote: &Arc<RemoteState>,
    kind: &'static str,
    title: &'static str,
    on: bool,
    funnel: bool,
) -> Response {
    let setup = remote.tailscale_setup();
    let stub = setup.is_stub();
    let port = match ensure_tailscale_ready(remote, stub) {
        Ok(port) => port,
        Err(response) => return response,
    };
    // Setup may wait for a browser consent click: never block the HTTP worker.
    let result = tokio::task::spawn_blocking(move || {
        if funnel {
            setup.funnel(port, on)
        } else {
            setup.setup(port)
        }
    })
    .await;
    match result {
        Ok(Ok(outcome)) => {
            let (id, job_title) = if stub {
                ("tailscale-stub", format!("{title} (stub)"))
            } else {
                ("tailscale-local", title.to_owned())
            };
            tailscale_job(kind, &job_title, id, outcome.summary)
        }
        Ok(Err(error)) => error_response(StatusCode::INTERNAL_SERVER_ERROR, &error),
        Err(error) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("Tailscale job failed: {error}"),
        ),
    }
}

async fn post_tailscale_setup(Extension(remote): Extension<Arc<RemoteState>>) -> Response {
    run_setup(&remote, "tools.tailscale", "Tailscale setup", true, false).await
}

async fn post_tailscale_funnel(
    Extension(remote): Extension<Arc<RemoteState>>,
    Json(body): Json<FunnelBody>,
) -> Response {
    if body.on {
        run_setup(
            &remote,
            "tools.funnel",
            "Opening the guest address",
            true,
            true,
        )
        .await
    } else {
        let port = remote.runtime().port;
        let setup = remote.tailscale_setup();
        let result = match tokio::task::spawn_blocking(move || setup.funnel(port, false)).await {
            Ok(result) => result,
            Err(error) => {
                return error_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format!("Tailscale job failed: {error}"),
                );
            }
        };
        if let Err(error) = result {
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, &error);
        }
        // Go re-detects after closing the funnel; refresh the cache the same way.
        status_response(remote, true).await
    }
}
