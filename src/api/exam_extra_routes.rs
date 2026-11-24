//! Routes for exam assets, contest, grading and package import/export.
//! Owned by the exam-completion wave; add routes here without editing api/mod.rs.

use super::ApiError;
use super::event_hub::EventHub;
use super::exam_domain::{ExamExport, Store, sanitize_scan_name};
use super::jobs::{Job, JobExecutor, JobResult, JobStore, check_guest_ai};
use super::lessons::learner_from_request;
use super::listener::RequestTrust;
use super::remote_domain::RemoteState;
use crate::app::AppState;
use crate::fsutil::{self, FsError};
use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Extension, FromRequest, Multipart, Path, Query, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::sync::Arc;

/// Go caps scan uploads with `MaxBytesReader(..., 200<<20)`.
const MAX_SCAN_BODY: usize = 200 * 1024 * 1024;

pub fn router() -> Router<AppState> {
    // Keep the raised body limit on this route only: other /api writes keep
    // Axum's default limit.
    let scans = Router::new()
        .route(
            "/courses/{id}/exam/attempts/{aid}/scans",
            post(upload_scans),
        )
        .layer(DefaultBodyLimit::max(MAX_SCAN_BODY));
    Router::new()
        .route("/courses/{id}/exam/asset", get(asset))
        .route("/courses/{id}/exam/attempts/{aid}/contest", post(contest))
        .route("/courses/{id}/exam/attempts/{aid}/grade", post(grade))
        .route("/courses/{id}/exam/export", get(export))
        .route("/courses/{id}/exam/import", post(import))
        .merge(scans)
}

fn store_for(state: &AppState, id: &str) -> Result<Store, ApiError> {
    if !fsutil::valid_name(id) {
        return Err(ApiError::NotFound("unknown course"));
    }
    let library = state.library();
    let course = library
        .course(id)?
        .ok_or(ApiError::NotFound("unknown course"))?;
    let root_display = state.library_root_display();
    let root = std::path::Path::new(&root_display);
    let course_dir = fsutil::safe_join(root, id)?;
    Ok(Store::new(
        course_dir.join("study").join("exam"),
        id.to_owned(),
        course.primary_language,
    ))
}

fn domain_error(error: FsError) -> ApiError {
    match error {
        FsError::Invalid(message) if !message.contains("does not exist") => {
            ApiError::BadRequest(message)
        }
        other => ApiError::Fs(other),
    }
}

fn as_value<T: serde::Serialize>(value: T) -> Result<Json<Value>, ApiError> {
    serde_json::to_value(value)
        .map(Json)
        .map_err(|error| ApiError::BadRequest(error.to_string()))
}

fn grade_job(course: &str, aid: &str, learner: &str) -> Job {
    let mut params = Map::new();
    params.insert("attempt".to_owned(), Value::String(aid.to_owned()));
    if !learner.is_empty() {
        params.insert("learner".to_owned(), Value::String(learner.to_owned()));
    }
    Job {
        id: String::new(),
        kind: "exam.grade".to_owned(),
        course: course.to_owned(),
        params,
        title: "Grading exam".to_owned(),
        status: String::new(),
        created: String::new(),
        started: None,
        finished: None,
        provider: String::new(),
        model: String::new(),
        tier: None,
        effort: None,
        after: None,
        result: None,
        error: None,
        log: None,
        usage: None,
        usage_by_provider: None,
        usage_by_model: None,
    }
}

/// A submitted or contested attempt always gets a grade job, even when no
/// item can be scored locally; reuse the active job the way Go does.
async fn enqueue_grade_job(
    jobs: &JobStore,
    executor: &Arc<dyn JobExecutor>,
    course: &str,
    aid: &str,
    learner: &str,
) -> Job {
    let listed = jobs.list();
    let active = listed.into_iter().find(|job| {
        job.kind == "exam.grade"
            && job.course == course
            && job.params.get("attempt").and_then(Value::as_str) == Some(aid)
            && job
                .params
                .get("learner")
                .and_then(Value::as_str)
                .unwrap_or("")
                == learner
            && matches!(job.status.as_str(), "queued" | "running")
    });
    active.unwrap_or_else(|| executor.enqueue(grade_job(course, aid, learner)))
}

#[derive(Deserialize)]
pub struct AssetQuery {
    #[serde(default)]
    path: String,
}

pub async fn asset(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<AssetQuery>,
) -> Result<Response, ApiError> {
    let store = store_for(&state, &id)?;
    if query.path.is_empty() {
        return Err(ApiError::BadRequest("path is required".to_owned()));
    }
    // The frontend asks for `diagrams/<name>`; exam-root files such as
    // bank.json and attempts/*.json are never learn-readable assets.
    let normalized = query.path.replace('\\', "/");
    let relative = normalized
        .strip_prefix("diagrams/")
        .ok_or_else(|| ApiError::BadRequest("asset path must be under diagrams/".to_owned()))?;
    let path = fsutil::safe_join(&store.dir.join("diagrams"), relative)?;
    if !path.is_file() {
        return Err(ApiError::NotFound("file does not exist"));
    }
    let bytes = std::fs::read(&path).map_err(|error| ApiError::Fs(error.into()))?;
    let extension = path
        .extension()
        .and_then(|part| part.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let content_type = match extension.as_str() {
        "svg" => "image/svg+xml",
        "json" => "application/json; charset=utf-8",
        "html" | "htm" | "md" | "txt" | "puml" | "iuml" | "tex" | "java" | "ex" | "exs" | "go"
        | "py" | "c" | "h" | "sql" | "csv" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    };
    let mut response = (StatusCode::OK, Body::from(bytes)).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("inline"),
    );
    if extension == "svg" {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(
                "default-src 'none'; style-src 'unsafe-inline'; img-src data:",
            ),
        );
    }
    Ok(response)
}

