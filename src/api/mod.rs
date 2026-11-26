pub mod analytics;
pub mod app;
pub mod authoring_routes;
pub mod changelog;
pub mod content_routes;
pub mod course_cards;
pub mod courses;
pub mod event_hub;
pub mod events;
pub mod exam;
pub mod exam_extra_routes;
pub mod http_util;
pub mod jobs;
pub mod lesson_detail;
pub mod lessons;
pub mod listener;
pub mod package_routes;
pub mod remote_routes;
pub mod static_files;
pub mod system_routes;
pub mod tools_routes;
pub mod upload;
pub mod usage;

use crate::app::AppState;
use crate::fsutil::FsError;
use crate::remote::RemoteState;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Extension, Request, State},
    http::{
        HeaderValue, Method, StatusCode,
        header::{self, CACHE_CONTROL},
    },
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use listener::ListenerMode;
use serde_json::json;
use std::sync::Arc;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use tracing::Instrument;

// Default queue-only router for tests and embedders; the binary shares its hub,
// store, runtime and remote state through `app_with_shared_parts`.
#[allow(dead_code)]
pub fn app(state: AppState, web_dir: PathBuf) -> Router {
    app_with_events(state, web_dir, Arc::new(event_hub::EventHub::default()))
}

pub fn app_with_events(
    state: AppState,
    web_dir: PathBuf,
    events: Arc<event_hub::EventHub>,
) -> Router {
    let store = jobs::JobStore::default();
    let executor: Arc<dyn jobs::JobExecutor> = Arc::new(jobs::InProcessExecutor {
        store: store.clone(),
        events: events.clone(),
    });
    app_with_job_parts(state, web_dir, events, store, executor)
}

// The phone listener gate and the routes must share one RemoteState so pairing
// and cookie checks see the same devices.
#[allow(dead_code)] // queue-only convenience constructor; main builds shared parts directly
pub fn app_with_shared(
    state: AppState,
    web_dir: PathBuf,
    events: Arc<event_hub::EventHub>,
    remote: Arc<RemoteState>,
) -> Router {
    let store = jobs::JobStore::default();
    let executor: Arc<dyn jobs::JobExecutor> = Arc::new(jobs::InProcessExecutor {
        store: store.clone(),
        events: events.clone(),
    });
    app_with_shared_parts(state, web_dir, events, store, executor, remote)
}

// Queue-only constructor for tests that inject a runtime seam without sharing
// RemoteState; production uses the offline runtime via `app_with_shared_parts`.
pub fn app_with_job_parts(
    state: AppState,
    web_dir: PathBuf,
    events: Arc<event_hub::EventHub>,
    store: jobs::JobStore,
    executor: Arc<dyn jobs::JobExecutor>,
) -> Router {
    app_with_shared_parts(
        state,
        web_dir,
        events,
        store,
        executor,
        Arc::new(RemoteState::default()),
    )
}

pub fn app_with_shared_parts(
    state: AppState,
    web_dir: PathBuf,
    events: Arc<event_hub::EventHub>,
    store: jobs::JobStore,
    executor: Arc<dyn jobs::JobExecutor>,
    remote: Arc<RemoteState>,
) -> Router {
    let api = Router::new()
        .route("/app", get(app::info))
        .route("/app/settings", put(app::put_settings))
        .route("/courses", get(courses::list))
        .route("/courses/{id}", get(courses::detail))
        .route("/courses/{id}/file", get(courses::file))
        .route("/courses/{id}/lessons/{lid}", get(lessons::detail))
        .route("/courses/{id}/exam/attempts", post(exam::new_attempt))
        .route("/courses/{id}/exam/attempts/{aid}", get(exam::get_attempt))
        .route(
            "/courses/{id}/exam/attempts/{aid}/start",
            post(exam::start_attempt),
        )
        .route(
            "/courses/{id}/exam/attempts/{aid}/submit",
            post(exam::submit_attempt),
        )
        .route(
            "/courses/{id}/exam/attempts/{aid}/abandon",
            post(exam::abandon_attempt),
        )
        .route("/courses/{id}/exam/summary", get(exam::summary))
        .route("/jobs", get(jobs::list).post(jobs::create))
        .route("/jobs/{id}", get(jobs::get))
        .route("/jobs/{id}/cancel", post(jobs::cancel))
        .route("/jobs/{id}/resume", post(jobs::resume))
        .route("/usage", get(usage::summary))
        .route("/analytics", get(analytics::report))
        .route("/changelog", get(changelog::get))
        .route("/events", get(events::stream))
        .merge(content_routes::router())
        .merge(exam_extra_routes::router())
        .merge(package_routes::router())
        .merge(system_routes::router())
        .merge(authoring_routes::router())
        .merge(remote_routes::router())
        .merge(tools_routes::router())
        .fallback(api_not_found)
        .layer(Extension(store))
        .layer(Extension(executor))
        .layer(Extension(remote))
        .layer(Extension(events))
        .layer(DefaultBodyLimit::max(32 * 1024 * 1024))
        // Inside api_headers so the 409 still gets a request id and no-store.
        .layer(middleware::from_fn_with_state(
            state.clone(),
            require_library,
        ))
        .layer(middleware::from_fn(api_headers))
        .with_state(state);

    Router::new()
        .nest("/api", api)
        .fallback_service(static_files::service(web_dir))
}

