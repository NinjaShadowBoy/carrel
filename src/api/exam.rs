use crate::api::event_hub::EventHub;
use crate::api::jobs::{Job, JobExecutor, JobStore};
use crate::api::lifecycle_routes::{DeleteQuery, DeleteResponse};
use crate::api::{ApiError, DependentRef};
use crate::app::AppState;
use crate::exam::store::Store;
use crate::exam::types::{NewOpts, SubmitBody};
use crate::fsutil::{self, FsError};
use axum::{
    Json,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Map, Value, json};
use std::sync::Arc;

pub(crate) fn store_for(state: &AppState, id: &str) -> Result<Store, ApiError> {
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
    let bank_dir = course_dir.join("study").join("exam");
    Ok(Store::new(bank_dir, id.to_owned(), course.primary_language))
}

pub async fn new_attempt(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: String,
) -> Result<impl IntoResponse, ApiError> {
    let opts: NewOpts = if body.trim().is_empty() {
        NewOpts::default()
    } else {
        serde_json::from_str(&body)
            .map_err(|e| ApiError::BadRequest(format!("invalid JSON body: {e}")))?
    };
    let store = store_for(&state, &id)?;
    if !store.has_bank() {
        return Err(ApiError::BadRequest("exam bank does not exist".to_owned()));
    }
    let attempt = store.new_attempt(opts).map_err(ApiError::from)?;
    Ok((StatusCode::OK, Json(crate::exam::public_attempt(&attempt))))
}

