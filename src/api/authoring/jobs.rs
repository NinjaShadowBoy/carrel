//! Authoring endpoints that enqueue jobs: digests, icons and text polishing.
//! No provider CLI or PDF extractor runs here; execution stays unported.

use crate::{
    api::{
        ApiError,
        jobs::{self as job_api, Job, JobStore},
    },
    app::AppState,
    fsutil::{self, FsError},
    materials, timeutil,
};
use axum::{
    Json,
    extract::{Extension, Path, State, rejection::JsonRejection},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{fs, path::Path as StdPath, sync::Arc, time::UNIX_EPOCH};

pub(super) fn new_job(kind: &str, course: &str, title: String, params: Map<String, Value>) -> Job {
    Job::new(kind, course, title, params)
}

fn walk_pdfs(dir: &StdPath, rel: &str, out: &mut Vec<(String, i64)>) -> Result<(), ApiError> {
    for entry in fs::read_dir(dir).map_err(FsError::from)? {
        if out.len() >= 200 {
            break;
        }
        let entry = entry.map_err(FsError::from)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let child = fsutil::safe_join(dir, &name)?;
        let kind = entry.file_type().map_err(FsError::from)?;
        if kind.is_dir() {
            if !materials::skip_dir(&name) && fsutil::valid_name(&name) {
                let child_rel = if rel.is_empty() {
                    name
                } else {
                    format!("{rel}/{name}")
                };
                walk_pdfs(&child, &child_rel, out)?;
            }
        } else if kind.is_file() && name.to_ascii_lowercase().ends_with(".pdf") {
            let size = entry.metadata().map_err(FsError::from)?.len() as i64;
            out.push((
                if rel.is_empty() {
                    name
                } else {
                    format!("{rel}/{name}")
                },
                size,
            ));
        }
    }
    Ok(())
}

fn digestable(course: &StdPath) -> Result<Vec<(String, i64)>, ApiError> {
    let state = materials::load(course)?;
    let mut rows = if !state.files.is_empty() {
        state
            .files
            .iter()
            .filter(|(rel, seen)| rel.to_ascii_lowercase().ends_with(".pdf") && seen.size > 0)
            .map(|(rel, seen)| (rel.clone(), seen.size))
            .collect::<Vec<_>>()
    } else {
        let mut pdfs = Vec::new();
        walk_pdfs(course, "", &mut pdfs)?;
        pdfs
    };
    rows.retain(|(rel, _)| materials::is_digestable_role(materials::resolve(&state.rules, rel).0));
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(rows)
}

fn ready(course: &StdPath, rel: &str, size: i64) -> Result<bool, ApiError> {
    let index: Value = fsutil::read_json(&fsutil::safe_join(course, "study/digest/index.json")?)?
        .unwrap_or(Value::Null);
    let entry = &index["files"][rel];
    if !entry.is_object() || entry["size"].as_i64() != Some(size) {
        return Ok(false);
    }
    if entry
        .get("figures_pending")
        .and_then(Value::as_array)
        .is_some_and(|pending| !pending.is_empty())
    {
        return Ok(false);
    }
    let pdf = fsutil::safe_join(course, rel)?;
    let (hash, _) = fsutil::sha256_file(&pdf)?;
    Ok(entry["sha256"].as_str() == Some(hash.as_str())
        && fsutil::safe_join(course, &format!("study/digest/{rel}.md"))
            .is_ok_and(|path| path.is_file()))
}

#[derive(Debug, Serialize)]
pub struct JobIds {
    jobs: Vec<String>,
}

/// Go's classify job: one per course at a time, deduplicated on active jobs.
pub(crate) fn ensure_classify(
    course: &str,
    queue: &JobStore,
    executor: &dyn job_api::JobExecutor,
) -> String {
    let active = queue.find(|job| {
        job.kind == "materials.classify"
            && job.course == course
            && matches!(job.status.as_str(), "queued" | "running")
    });
    if let Some(active) = active {
        return active.id;
    }
    let job = executor.enqueue(new_job(
        "materials.classify",
        course,
        "Sorting new course files".to_owned(),
        Map::new(),
    ));
    tracing::info!(job_id = %job.id, course = %course, "materials.classify queued");
    job.id
}

/// Go's `lastDigestFailed`: the newest digest job for this file failed after
/// the file was last modified, so the watcher must not retry it every minute.
fn last_digest_failed(dir: &StdPath, queue: &JobStore, course: &str, rel: &str) -> bool {
    // Newest matching digest job first, looking past `list()`'s 100-job cap.
    let Some(job) = queue.find(|job| {
        job.kind == "materials.digest"
            && job.course == course
            && job.params.get("file").and_then(Value::as_str) == Some(rel)
    }) else {
        return false;
    };
    if job.status != "failed" {
        return false;
    }
    let Some(at) = timeutil::parse_rfc3339_secs(&job.created) else {
        return false;
    };
    let modified = fsutil::safe_join(dir, rel)
        .ok()
        .and_then(|path| path.metadata().ok())
        .and_then(|meta| meta.modified().ok())
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|elapsed| elapsed.as_secs() as i64);
    modified.is_some_and(|mtime| mtime < at)
}

