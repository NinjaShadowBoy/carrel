//! Routes for exam assets, contest, grading and package import/export.

use super::ApiError;
use super::courses::file_response;
use super::event_hub::EventHub;
use super::exam::store_for;
use super::jobs::{Job, JobExecutor, JobResult, JobStore};
use super::lifecycle_routes::DeleteResponse;
use super::upload::{
    PartData, SpillBudget, UploadSpill, from_extension, read_part_with_budget, scan_multipart_error,
};
use crate::app::AppState;
use crate::exam::{ExamExport, sanitize_scan_name};
use crate::fsutil::{self, FsError};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Extension, FromRequest, Multipart, Path, Query, Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::sync::Arc;

/// Scan upload body limit (200 MiB).
const MAX_SCAN_BODY: usize = 200 * 1024 * 1024;

pub fn router() -> Router<AppState> {
    let scans = Router::new()
        .route(
            "/courses/{id}/exam/attempts/{aid}/scans",
            get(list_scans).post(upload_scans),
        )
        .layer(DefaultBodyLimit::max(MAX_SCAN_BODY));
    Router::new()
        .route("/courses/{id}/exam/asset", get(asset))
        .route("/courses/{id}/exam/attempts/{aid}/contest", post(contest))
        .route("/courses/{id}/exam/attempts/{aid}/grade", post(grade))
        .route("/courses/{id}/exam/attempts/{aid}/run", post(run_sample))
        .route(
            "/courses/{id}/exam/attempts/{aid}/scans/{file}",
            delete(delete_scan),
        )
        .route("/courses/{id}/exam/export", get(export))
        .route("/courses/{id}/exam/import", post(import))
        .merge(scans)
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
    Job::new("exam.grade", course, "Grading exam", params)
}

async fn enqueue_grade_job(
    jobs: &JobStore,
    executor: &Arc<dyn JobExecutor>,
    course: &str,
    aid: &str,
) -> Job {
    jobs.find_active_grade(course, aid)
        .unwrap_or_else(|| executor.enqueue(grade_job(course, aid)))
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
    let normalized = query.path.replace('\\', "/");
    let relative = normalized
        .strip_prefix("diagrams/")
        .ok_or_else(|| ApiError::BadRequest("asset path must be under diagrams/".to_owned()))?;
    let path = fsutil::safe_join(&store.dir.join("diagrams"), relative)?;
    if !path.is_file() {
        return Err(ApiError::NotFound("file does not exist"));
    }
    let bytes = std::fs::read(&path).map_err(|error| ApiError::Fs(error.into()))?;
    Ok(file_response(relative, bytes))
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
    Extension(hub): Extension<Arc<EventHub>>,
    Extension(jobs): Extension<JobStore>,
    Extension(executor): Extension<Arc<dyn JobExecutor>>,
    Path((id, aid)): Path<(String, String)>,
) -> Result<Json<Job>, ApiError> {
    let exam_store = store_for(&state, &id)?;
    let attempt = exam_store.load_attempt(&aid).map_err(domain_error)?;
    if attempt.status == crate::exam::AttemptStatus::InProgress {
        return Err(ApiError::BadRequest("attempt not submitted yet".to_owned()));
    }
    if attempt.mode != "paper" {
        match exam_store.grade_locally(&aid) {
            Ok((_updated, graded)) => {
                if graded > 0 {
                    hub.publish(json!({ "type": "changed", "course": id, "what": "exam" }));
                }
                let mut job = grade_job(&id, &aid);
                job.status = crate::jobs::JobStatus::Done;
                job.result = Some(JobResult {
                    summary: if graded > 0 {
                        format!("graded {graded} item(s) locally")
                    } else {
                        "already graded".to_owned()
                    },
                    changed: Vec::new(),
                });
                return Ok(Json(job));
            }
            Err(_) => {
                // Pending rubric or contested items still need the AI grader.
            }
        }
    }
    let job = enqueue_grade_job(&jobs, &executor, &id, &aid).await;
    Ok(Json(job))
}

