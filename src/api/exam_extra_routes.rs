//! Routes for exam assets, contest, grading and package import/export.
//! Owned by the exam-completion wave; add routes here without editing api/mod.rs.

use super::ApiError;
use super::courses::file_response;
use super::event_hub::EventHub;
use super::exam::{store_for, store_for_learner};
use super::jobs::{Job, JobExecutor, JobResult, JobStore, check_guest_ai};
use super::lessons::{learner_from_request, request_learner};
use super::lifecycle_routes::DeleteResponse;
use super::listener::RequestTrust;
use super::upload::{
    PartData, SpillBudget, UploadSpill, from_extension, read_part_with_budget, scan_multipart_error,
};
use crate::app::AppState;
use crate::exam::{ExamExport, sanitize_scan_name};
use crate::fsutil::{self, FsError};
use crate::remote::RemoteState;
use crate::trash::StagingTx;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Extension, FromRequest, Multipart, Path, Query, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::sync::Arc;

/// Go caps scan uploads with `MaxBytesReader(..., 200<<20)`.
const MAX_SCAN_BODY: usize = 200 * 1024 * 1024;

pub fn router() -> Router<AppState> {
    // Keep the raised body limit on this route only: other /api writes keep
    // Axum's default limit.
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

fn grade_job(course: &str, aid: &str, learner: &str) -> Job {
    let mut params = Map::new();
    params.insert("attempt".to_owned(), Value::String(aid.to_owned()));
    if !learner.is_empty() {
        params.insert("learner".to_owned(), Value::String(learner.to_owned()));
    }
    Job::new("exam.grade", course, "Grading exam", params)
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
    jobs.find_active_grade(course, aid, learner)
        .unwrap_or_else(|| executor.enqueue(grade_job(course, aid, learner)))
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
    Ok(file_response(relative, bytes))
}

#[derive(Deserialize)]
struct ContestBody {
    #[serde(default)]
    n: i64,
    #[serde(default)]
    note: String,
}

pub struct ContestCtx {
    jobs: JobStore,
    executor: Arc<dyn JobExecutor>,
    remote: Arc<RemoteState>,
    headers: HeaderMap,
    client_ip: String,
}

impl<S: Send + Sync> axum::extract::FromRequestParts<S> for ContestCtx {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        state: &S,
    ) -> Result<Self, Self::Rejection> {
        let Extension(jobs): Extension<JobStore> = Extension::from_request_parts(parts, state)
            .await
            .map_err(|_| ApiError::BadRequest("missing jobs".into()))?;
        let Extension(executor): Extension<Arc<dyn JobExecutor>> =
            Extension::from_request_parts(parts, state)
                .await
                .map_err(|_| ApiError::BadRequest("missing executor".into()))?;
        let Extension(remote): Extension<Arc<RemoteState>> =
            Extension::from_request_parts(parts, state)
                .await
                .map_err(|_| ApiError::BadRequest("missing remote".into()))?;
        let headers = parts.headers.clone();
        let client_ip = parts
            .extensions
            .get::<RequestTrust>()
            .map(|trust| trust.client_ip.clone())
            .unwrap_or_default();
        Ok(Self {
            jobs,
            executor,
            remote,
            headers,
            client_ip,
        })
    }
}

pub async fn contest(
    State(state): State<AppState>,
    ctx: ContestCtx,
    Path((id, aid)): Path<(String, String)>,
    body: String,
) -> Result<Json<Value>, ApiError> {
    let payload: ContestBody = serde_json::from_str(&body)
        .map_err(|_| ApiError::BadRequest("invalid JSON body".to_owned()))?;
    let learner = learner_from_request(&ctx.headers, &ctx.remote, &ctx.client_ip);
    let exam_store = store_for_learner(&state, &id, &learner)?;
    let attempt = exam_store
        .contest(&aid, payload.n, &payload.note)
        .map_err(domain_error)?;
    if check_guest_ai(&ctx.jobs, &learner).is_ok() {
        enqueue_grade_job(&ctx.jobs, &ctx.executor, &id, &aid, &learner).await;
    }
    as_value(attempt)
}