/// Extracted core of `post_digests`, shared with the automatic watcher path.
/// `auto = true` suppresses a recent failure until the PDF changes.
pub(crate) fn ensure_digests(
    dir: &StdPath,
    course: &str,
    files: Vec<(String, i64)>,
    auto: bool,
    queue: &JobStore,
    executor: &dyn job_api::JobExecutor,
) -> Result<Vec<String>, ApiError> {
    let mut jobs = Vec::new();
    for (file, size) in files {
        if ready(dir, &file, size)? {
            continue;
        }
        if let Some(active) = queue.find_active_digest(course, &file) {
            jobs.push(active.id);
            continue;
        }
        if auto && last_digest_failed(dir, queue, course, &file) {
            continue;
        }
        let mut params = Map::new();
        params.insert("file".into(), Value::String(file.clone()));
        let job = executor.enqueue(new_job(
            "materials.digest",
            course,
            format!("Preparing course file: {file}"),
            params,
        ));
        tracing::info!(job_id = %job.id, course = %course, file = %file, "materials.digest queued");
        jobs.push(job.id);
    }
    Ok(jobs)
}

/// Queue `materials.digest` for every digestable, non-restricted PDF in `course_id`.
pub(crate) fn ensure_digests_for_course(
    state: &AppState,
    course_id: &str,
    queue: &JobStore,
    executor: &dyn job_api::JobExecutor,
) -> Result<Vec<String>, ApiError> {
    let Some(course) = state.library().course(course_id)? else {
        return Ok(Vec::new());
    };
    if course.restricted || course.mode == "sources" {
        return Ok(Vec::new());
    }
    let root_display = state.library_root_display();
    let root = StdPath::new(&root_display);
    let dir = fsutil::safe_join(root, course_id)?;
    ensure_digests(&dir, course_id, digestable(&dir)?, false, queue, executor)
}

pub async fn post_digests(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Extension(store): Extension<JobStore>,
    Extension(executor): Extension<Arc<dyn job_api::JobExecutor>>,
) -> Result<Json<JobIds>, ApiError> {
    if state.library().course(&id)?.is_none() {
        return Err(ApiError::NotFound("unknown course"));
    }
    let jobs = ensure_digests_for_course(&state, &id, &store, executor.as_ref())?;
    Ok(Json(JobIds { jobs }))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct IconRequest {
    title: String,
    short: String,
    prompt: String,
    course_id: String,
}

fn check_course_id(id: &str) -> Result<(), ApiError> {
    let id = id.trim();
    if !id.is_empty() && !fsutil::valid_name(id) {
        return Err(ApiError::BadRequest("invalid course_id".into()));
    }
    Ok(())
}

fn params_from(pairs: [(&str, &str); 4]) -> Map<String, Value> {
    let mut params = Map::new();
    for (key, value) in pairs {
        let value = value.trim();
        if !value.is_empty() {
            params.insert(key.into(), Value::String(value.into()));
        }
    }
    params
}

pub async fn generate_icon(
    Extension(executor): Extension<Arc<dyn job_api::JobExecutor>>,
    payload: Result<Json<IconRequest>, JsonRejection>,
) -> Result<Json<Job>, ApiError> {
    let Json(body) = payload.map_err(|error| ApiError::BadRequest(error.body_text()))?;
    check_course_id(&body.course_id)?;
    let title = body.title.trim();
    let prompt = body.prompt.trim();
    if title.is_empty() && prompt.is_empty() {
        return Err(ApiError::BadRequest(
            "provide a course title or an icon description".into(),
        ));
    }
    let subject = if title.is_empty() { prompt } else { title };
    let params = params_from([
        ("title", title),
        ("short", &body.short),
        ("prompt", prompt),
        ("course_id", &body.course_id),
    ]);
    let job = executor.enqueue(new_job(
        "icon.generate",
        body.course_id.trim(),
        format!("Generating course icon: {subject}"),
        params,
    ));
    tracing::info!(job_id = %job.id, job_type = %job.kind, "icon.generate queued");
    Ok(Json(job))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct PolishRequest {
    text: String,
    kind: String,
    lang: String,
    course_id: String,
}

pub async fn polish_text(
    Extension(executor): Extension<Arc<dyn job_api::JobExecutor>>,
    payload: Result<Json<PolishRequest>, JsonRejection>,
) -> Result<Json<Job>, ApiError> {
    let Json(body) = payload.map_err(|error| ApiError::BadRequest(error.body_text()))?;
    check_course_id(&body.course_id)?;
    let text = body.text.trim();
    if text.is_empty() {
        return Err(ApiError::BadRequest("provide text to polish".into()));
    }
    if text.chars().count() > 6000 {
        return Err(ApiError::BadRequest(
            "text must be 6000 characters or fewer".into(),
        ));
    }
    let params = params_from([
        ("text", text),
        ("kind", &body.kind),
        ("lang", &body.lang),
        ("course_id", &body.course_id),
    ]);
    let job = executor.enqueue(new_job(
        "text.polish",
        body.course_id.trim(),
        "Polishing text".into(),
        params,
    ));
    tracing::info!(job_id = %job.id, job_type = %job.kind, "text.polish queued");
    Ok(Json(job))
}