#[derive(Deserialize)]
struct RunSampleBody {
    item: usize,
    #[serde(default)]
    code: String,
}

/// Execute ONLY `q.sample_tests` during an in-progress attempt (`Scope::Owner`).
pub async fn run_sample(
    State(state): State<AppState>,
    Path((id, aid)): Path<(String, String)>,
    body: String,
) -> Result<Json<Value>, ApiError> {
    let payload: RunSampleBody = serde_json::from_str(&body)
        .map_err(|_| ApiError::BadRequest("invalid JSON body".to_owned()))?;
    if payload.code.len() > crate::sandbox::MAX_CODE_BYTES {
        return Err(ApiError::TooLarge(format!(
            "code exceeds {}-byte limit",
            crate::sandbox::MAX_CODE_BYTES
        )));
    }
    let enabled = crate::config::Config::load()
        .settings
        .get("practical_runner_enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !enabled {
        return Err(ApiError::ForbiddenWithHint {
            message: "practical code runner is disabled".to_owned(),
            hint: "Enable `practical_runner_enabled` in Settings on the PC to run sample tests."
                .to_owned(),
        });
    }
    let exam_store = store_for(&state, &id)?;
    let attempt = exam_store.load_attempt(&aid).map_err(domain_error)?;
    if attempt.status != crate::exam::AttemptStatus::InProgress {
        return Err(ApiError::BadRequest(
            "sample tests can only run while the attempt is in progress".to_owned(),
        ));
    }
    let target_n = payload.item as i64;
    let Some(item) = attempt.items.iter().find(|it| it.n == target_n) else {
        return Err(ApiError::NotFound("item does not exist"));
    };
    let preset = item
        .q
        .get("env")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::BadRequest("item has no sandbox env preset".to_owned()))?
        .to_owned();
    if !crate::sandbox::is_valid_preset(&preset) {
        return Err(ApiError::BadRequest(format!(
            "unknown sandbox preset {preset:?}"
        )));
    }
    let sample_tests = item
        .q
        .get("sample_tests")
        .filter(|v| !v.is_null())
        .cloned()
        .ok_or_else(|| ApiError::BadRequest("item has no sample_tests".to_owned()))?;
    let req = crate::sandbox::ExecRequest {
        preset,
        code: payload.code,
        tests: sample_tests,
    };
    let sandbox = state.sandbox();
    let result = tokio::task::spawn_blocking(move || sandbox.run(&req))
        .await
        .map_err(|error| ApiError::BadRequest(format!("sandbox runner failed: {error}")))?
        .map_err(|error| match error {
            crate::sandbox::SandboxError::CodeTooLarge { size, limit } => ApiError::TooLarge(
                format!("code size ({size} bytes) exceeds {limit}-byte limit"),
            ),
            crate::sandbox::SandboxError::InvalidPreset(p) => {
                ApiError::BadRequest(format!("unknown sandbox preset {p:?}"))
            }
            crate::sandbox::SandboxError::Unavailable(msg) => ApiError::SandboxUnavailable(msg),
            other => ApiError::BadRequest(other.to_string()),
        })?;
    as_value(result)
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
    let msg = "Content-Type must be multipart/form-data";
    let mut response = (
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        Json(json!({
            "error": msg,
            "code": "UNSUPPORTED_MEDIA_TYPE",
            "message": msg,
            "hint": "Upload scans using multipart/form-data."
        })),
    )
        .into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    response
}

fn ensure_scans_editable(attempt: &crate::exam::Attempt) -> Result<(), ApiError> {
    if attempt.mode != "paper" {
        return Err(ApiError::BadRequest(
            "scans are only allowed on paper attempts".to_owned(),
        ));
    }
    if attempt.status == crate::exam::AttemptStatus::Graded {
        return Err(ApiError::Conflict(
            "cannot modify scans on a graded attempt".to_owned(),
        ));
    }
    Ok(())
}

