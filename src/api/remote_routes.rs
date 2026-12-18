//! Remote device, pairing, and session management routes (single-owner).
//! The same routes are mounted on the owner and phone listeners by `api::listener`.

use crate::api::event_hub::EventHub;
use crate::api::listener::RequestTrust;
use crate::app::AppState;
use crate::remote::{PairBody, PutRemoteBody, RemoteError, RemoteState, RuntimeUpdate, ScopeBody};
use axum::{
    Json, Router,
    extract::{Extension, Path, RawQuery, Request},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use serde_json::json;
use std::sync::Arc;
use tracing::warn;

pub use super::http_util::DEVICE_COOKIE;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/remote/pair", post(post_pair))
        .route("/remote/session", delete(delete_session))
        .merge(owner_router())
}

/// Management routes are owner-only: a paired device presenting its cookie
/// cannot reach them, which is the default-deny half of the scope model.
fn owner_router() -> Router<AppState> {
    Router::new()
        .route("/remote", get(get_remote).put(put_remote))
        .route("/remote/pairing", post(post_pairing).delete(delete_pairing))
        .route(
            "/remote/devices/{did}",
            axum::routing::put(put_device).delete(delete_device),
        )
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
        RemoteError::Off | RemoteError::Full => StatusCode::CONFLICT,
        RemoteError::BadCode | RemoteError::Forbidden => StatusCode::FORBIDDEN,
        RemoteError::Locked => StatusCode::TOO_MANY_REQUESTS,
        RemoteError::InvalidName | RemoteError::InvalidPort => StatusCode::BAD_REQUEST,
        RemoteError::Store | RemoteError::Entropy => StatusCode::INTERNAL_SERVER_ERROR,
    };
    error_response(status, error.message())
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
    status_response(remote, false).await
}

async fn post_pairing(
    Extension(remote): Extension<Arc<RemoteState>>,
    Json(body): Json<ScopeBody>,
) -> Response {
    if !remote.runtime().enabled {
        return mapped(RemoteError::Off);
    }
    match remote.new_pairing(&body.scope) {
        Ok(pairing) => Json(pairing).into_response(),
        Err(error) => mapped(error),
    }
}

async fn delete_pairing(Extension(remote): Extension<Arc<RemoteState>>) -> StatusCode {
    remote.cancel_pairing();
    StatusCode::NO_CONTENT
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
            status_response(remote, false).await
        }
        Ok(None) => error_response(StatusCode::NOT_FOUND, "unknown device"),
        Err(error) => mapped(error),
    }
}

async fn delete_device(
    Path(did): Path<String>,
    Extension(remote): Extension<Arc<RemoteState>>,
    Extension(events): Extension<Arc<EventHub>>,
) -> Response {
    match remote.revoke_device(&did) {
        Ok(true) => {
            events.publish(json!({"type": "changed", "what": "devices", "id": did}));
            status_response(remote, false).await
        }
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
    let (client_ip, secure) = trust.as_ref().map_or(("", false), |Extension(trust)| {
        (trust.client_ip.as_str(), trust.secure)
    });
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    match remote.pair(&body.code, &body.name, user_agent, client_ip) {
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
    events.publish(json!({ "type": "changed", "what": "devices", "id": device.id }));
    let mut response = StatusCode::NO_CONTENT.into_response();
    super::http_util::set_device_cookie(response.headers_mut(), "", 0, secure);
    response
}
