#[cfg(any(feature = "rewards", feature = "analytics"))]
mod activity;
#[cfg(feature = "analytics")]
pub mod analytics;
pub mod app;
pub mod authoring_routes;
#[cfg(feature = "changelog")]
pub mod changelog;
#[cfg(feature = "assistant")]
pub mod chat;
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
pub mod lifecycle_routes;
pub mod listener;
#[cfg(feature = "notebook")]
mod notebook;
mod offline;
#[cfg(feature = "packages")]
pub mod package_routes;
pub mod remote_routes;
#[cfg(feature = "rewards")]
mod rewards;
pub mod scenarios;
pub mod static_files;
pub mod system_routes;
pub mod tools_routes;
pub mod upload;
#[cfg(feature = "analytics")]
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
use serde::Serialize;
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
        .route("/sandbox/recheck", post(app::recheck_sandbox))
        .route("/update/check", get(app::check_update))
        .route(
            "/app/settings",
            put(app::put_settings).delete(app::delete_settings),
        )
        .route("/courses", get(courses::list))
        .route("/courses/{id}", get(courses::detail))
        .route("/courses/{id}/file", get(courses::file))
        .route("/courses/{id}/lessons/{lid}", get(lessons::detail))
        .route("/courses/{id}/exam/attempts", post(exam::new_attempt))
        .route(
            "/courses/{id}/exam/attempts/{aid}",
            get(exam::get_attempt)
                .put(exam::update_attempt)
                .delete(exam::delete_attempt),
        )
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
        .route(
            "/jobs",
            get(jobs::list)
                .post(jobs::create)
                .delete(jobs::clear_finished_jobs),
        )
        .route("/jobs/{id}", get(jobs::get).delete(jobs::delete_one))
        .route("/jobs/{id}/cancel", post(jobs::cancel))
        .route("/jobs/{id}/resume", post(jobs::resume))
        .route("/events", get(events::stream))
        .merge(content_routes::router())
        .merge(exam_extra_routes::router())
        .merge(system_routes::router())
        .merge(authoring_routes::router())
        .merge(lifecycle_routes::router())
        .merge(remote_routes::router())
        .merge(scenarios::router())
        .merge(tools_routes::router())
        .route("/courses/{id}/offline", get(offline::manifest));
    #[cfg(feature = "analytics")]
    let api = api
        .route("/usage", get(usage::summary))
        .route("/analytics", get(analytics::report))
        .route("/learning-analytics", get(analytics::learning_analytics));
    #[cfg(feature = "rewards")]
    let api = api.route("/study-days", get(rewards::study_days));
    #[cfg(feature = "changelog")]
    let api = api.route("/changelog", get(changelog::get));
    #[cfg(feature = "assistant")]
    let api = api.merge(chat::router());
    #[cfg(feature = "packages")]
    let api = api.merge(package_routes::router());
    #[cfg(feature = "notebook")]
    let api = api.route(
        "/courses/{id}/export/notebook",
        get(notebook::export_notebook),
    );
    let api = api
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

/// One item referencing a target entity, returned inside `409 HAS_DEPENDENTS`.
#[derive(Clone, Debug, Serialize, serde::Deserialize)]
pub struct DependentRef {
    pub kind: String,
    pub id: String,
    pub label: String,
}