#[derive(Deserialize)]
struct ContestBody {
    #[serde(default)]
    n: i64,
    #[serde(default)]
    note: String,
}

pub async fn contest(
    State(state): State<AppState>,
    Extension(jobs): Extension<JobStore>,
    Extension(executor): Extension<Arc<dyn JobExecutor>>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Path((id, aid)): Path<(String, String)>,
    body: String,
) -> Result<Json<Value>, ApiError> {
    let payload: ContestBody = serde_json::from_str(&body)
        .map_err(|_| ApiError::BadRequest("invalid JSON body".to_owned()))?;
    let exam_store = store_for(&state, &id)?;
    let attempt = exam_store
        .contest(&aid, payload.n, &payload.note)
        .map_err(domain_error)?;
    let client_ip = trust
        .as_ref()
        .map_or("", |Extension(trust)| trust.client_ip.as_str());
    let learner = learner_from_request(&headers, &remote, client_ip);
    // Go swallows the quota error here: the contest itself is already saved.
    if check_guest_ai(&jobs, &learner).is_ok() {
        enqueue_grade_job(&jobs, &executor, &id, &aid, &learner).await;
    }
    as_value(attempt)
}

pub async fn grade(
    State(state): State<AppState>,
    Extension(jobs): Extension<JobStore>,
    Extension(executor): Extension<Arc<dyn JobExecutor>>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Path((id, aid)): Path<(String, String)>,
) -> Result<Json<Job>, ApiError> {
    let exam_store = store_for(&state, &id)?;
    let client_ip = trust
        .as_ref()
        .map_or("", |Extension(trust)| trust.client_ip.as_str());
    let learner = learner_from_request(&headers, &remote, client_ip);
    check_guest_ai(&jobs, &learner)?;
    // Enqueue first: the job stays queued for retry when rubric items still
    // need a provider and this request returns 400.
    let mut job = enqueue_grade_job(&jobs, &executor, &id, &aid, &learner).await;
    let (_attempt, graded) = exam_store.grade_locally(&aid).map_err(domain_error)?;
    job.result = Some(JobResult {
        summary: format!("graded {graded} item(s) locally"),
        changed: Vec::new(),
    });
    Ok(Json(job))
}

pub async fn export(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let store = store_for(&state, &id)?;
    as_value(store.export()?)
}

pub async fn import(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: String,
) -> Result<Json<Value>, ApiError> {
    let package: ExamExport = serde_json::from_str(&body)
        .map_err(|_| ApiError::BadRequest("invalid exam package".to_owned()))?;
    let store = store_for(&state, &id)?;
    let added = store.import(&package).map_err(domain_error)?;
    Ok(Json(json!({ "added": added })))
}

fn unsupported_media_type() -> Response {
    let mut response = (
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        Json(json!({ "error": "Content-Type must be multipart/form-data" })),
    )
        .into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    response
}

/// `multipart/form-data` upload of scan photos, as in Go's `uploadScans`.
pub async fn upload_scans(
    State(state): State<AppState>,
    Path((id, aid)): Path<(String, String)>,
    Extension(hub): Extension<Arc<EventHub>>,
    request: Request,
) -> Result<Response, ApiError> {
    let content_type = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    let base = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if base != "multipart/form-data" {
        return Ok(unsupported_media_type());
    }

    let exam_store = store_for(&state, &id)?;
    if !fsutil::valid_name(&aid) {
        return Err(ApiError::NotFound("unknown attempt"));
    }
    exam_store.load_attempt(&aid).map_err(domain_error)?;

    let mut multipart = Multipart::from_request(request, &state)
        .await
        .map_err(|error| ApiError::BadRequest(format!("bad upload: {error}")))?;
    let mut saved = Vec::new();
    let mut index = 0usize;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|error| ApiError::BadRequest(format!("bad upload: {error}")))?
    {
        let field_name = field.name().unwrap_or("");
        if field_name != "files[]" && field_name != "files" {
            continue;
        }
        let Some(raw_name) = field.file_name().map(str::to_owned) else {
            continue;
        };
        index += 1;
        // Go's sanitizer would quietly flatten a traversal name; reject it
        // instead so no derived path can ever point outside the scan folder.
        if !raw_name.is_empty() && fsutil::check_rel(&raw_name).is_err() {
            return Err(ApiError::BadRequest(
                "bad upload: unsafe file name".to_owned(),
            ));
        }
        let sanitized = sanitize_scan_name(&raw_name);
        let name = if sanitized.is_empty() {
            format!("scan-{index}")
        } else {
            sanitized
        };
        if !fsutil::valid_name(&name) {
            return Err(ApiError::BadRequest(
                "bad upload: unsafe file name".to_owned(),
            ));
        }
        let bytes = field
            .bytes()
            .await
            .map_err(|error| ApiError::BadRequest(format!("bad upload: {error}")))?;
        let saved_name = exam_store
            .save_scan(&aid, &name, &bytes)
            .map_err(domain_error)?;
        saved.push(saved_name);
    }
    tracing::info!(course = %id, attempt_id = %aid, files = saved.len(), "exam scans uploaded");
    hub.publish(json!({ "type": "changed", "course": id, "what": "exam" }));
    Ok(Json(json!({ "files": saved })).into_response())
}