pub async fn get_attempt(
    State(state): State<AppState>,
    Path((id, aid)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let store = store_for(&state, &id)?;
    let attempt = store.load_attempt(&aid).map_err(ApiError::from)?;
    Ok(Json(crate::exam::public_attempt(&attempt)).into_response())
}

pub async fn update_attempt(
    State(state): State<AppState>,
    Path((id, aid)): Path<(String, String)>,
    body: String,
) -> Result<Response, ApiError> {
    let parsed: SubmitBody = if body.trim().is_empty() {
        SubmitBody::default()
    } else {
        serde_json::from_str(&body)
            .map_err(|e| ApiError::BadRequest(format!("invalid JSON body: {e}")))?
    };
    let store = store_for(&state, &id)?;
    let path = store.attempt_path(&aid)?;
    if !path.is_file() {
        return Err(ApiError::NotFound("attempt does not exist"));
    }
    let attempt = store.update_draft(&aid, parsed).map_err(|e| match e {
        FsError::Invalid(msg) if !msg.contains("does not exist") => ApiError::BadRequest(msg),
        other => ApiError::from(other),
    })?;
    Ok(Json(crate::exam::public_attempt(&attempt)).into_response())
}

pub async fn delete_attempt(
    State(state): State<AppState>,
    Extension(jobs): Extension<JobStore>,
    Extension(hub): Extension<Arc<EventHub>>,
    Path((id, aid)): Path<(String, String)>,
    Query(q): Query<DeleteQuery>,
) -> Result<Json<DeleteResponse>, ApiError> {
    let store = store_for(&state, &id)?;
    let path = store
        .attempt_path(&aid)
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    if !path.is_file() {
        return Ok(Json(DeleteResponse::idempotent()));
    }

    let active_jobs: Vec<Job> = jobs
        .active_for_course(&id)
        .into_iter()
        .filter(|j| {
            j.kind == "exam.grade"
                && j.params.get("attempt").and_then(Value::as_str) == Some(aid.as_str())
        })
        .collect();
    if !active_jobs.is_empty() && !q.force {
        return Err(ApiError::HasDependents {
            message: format!(
                "Attempt \"{aid}\" is currently being graded ({} active job(s)). Confirm to cancel and delete.",
                active_jobs.len()
            ),
            dependents: active_jobs
                .into_iter()
                .map(|j| DependentRef {
                    kind: "job".into(),
                    id: j.id,
                    label: j.title,
                })
                .collect(),
        });
    }
    for j in &active_jobs {
        jobs.cancel_by_id(&j.id, &hub);
    }

    let scans_dir = store.dir.join("scans").join(&aid);
    store.with_attempts_lock(|| -> Result<(), ApiError> {
        let _ = fsutil::backup_file(&path);
        fsutil::remove_if_exists(&path)?;
        if scans_dir.is_dir() {
            fsutil::remove_dir_all_retry(&scans_dir)?;
        }
        let _ = store.recompute();
        Ok(())
    })?;
    hub.publish(json!({ "type": "changed", "course": id, "what": "exam" }));
    Ok(Json(DeleteResponse::permanent(
        (!active_jobs.is_empty()).then_some(active_jobs.len()),
    )))
}

pub async fn start_attempt(
    State(state): State<AppState>,
    Path((id, aid)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    let store = store_for(&state, &id)?;
    let attempt = store.start(&aid).map_err(ApiError::from)?;
    Ok(Json(crate::exam::public_attempt(&attempt)))
}

pub async fn submit_attempt(
    State(state): State<AppState>,
    Extension(hub): Extension<Arc<EventHub>>,
    Extension(executor): Extension<Arc<dyn JobExecutor>>,
    Extension(store_jobs): Extension<JobStore>,
    Path((id, aid)): Path<(String, String)>,
    body: String,
) -> Result<impl IntoResponse, ApiError> {
    let parsed: SubmitBody = if body.trim().is_empty() {
        SubmitBody::default()
    } else {
        serde_json::from_str(&body)
            .map_err(|e| ApiError::BadRequest(format!("invalid JSON body: {e}")))?
    };
    let store = store_for(&state, &id)?;
    let mut attempt = store.submit(&aid, parsed).map_err(ApiError::from)?;
    let settings = crate::config::Config::load().settings;
    let runner_enabled = settings
        .get("practical_runner_enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if runner_enabled && attempt.mode != "paper" {
        let jobs_to_run: Vec<(i64, crate::sandbox::ExecRequest)> = attempt
            .items
            .iter()
            .filter_map(|item| {
                let preset = item.q.get("env").and_then(Value::as_str)?.trim();
                if !crate::sandbox::is_valid_preset(preset) {
                    return None;
                }
                let tests = item.q.get("tests").filter(|v| !v.is_null())?;
                let empty = match tests {
                    Value::Array(a) => a.is_empty(),
                    Value::String(s) => s.trim().is_empty(),
                    Value::Object(m) => m.is_empty(),
                    _ => false,
                };
                if empty {
                    return None;
                }
                let code = item
                    .answer
                    .get("text")
                    .and_then(Value::as_str)
                    .or_else(|| item.answer.get("choice").and_then(Value::as_str))
                    .unwrap_or("")
                    .to_owned();
                Some((
                    item.n,
                    crate::sandbox::ExecRequest {
                        preset: preset.to_owned(),
                        code,
                        tests: tests.clone(),
                    },
                ))
            })
            .collect();
        if !jobs_to_run.is_empty() {
            let sandbox = state.sandbox();
            let results = tokio::task::spawn_blocking(move || {
                jobs_to_run
                    .into_iter()
                    .map(|(n, req)| {
                        let preset = req.preset.clone();
                        let exec = sandbox.run(&req).unwrap_or_else(|err| {
                            crate::sandbox::ExecResult::unavailable(preset, err.to_string())
                        });
                        (n, exec)
                    })
                    .collect::<Vec<_>>()
            })
            .await
            .unwrap_or_default();
            if !results.is_empty() {
                attempt = store
                    .apply_exec_results(&aid, results)
                    .map_err(ApiError::from)?;
            }
        }
    }
    hub.publish(json!({ "type": "changed", "course": id, "what": "exam" }));
    let auto_grade = settings
        .get("auto_grade")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if auto_grade
        && crate::exam::grading::has_pending(&attempt)
        && store_jobs.find_active_grade(&id, &aid).is_none()
    {
        let mut params = Map::new();
        params.insert("attempt".into(), Value::String(aid.clone()));
        let queued = executor.enqueue(Job::new("exam.grade", &id, "Grading exam", params));
        tracing::info!(
            job_id = %queued.id,
            job_type = %queued.kind,
            course = %id,
            attempt_id = %aid,
            "exam.grade queued"
        );
    }
    Ok(Json(serde_json::to_value(&attempt).unwrap_or(json!({}))))
}

pub async fn abandon_attempt(
    State(state): State<AppState>,
    Path((id, aid)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    let store = store_for(&state, &id)?;
    store.abandon(&aid).map_err(ApiError::from)?;
    Ok(Json(json!({"ok": true})))
}

pub async fn summary(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let store = store_for(&state, &id)?;
    let today: String = crate::exam::store::now_iso().chars().take(10).collect();
    if !store.has_bank() {
        let empty = crate::exam::summary::empty_summary(&id, &today);
        return Ok(Json(
            serde_json::to_value(empty).map_err(|error| ApiError::Fs(FsError::Json(error)))?,
        ));
    }
    let syllabus = state.library().syllabus(&id).map_err(ApiError::from)?;
    let lessons = syllabus.concept_lessons_map();
    let v = store.summary_value(&lessons).map_err(ApiError::from)?;
    Ok(Json(v))
}