#[derive(Debug)]
pub enum ApiError {
    Fs(FsError),
    NotFound(&'static str),
    NotFoundMsg(String),
    BadRequest(String),
    Forbidden(String),
    ForbiddenWithHint {
        message: String,
        hint: String,
    },
    Conflict(String),
    NoLibrary,
    LibraryUnavailable {
        path: String,
    },
    SandboxUnavailable(String),
    HasDependents {
        message: String,
        dependents: Vec<DependentRef>,
    },
    TooLarge(String),
    UnsupportedMedia(String),
}

impl From<FsError> for ApiError {
    fn from(value: FsError) -> Self {
        Self::Fs(value)
    }
}

impl ApiError {
    fn details(&self) -> (StatusCode, &'static str, String, String) {
        match self {
            Self::NotFound(message) => (
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
                (*message).to_owned(),
                "Check that the item still exists and refresh the page.".to_owned(),
            ),
            Self::NotFoundMsg(message) => (
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
                message.clone(),
                "The item may have been moved or removed outside Carrel. Refresh or clean up missing entries.".to_owned(),
            ),
            Self::BadRequest(message) => (
                StatusCode::BAD_REQUEST,
                "BAD_REQUEST",
                message.clone(),
                "Review the input fields and try again.".to_owned(),
            ),
            Self::Forbidden(message) => (
                StatusCode::FORBIDDEN,
                "FORBIDDEN",
                message.clone(),
                "This action is blocked for safety or permission reasons.".to_owned(),
            ),
            Self::ForbiddenWithHint { message, hint } => (
                StatusCode::FORBIDDEN,
                "FORBIDDEN",
                message.clone(),
                hint.clone(),
            ),
            Self::Conflict(message) => (
                StatusCode::CONFLICT,
                "CONFLICT",
                message.clone(),
                "Resolve the conflict or choose a different name and retry.".to_owned(),
            ),
            Self::NoLibrary => (
                StatusCode::CONFLICT,
                "NO_LIBRARY",
                "no library open".to_owned(),
                "Open or create a library folder to continue.".to_owned(),
            ),
            Self::LibraryUnavailable { path } => (
                StatusCode::SERVICE_UNAVAILABLE,
                "LIBRARY_UNAVAILABLE",
                format!("Library folder is unavailable: {path}"),
                "Reconnect the drive or folder, or switch to another library.".to_owned(),
            ),
            Self::SandboxUnavailable(message) => (
                StatusCode::SERVICE_UNAVAILABLE,
                "SANDBOX_UNAVAILABLE",
                message.clone(),
                "Install Kiri, Podman, or Docker, start its daemon, and pull the required preset image (e.g. `carrel-rs sandbox pull python`).".to_owned(),
            ),
            Self::HasDependents { message, .. } => (
                StatusCode::CONFLICT,
                "HAS_DEPENDENTS",
                message.clone(),
                "Confirm cascade deletion (`force=true`) to remove this item along with its dependents.".to_owned(),
            ),
            Self::TooLarge(message) => (
                StatusCode::PAYLOAD_TOO_LARGE,
                "PAYLOAD_TOO_LARGE",
                message.clone(),
                "Use a smaller file within the upload limit.".to_owned(),
            ),
            Self::UnsupportedMedia(message) => (
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "UNSUPPORTED_MEDIA_TYPE",
                message.clone(),
                "Send the request with the expected Content-Type header.".to_owned(),
            ),
            Self::Fs(error) => {
                let message = error.to_string();
                match error {
                    FsError::UnsafePath => (
                        StatusCode::BAD_REQUEST,
                        "UNSAFE_PATH",
                        message,
                        "Use a relative path inside the active library or course folder.".to_owned(),
                    ),
                    FsError::ReservedName(_) => (
                        StatusCode::BAD_REQUEST,
                        "RESERVED_NAME",
                        message,
                        "Choose a different name without Windows reserved device names or trailing dots/spaces.".to_owned(),
                    ),
                    FsError::PathTooLong(_) => (
                        StatusCode::BAD_REQUEST,
                        "PATH_TOO_LONG",
                        message,
                        "Use a shorter folder or file name.".to_owned(),
                    ),
                    FsError::CaseCollision(_) => (
                        StatusCode::CONFLICT,
                        "CASE_COLLISION",
                        message,
                        "Choose a name that does not collide with an existing item regardless of letter case.".to_owned(),
                    ),
                    FsError::Locked { .. } => (
                        StatusCode::CONFLICT,
                        "FILE_LOCKED",
                        message,
                        "Close any app holding the file open (such as another Carrel window, PDF viewer, or sync client) and try again.".to_owned(),
                    ),
                    FsError::DiskFull(_) => (
                        StatusCode::INSUFFICIENT_STORAGE,
                        "DISK_FULL",
                        message,
                        "Free up disk space on the library drive and try again.".to_owned(),
                    ),
                    FsError::ReadOnlyFs(_) => (
                        StatusCode::FORBIDDEN,
                        "READ_ONLY_FS",
                        message,
                        "Check that the library drive is writable and not mounted read-only.".to_owned(),
                    ),
                    FsError::PermissionDenied(_) => (
                        StatusCode::FORBIDDEN,
                        "PERMISSION_DENIED",
                        message,
                        "Check folder permissions or run Carrel from a writable user folder.".to_owned(),
                    ),
                    FsError::CorruptedJson { backup, .. } => (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "CORRUPTED_FILE",
                        message,
                        match backup {
                            Some(b) => format!("The unreadable file was backed up to {b}. Repair it or let Carrel recreate it."),
                            None => "Inspect the file on disk or restore it from a backup.".to_owned(),
                        },
                    ),
                    FsError::NewerSchema { supported, .. } => (
                        StatusCode::CONFLICT,
                        "SCHEMA_TOO_NEW",
                        message,
                        format!("Upgrade Carrel beyond schema v{supported} to open this file; it was left untouched."),
                    ),
                    FsError::NotFound(_) => (
                        StatusCode::NOT_FOUND,
                        "NOT_FOUND",
                        message,
                        "Check whether the file or folder was moved or removed outside Carrel.".to_owned(),
                    ),
                    FsError::Io(source) if source.kind() == std::io::ErrorKind::NotFound => (
                        StatusCode::NOT_FOUND,
                        "NOT_FOUND",
                        message,
                        "Check whether the file or folder was moved or removed outside Carrel.".to_owned(),
                    ),
                    FsError::Invalid(detail) if detail.contains("does not exist") => (
                        StatusCode::NOT_FOUND,
                        "NOT_FOUND",
                        message,
                        "Refresh the view to sync with the current library on disk.".to_owned(),
                    ),
                    _ => (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "INTERNAL_ERROR",
                        message,
                        "Check the diagnostics log or run `carrel-rs doctor` for details.".to_owned(),
                    ),
                }
            }
        }
    }