#[allow(clippy::too_many_arguments)]
pub async fn grade(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Extension(jobs): Extension<JobStore>,
    Extension(executor): Extension<Arc<dyn JobExecutor>>,
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Path((id, aid)): Path<(String, String)>,
) -> Result<Json<Job>, ApiError> {
    let learner = request_learner(&headers, &remote, trust.as_ref());
    let exam_store = store_for_learner(&state, &id, &learner)?;
    let attempt = exam_store.load_attempt(&aid).map_err(domain_error)?;
    if attempt.status == "in_progress" {
        return Err(ApiError::BadRequest("attempt not submitted yet".to_owned()));
    }
    if attempt.mode != "paper" {
        match exam_store.grade_locally(&aid) {
            Ok((_updated, graded)) => {
                if graded > 0 {
                    hub.publish(json!({ "type": "changed", "course": id, "what": "exam" }));
                }
                let mut job = grade_job(&id, &aid, &learner);
                job.status = "done".to_owned();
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
    check_guest_ai(&jobs, &learner)?;
    let job = enqueue_grade_job(&jobs, &executor, &id, &aid, &learner).await;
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

/// `multipart/form-data` upload of scan photos, as in Go's `uploadScans`.
pub async fn upload_scans(
    State(state): State<AppState>,
    Path((id, aid)): Path<(String, String)>,
    Extension(hub): Extension<Arc<EventHub>>,
    Extension(remote): Extension<Arc<RemoteState>>,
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

    let client_ip = request
        .extensions()
        .get::<RequestTrust>()
        .map(|trust| trust.client_ip.as_str())
        .unwrap_or("");
    let learner = learner_from_request(request.headers(), &remote, client_ip);
    let exam_store = store_for_learner(&state, &id, &learner)?;
    if !fsutil::valid_name(&aid) {
        return Err(ApiError::NotFound("unknown attempt"));
    }
    exam_store.load_attempt(&aid).map_err(domain_error)?;

    let mut multipart = Multipart::from_request(request, &state)
        .await
        .map_err(|error| ApiError::BadRequest(format!("bad upload: {error}")))?;
    // Go's ParseMultipartForm groups `files[]` before `files` regardless of
    // wire order; keep that order for both the scan-N fallback and the response.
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
        // Go's sanitizer would quietly flatten a traversal name; reject it
        // instead so no derived path can ever point outside the scan folder.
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
    Extension(remote): Extension<Arc<RemoteState>>,
    headers: HeaderMap,
    trust: Option<Extension<RequestTrust>>,
    Path((id, aid)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let learner = request_learner(&headers, &remote, trust.as_ref());
    let store = store_for_learner(&state, &id, &learner)?;
    let files = store.list_scans(&aid).map_err(domain_error)?;
    Ok(Json(json!({ "files": files })))
}

pub async fn delete_scan(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path((id, aid, file)): Path<(String, String, String)>,
) -> Result<Json<DeleteResponse>, ApiError> {
    let store = store_for(&state, &id)?;
    let path = store.scan_path(&aid, &file).map_err(domain_error)?;
    if !path.is_file() {
        return Ok(Json(DeleteResponse::idempotent()));
    }
    let root = PathBuf::from(state.library_root_display());
    let scans_dir = store.dir.join("scans").join(&aid);
    let scan_rel = format!("{id}/study/exam/scans/{aid}/{file}");
    let staged = fsutil::with_path_lock(
        &scans_dir,
        || -> Result<crate::trash::UndoManifest, ApiError> {
            let mut tx = StagingTx::begin(
                &root,
                "library",
                "scan",
                &id,
                &format!("{aid}/{file}"),
                &file,
            )?;
            tx.add_changed_event(json!({ "type": "changed", "course": id, "what": "exam" }));
            tx.move_path(&scan_rel)?;
            Ok(tx.commit()?)
        },
    )?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "exam" }));
    Ok(Json(DeleteResponse::staged(
        staged.token,
        staged.expires_at,
        None,
    )))
}