#[derive(Debug)]
pub enum ApiError {
    Fs(FsError),
    NotFound(&'static str),
    BadRequest(String),
    Conflict(String),
    TooLarge(String),
    UnsupportedMedia(String),
}

impl From<FsError> for ApiError {
    fn from(value: FsError) -> Self {
        Self::Fs(value)
    }
}

impl ApiError {
    fn status_and_message(&self) -> (StatusCode, String) {
        match self {
            Self::NotFound(message) => (StatusCode::NOT_FOUND, (*message).to_owned()),
            Self::BadRequest(message) => (StatusCode::BAD_REQUEST, message.clone()),
            Self::Conflict(message) => (StatusCode::CONFLICT, message.clone()),
            Self::TooLarge(message) => (StatusCode::PAYLOAD_TOO_LARGE, message.clone()),
            Self::UnsupportedMedia(message) => {
                (StatusCode::UNSUPPORTED_MEDIA_TYPE, message.clone())
            }
            Self::Fs(error) => {
                let message = error.to_string();
                let status = match error {
                    FsError::UnsafePath => StatusCode::BAD_REQUEST,
                    FsError::Io(source) if source.kind() == std::io::ErrorKind::NotFound => {
                        StatusCode::NOT_FOUND
                    }
                    FsError::Invalid(detail) if detail.contains("does not exist") => {
                        StatusCode::NOT_FOUND
                    }
                    _ => StatusCode::INTERNAL_SERVER_ERROR,
                };
                (status, message)
            }
        }
    }

    pub fn message(&self) -> String {
        self.status_and_message().1
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, message) = self.status_and_message();

        let mut response = (status, Json(json!({ "error": message }))).into_response();
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json; charset=utf-8"),
        );
        response
    }
}

async fn api_not_found() -> ApiError {
    ApiError::NotFound("not found")
}

static REQUEST_COUNTER: AtomicU64 = AtomicU64::new(0);

fn new_request_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let sequence = REQUEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("req-{:08x}", (nanos ^ sequence.rotate_left(13)) as u32)
}

fn host_name(raw: &str) -> &str {
    let raw = raw.trim();
    if let Some(rest) = raw.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        raw.split(':').next().unwrap_or(raw)
    }
}

fn is_loopback_host(raw: &str) -> bool {
    matches!(
        host_name(raw).to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "::1"
    )
}

fn emit_http_request(
    level: tracing::Level,
    method: &str,
    path: &str,
    status: StatusCode,
    duration_ms: u128,
) {
    macro_rules! emit {
        ($level:ident) => {
            tracing::$level!(
                component = "http",
                method = method,
                path = path,
                status = status.as_u16(),
                duration_ms = duration_ms,
                "http request"
            )
        };
    }
    match level {
        tracing::Level::ERROR => emit!(error),
        tracing::Level::WARN => emit!(warn),
        tracing::Level::INFO => emit!(info),
        tracing::Level::DEBUG => emit!(debug),
        tracing::Level::TRACE => emit!(trace),
    };
}

fn optional_sidecar(path: &str, query: Option<&str>) -> bool {
    let is_sidecar = |value: &str| {
        let lower = value.to_ascii_lowercase();
        lower.ends_with(".fig.json") || lower.ends_with(".labels.json")
    };
    is_sidecar(path)
        || query.is_some_and(|query| {
            query.split('&').any(|pair| {
                pair.split_once('=')
                    .is_some_and(|(key, value)| key == "path" && is_sidecar(value))
            })
        })
}

