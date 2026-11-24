//! Authoring endpoints that enqueue jobs: digests, icons and text polishing.
//! No provider CLI or PDF extractor runs here; execution stays unported.

use super::store;
use crate::{
    api::{
        ApiError,
        jobs::{self as job_api, Job, JobStore},
    },
    app::AppState,
    fsutil::{self, FsError},
};
use axum::{
    Json,
    extract::{Extension, Path, State, rejection::JsonRejection},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{fs, path::Path as StdPath, sync::Arc};

const SKIP_DIRS: &[&str] = &[
    "study",
    ".git",
    "node_modules",
    "target",
    "_build",
    "deps",
    ".venv",
    ".pvenv",
    "__pycache__",
    ".idea",
    ".vscode",
];

pub(super) fn new_job(kind: &str, course: &str, title: String, params: Map<String, Value>) -> Job {
    Job {
        id: String::new(),
        kind: kind.into(),
        course: course.into(),
        params,
        title,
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

fn role_of<'a>(rules: &'a [Value], rel: &str) -> &'a str {
    let mut best: Option<(i32, &str)> = None;
    for rule in rules {
        let Some(path) = rule.get("path").and_then(Value::as_str) else {
            continue;
        };
        let score = if path == rel {
            100_000
        } else if path.ends_with('/') && rel.starts_with(path) {
            path.len() as i32 * 10
        } else {
            continue;
        } + match rule.get("by").and_then(Value::as_str) {
            Some("learner") => 3,
            Some("ai") => 2,
            _ => 1,
        };
        if best.is_none_or(|(current, _)| score > current) {
            best = Some((
                score,
                rule.get("role").and_then(Value::as_str).unwrap_or(""),
            ));
        }
    }
    best.map(|(_, role)| role).unwrap_or("notes")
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
            if !SKIP_DIRS.contains(&name.as_str()) && fsutil::valid_name(&name) {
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
    let materials: Value =
        store::read_json(&store::safe_rel(course, "study/materials.json")?)?.unwrap_or(Value::Null);
    let rules: Vec<Value> = materials
        .get("rules")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let files = materials.get("files").and_then(Value::as_object);
    let mut rows = match files {
        Some(files) if !files.is_empty() => files
            .iter()
            .filter(|(rel, seen)| {
                rel.to_ascii_lowercase().ends_with(".pdf")
                    && seen.get("size").and_then(Value::as_i64).unwrap_or(0) > 0
            })
            .map(|(rel, seen)| {
                Ok((
                    rel.clone(),
                    seen.get("size").and_then(Value::as_i64).unwrap_or(0),
                ))
            })
            .collect::<Result<Vec<_>, ApiError>>()?,
        _ => {
            let mut pdfs = Vec::new();
            walk_pdfs(course, "", &mut pdfs)?;
            pdfs
        }
    };
    rows.retain(|(rel, _)| matches!(role_of(&rules, rel), "course" | "exercise" | "notes"));
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(rows)
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn ready(course: &StdPath, rel: &str, size: i64) -> Result<bool, ApiError> {
    let index: Value = store::read_json(&store::safe_rel(course, "study/digest/index.json")?)?
        .unwrap_or(Value::Null);
    let entry = &index["files"][rel];
    if !entry.is_object() || entry["size"].as_i64() != Some(size) {
        return Ok(false);
    }
    let pdf = store::safe_rel(course, rel)?;
    let hash = sha256_hex(&fs::read(&pdf).map_err(FsError::from)?);
    Ok(entry["sha256"].as_str() == Some(hash.as_str())
        && store::safe_rel(course, &format!("study/digest/{rel}.md"))
            .is_ok_and(|path| path.is_file()))
}

#[derive(Debug, Serialize)]
pub struct JobIds {
    jobs: Vec<String>,
}

pub async fn post_digests(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Extension(store): Extension<JobStore>,
    Extension(executor): Extension<Arc<dyn job_api::JobExecutor>>,
) -> Result<Json<JobIds>, ApiError> {
    let Some(course) = state.library().course(&id)? else {
        return Err(ApiError::NotFound("unknown course"));
    };
    if course.restricted || course.mode == "sources" {
        return Ok(Json(JobIds { jobs: Vec::new() }));
    }
    let root_display = state.library_root_display();
    let root = StdPath::new(&root_display);
    let dir = fsutil::safe_join(root, &id)?;
    let mut jobs = Vec::new();
    for (file, size) in digestable(&dir)? {
        if ready(&dir, &file, size)? {
            continue;
        }
        if let Some(active) = store.find_active_digest(&id, &file) {
            jobs.push(active.id);
            continue;
        }
        let mut params = Map::new();
        params.insert("file".into(), Value::String(file.clone()));
        let job = executor.enqueue(new_job(
            "materials.digest",
            &id,
            format!("Preparing course file: {file}"),
            params,
        ));
        tracing::info!(job_id = %job.id, course = %id, file = %file, "materials.digest queued");
        jobs.push(job.id);
    }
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