    pub fn message(&self) -> String {
        self.details().2
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, message, hint) = self.details();
        let mut payload = serde_json::Map::new();
        payload.insert("error".to_owned(), json!(message));
        payload.insert("code".to_owned(), json!(code));
        payload.insert("message".to_owned(), json!(message));
        payload.insert("hint".to_owned(), json!(hint));
        if let Self::HasDependents { dependents, .. } = &self {
            payload.insert("count".to_owned(), json!(dependents.len()));
            payload.insert("dependents".to_owned(), json!(dependents));
        }

        let mut response = (status, Json(serde_json::Value::Object(payload))).into_response();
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

fn is_loopback_host(raw: &str) -> bool {
    matches!(
        http_util::host_name(raw).as_str(),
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
            "/app" | "/jobs" | "/report" | "/events" | "/workspace/editors" | "/update/check"
        ))
        || matches!(
            (method, path),
            (&Method::PUT, "/app/settings")
                | (&Method::DELETE, "/app/settings")
                | (&Method::POST, "/app/library")
                | (&Method::DELETE, "/app/library")
                | (&Method::POST, "/app/shutdown")
                | (&Method::DELETE, "/app/library/recent")
                | (&Method::DELETE, "/jobs")
                | (&Method::POST, "/debug/client-error")
                | (&Method::POST, "/sandbox/recheck")
        )
        || (*method == Method::POST && path.starts_with("/jobs/") && path.ends_with("/cancel"))
        || (*method == Method::DELETE && path.starts_with("/jobs/"))
        || (cfg!(feature = "assistant")
            && *method == Method::DELETE
            && path.starts_with("/chat/threads/"))
        || (cfg!(feature = "assistant") && *method == Method::POST && path == "/chat/turn")
        || (cfg!(feature = "changelog") && read_only && path == "/changelog")
        || (cfg!(feature = "analytics") && read_only && matches!(path, "/usage" | "/analytics"))
        || matches!(path, "/fs/dirs" | "/remote" | "/debug/logs")
        || path.starts_with("/remote/")
        || path.starts_with("/tools/")
        || path.starts_with("/providers/")
        || (read_only && path.starts_with("/jobs/"))
}

/// Go's `ErrNoLibrary` mapping: library-dependent routes return 409 until a
/// library is opened through `POST /api/app/library`, and 503 if the open
/// library folder vanished (e.g. disconnected drive).
pub async fn require_library(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let library_free = library_free(request.method(), request.uri().path());
    if !library_free {
        if !state.has_library() {
            return ApiError::NoLibrary.into_response();
        }
        if !state.library_available() {
            return ApiError::LibraryUnavailable {
                path: state.library_root_display(),
            }
            .into_response();
        }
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
            && !http_util::origin_authority(origin).is_some_and(|auth| is_loopback_host(&auth))
        {
            return (StatusCode::FORBIDDEN, "forbidden origin").into_response();
        }
        if request
            .headers()
            .get("sec-fetch-site")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|site| site.trim().eq_ignore_ascii_case("cross-site"))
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
            let msg = "Content-Type must be application/json";
            let mut response = (
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                Json(json!({
                    "error": msg,
                    "code": "UNSUPPORTED_MEDIA_TYPE",
                    "message": msg,
                    "hint": "Send requests with Content-Type: application/json."
                })),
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