/// `multipart/form-data` upload of scan photos for paper attempts.
pub async fn upload_scans(
    State(state): State<AppState>,
    Path((id, aid)): Path<(String, String)>,
    Extension(hub): Extension<Arc<EventHub>>,
    spill: Option<Extension<Arc<dyn UploadSpill>>>,
    request: Request,
) -> Result<Response, ApiError> {
    let spill = from_extension(spill);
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
    let attempt = exam_store.load_attempt(&aid).map_err(domain_error)?;
    ensure_scans_editable(&attempt)?;

    let mut multipart = Multipart::from_request(request, &state)
        .await
        .map_err(|error| ApiError::BadRequest(format!("bad upload: {error}")))?;
    let mut bracketed: Vec<(String, PartData)> = Vec::new();
    let mut plain: Vec<(String, PartData)> = Vec::new();
    let budget = SpillBudget::new(32 << 20);
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|error| ApiError::BadRequest(format!("bad upload: {error}")))?
    {
        let field_name = field.name().unwrap_or("");
        if field_name != "files[]" && field_name != "files" {
            continue;
        }
        let use_brackets = field_name == "files[]";
        let Some(raw_name) = field.file_name().map(str::to_owned) else {
            continue;
        };
        if !raw_name.is_empty() && fsutil::check_rel(&raw_name).is_err() {
            return Err(ApiError::BadRequest(
                "bad upload: unsafe file name".to_owned(),
            ));
        }
        let sanitized = sanitize_scan_name(&raw_name);
        let data = read_part_with_budget(
            field,
            32 << 20,
            spill.as_ref(),
            &budget,
            scan_multipart_error,
        )
        .await?;
        if use_brackets {
            bracketed.push((sanitized, data));
        } else {
            plain.push((sanitized, data));
        }
    }
    bracketed.extend(plain);
    let mut saved = Vec::new();
    for (index, (sanitized, data)) in bracketed.into_iter().enumerate() {
        let name = if sanitized.is_empty() {
            format!("scan-{}", index + 1)
        } else {
            sanitized
        };
        if !fsutil::valid_name(&name) {
            return Err(ApiError::BadRequest(
                "bad upload: unsafe file name".to_owned(),
            ));
        }
        let mut reader = data.into_reader()?;
        let saved_name = exam_store
            .save_scan_reader(&aid, &name, &mut reader)
            .map_err(domain_error)?;
        saved.push(saved_name);
    }
    tracing::info!(course = %id, attempt_id = %aid, files = saved.len(), "exam scans uploaded");
    hub.publish(json!({ "type": "changed", "course": id, "what": "exam" }));
    Ok(Json(json!({ "files": saved })).into_response())
}

pub async fn list_scans(
    State(state): State<AppState>,
    Path((id, aid)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let store = store_for(&state, &id)?;
    let files = store.list_scans(&aid).map_err(domain_error)?;
    Ok(Json(json!({ "files": files })))
}

pub async fn delete_scan(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path((id, aid, file)): Path<(String, String, String)>,
) -> Result<Json<DeleteResponse>, ApiError> {
    let store = store_for(&state, &id)?;
    let attempt = store.load_attempt(&aid).map_err(domain_error)?;
    ensure_scans_editable(&attempt)?;
    let path = store.scan_path(&aid, &file).map_err(domain_error)?;
    if !path.is_file() {
        return Ok(Json(DeleteResponse::idempotent()));
    }
    let scans_dir = store.dir.join("scans").join(&aid);
    fsutil::with_path_lock(&scans_dir, || -> Result<(), ApiError> {
        fsutil::remove_if_exists(&path)?;
        Ok(())
    })?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "exam" }));
    Ok(Json(DeleteResponse::permanent(None)))
}