/// Routes Go serves with no library open: app/library/config, remote setup,
/// tool/provider probes, job/state readouts, logs, report, usage, analytics,
/// changelog and events. `POST /jobs` still needs a course, so it is gated.
fn library_free(method: &Method, path: &str) -> bool {
    let read_only = matches!(method, &Method::GET | &Method::HEAD);
    (read_only
        && matches!(
            path,
            "/app" | "/jobs" | "/report" | "/events" | "/usage" | "/analytics" | "/changelog"
        ))
        || matches!(
            (method, path),
            (&Method::PUT, "/app/settings")
                | (&Method::POST, "/app/library")
                | (&Method::POST, "/debug/client-error")
        )
        || (*method == Method::POST && path.starts_with("/jobs/") && path.ends_with("/cancel"))
        || matches!(path, "/fs/dirs" | "/remote" | "/debug/logs")
        || path.starts_with("/remote/")
        || path.starts_with("/tools/")
        || path.starts_with("/providers/")
        || (read_only && path.starts_with("/jobs/"))
}

/// Go's `ErrNoLibrary` mapping: library-dependent routes return 409 until a
/// library is opened through `POST /api/app/library`.
pub async fn require_library(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let library_free = library_free(request.method(), request.uri().path());
    if !state.has_library() && !library_free {
        return ApiError::Conflict("no library open".to_owned()).into_response();
    }
    next.run(request).await
}

pub async fn api_headers(request: Request, next: Next) -> Response {
    // The LAN gate already checked the Host allowlist and Origin/Host equality.
    let lan = request.extensions().get::<ListenerMode>() == Some(&ListenerMode::Lan);
    if !lan {
        let host_ok = request
            .headers()
            .get(header::HOST)
            .and_then(|value| value.to_str().ok())
            .is_some_and(is_loopback_host);
        if !host_ok {
            return (StatusCode::FORBIDDEN, "forbidden host").into_response();
        }

        if let Some(origin) = request
            .headers()
            .get(header::ORIGIN)
            .and_then(|value| value.to_str().ok())
            && origin != "null"
            && !http_util::origin_authority(origin).is_some_and(|auth| is_loopback_host(&auth))
        {
            return (StatusCode::FORBIDDEN, "forbidden origin").into_response();
        }
    }

    let request_id = request
        .headers()
        .get("x-request-id")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| {
            !value.is_empty()
                && value.len() <= 40
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        })
        .map(str::to_owned)
        .unwrap_or_else(new_request_id);
    let span = tracing::info_span!("api_request", request_id = %request_id);
    let event_span = span.clone();

    // Every write needs JSON, even with an empty body; raw package uploads stay exempt.
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let query = request.uri().query().map(str::to_owned);
    let start = std::time::Instant::now();
    let log_path = if path == "/" {
        "/api".to_owned()
    } else {
        format!("/api{path}")
    };
    let upload_route = matches!(
        path.as_str(),
        "/import" | "/api/import" | "/import/inspect" | "/api/import/inspect"
    ) || path.ends_with("/scans");
    if !upload_route
        && matches!(
            method,
            axum::http::Method::POST | axum::http::Method::PUT | axum::http::Method::PATCH
        )
    {
        let ct = request
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let base = ct
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if base != "application/json" {
            let mut response = (
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                Json(json!({ "error": "Content-Type must be application/json" })),
            )
                .into_response();
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json; charset=utf-8"),
            );
            if let Ok(req_header) = HeaderValue::from_str(&request_id) {
                response.headers_mut().insert("x-request-id", req_header);
            }
            response
                .headers_mut()
                .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
            response.headers_mut().insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            let _guard = event_span.enter();
            emit_http_request(
                tracing::Level::WARN,
                method.as_str(),
                &log_path,
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                start.elapsed().as_millis(),
            );
            return response;
        }
    }

    let mut response = next.run(request).instrument(span).await;
    if response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        == Some("application/json")
    {
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json; charset=utf-8"),
        );
    }
    let headers = response.headers_mut();
    if let Ok(req_header) = HeaderValue::from_str(&request_id) {
        headers.insert("x-request-id", req_header);
    }
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    let status = response.status();
    if !(method == axum::http::Method::GET && log_path == "/api/events" && status.as_u16() < 400) {
        let duration_ms = start.elapsed().as_millis();
        let level = if status.as_u16() >= 500 {
            tracing::Level::ERROR
        } else if status == StatusCode::NOT_FOUND && optional_sidecar(&log_path, query.as_deref()) {
            tracing::Level::DEBUG
        } else if status.is_client_error() {
            tracing::Level::WARN
        } else if (method != axum::http::Method::GET && method != axum::http::Method::HEAD)
            || duration_ms > 500
        {
            tracing::Level::INFO
        } else {
            tracing::Level::DEBUG
        };
        let _guard = event_span.enter();
        emit_http_request(level, method.as_str(), &log_path, status, duration_ms);
    }
    response
}
