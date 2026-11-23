//! Routes for exam assets, contest, grading and package import/export.
//! Owned by the exam-completion wave; add routes here without editing api/mod.rs.

use super::ApiError;
use super::exam_domain::{ExamExport, Store};
use super::jobs::{Job, JobExecutor, JobResult, JobStore};
use crate::app::AppState;
use crate::fsutil::{self, FsError};
use axum::{
    Json, Router,
    body::Body,
    extract::{Extension, Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::sync::Arc;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/courses/{id}/exam/asset", get(asset))
        .route("/courses/{id}/exam/attempts/{aid}/contest", post(contest))
        .route("/courses/{id}/exam/attempts/{aid}/grade", post(grade))
        .route("/courses/{id}/exam/export", get(export))
        .route("/courses/{id}/exam/import", post(import))
}

fn store_for(state: &AppState, id: &str) -> Result<Store, ApiError> {
    if !fsutil::valid_name(id) {
        return Err(ApiError::NotFound("unknown course"));
    }
    let course = state
        .library
        .course(id)?
        .ok_or(ApiError::NotFound("unknown course"))?;
    let root = std::path::Path::new(&state.library_root_display);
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

fn grade_job(course: &str, aid: &str) -> Job {
    let mut params = Map::new();
    params.insert("attempt".to_owned(), Value::String(aid.to_owned()));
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
) -> Job {
    let listed = super::jobs::list(Extension(jobs.clone())).await;
    let active = listed.0.into_iter().find(|job| {
        job.kind == "exam.grade"
            && job.course == course
            && job.params.get("attempt").and_then(Value::as_str) == Some(aid)
            && matches!(job.status.as_str(), "queued" | "running")
    });
    active.unwrap_or_else(|| executor.enqueue(grade_job(course, aid)))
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
    Path((id, aid)): Path<(String, String)>,
    body: String,
) -> Result<Json<Value>, ApiError> {
    let payload: ContestBody = serde_json::from_str(&body)
        .map_err(|_| ApiError::BadRequest("invalid JSON body".to_owned()))?;
    let exam_store = store_for(&state, &id)?;
    let attempt = exam_store
        .contest(&aid, payload.n, &payload.note)
        .map_err(domain_error)?;
    enqueue_grade_job(&jobs, &executor, &id, &aid).await;
    as_value(attempt)
}

pub async fn grade(
    State(state): State<AppState>,
    Extension(jobs): Extension<JobStore>,
    Extension(executor): Extension<Arc<dyn JobExecutor>>,
    Path((id, aid)): Path<(String, String)>,
) -> Result<Json<Job>, ApiError> {
    let exam_store = store_for(&state, &id)?;
    let mut job = enqueue_grade_job(&jobs, &executor, &id, &aid).await;
    // Local grading is best-effort: the job exists even if an item needs a
    // provider or is not submittable, matching Go's GradeAttempt contract.
    if let Ok((_attempt, graded)) = exam_store.grade_locally(&aid) {
        job.result = Some(JobResult {
            summary: format!("graded {graded} item(s) locally"),
            changed: Vec::new(),
        });
    } else {
        tracing::warn!(course = %id, attempt_id = %aid, "local grading incomplete; grade job queued");
    }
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
