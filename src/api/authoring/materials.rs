//! File-role maintenance for `study/materials.json`.

use crate::{
    api::{ApiError, jobs},
    app::AppState,
    digest, fsutil,
    materials::{self, MaterialsState, Rule, is_digestable_role, is_truth, resolve, valid_role},
};
use axum::{Json, extract::Path, extract::State};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path as StdPath;

#[derive(Debug, Serialize)]
pub struct FileRow {
    path: String,
    size: i64,
    role: String,
    by: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rule: Option<String>,
    first_seen: String,
    planned: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pages: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct MaterialsOverview {
    files: Vec<FileRow>,
    unplanned: Vec<String>,
    pending: usize,
    restricted: bool,
    scanned: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct RoleBody {
    path: String,
    role: String,
}

fn digest_status(
    course: &StdPath,
    rel: &str,
    size: i64,
    rules: &[Rule],
) -> Result<Option<(String, i64)>, ApiError> {
    let lower = rel.to_ascii_lowercase();
    if !lower.ends_with(".pdf") || !is_digestable_role(resolve(rules, rel).0) {
        return Ok(None);
    }
    let index: Value = fsutil::read_json(&fsutil::safe_join(course, "study/digest/index.json")?)?
        .unwrap_or(Value::Null);
    let entry = &index["files"][rel];
    if !entry.is_object() {
        return Ok(Some(("missing".into(), 0)));
    }
    let pages = entry["pages"].as_i64().unwrap_or(0);
    let pdf = fsutil::safe_join(course, rel)?;
    let ready = entry["size"].as_i64() == Some(size)
        && pdf.is_file()
        && fsutil::sha256_file(&pdf)
            .is_ok_and(|(hash, _)| entry["sha256"].as_str() == Some(hash.as_str()))
        && fsutil::safe_join(course, &format!("study/digest/{rel}.md"))
            .is_ok_and(|path| path.is_file());
    Ok(Some((if ready { "ready" } else { "stale" }.into(), pages)))
}

fn overview(
    state: &AppState,
    id: &str,
    course: &StdPath,
    materials: &MaterialsState,
) -> Result<Json<MaterialsOverview>, ApiError> {
    let restricted = state.library().course(id)?.is_some_and(|c| c.restricted);
    let mut files = Vec::new();
    let mut unplanned = Vec::new();
    let mut pending = 0;
    for (rel, seen) in &materials.files {
        let (role, by, why, rule) = resolve(&materials.rules, rel);
        let digest = if restricted {
            None
        } else {
            digest_status(course, rel, seen.size, &materials.rules)?
        };
        if is_truth(role) && !seen.planned {
            unplanned.push(rel.clone());
        }
        if by == "auto" {
            pending += 1;
        }
        files.push(FileRow {
            path: rel.clone(),
            size: seen.size,
            role: role.to_owned(),
            by: by.to_owned(),
            why: why.map(str::to_owned),
            rule: rule.map(str::to_owned),
            first_seen: seen.first_seen.clone(),
            planned: seen.planned,
            digest: digest.as_ref().map(|(state, _)| state.clone()),
            pages: digest.map(|(_, pages)| pages),
        });
    }
    Ok(Json(MaterialsOverview {
        files,
        unplanned,
        pending,
        restricted,
        scanned: materials.scanned.clone(),
    }))
}

pub async fn put_role(
    State(state): State<AppState>,
    Path(id): Path<String>,
    payload: Result<Json<RoleBody>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<MaterialsOverview>, ApiError> {
    if !fsutil::valid_name(&id) || state.library().course(&id)?.is_none() {
        return Err(ApiError::NotFound("unknown course"));
    }
    let Json(body) = payload.map_err(|error| ApiError::BadRequest(error.body_text()))?;
    let role = body.role.trim();
    if !role.is_empty() && !valid_role(role) {
        return Err(ApiError::BadRequest(format!("unknown role \"{role}\"")));
    }
    let normalized = body.path.trim().replace('\\', "/");
    let rel = normalized.strip_prefix("./").unwrap_or(&normalized);
    if rel.is_empty() || rel.contains("..") || rel.starts_with('/') {
        return Err(ApiError::BadRequest(format!("bad path \"{rel}\"")));
    }
    fsutil::check_rel(rel)?;

    let root_display = state.library_root_display();
    let root = StdPath::new(&root_display);
    let course = fsutil::safe_join(root, &id)?;
    // Resolve the untrusted path even though only its string is stored.
    fsutil::safe_join(&course, rel)?;
    let path = fsutil::safe_join(&course, "study/materials.json")?;
    let now = jobs::now_iso();
    let materials = fsutil::with_path_lock(&path, || -> Result<MaterialsState, ApiError> {
        let mut state: MaterialsState = fsutil::read_json(&path)?.unwrap_or_default();
        state
            .rules
            .retain(|rule| !(rule.path == rel && rule.by == "learner"));
        if !role.is_empty() {
            state.rules.push(materials::Rule {
                path: rel.to_owned(),
                role: role.to_owned(),
                by: "learner".into(),
                why: None,
                at: Some(now.clone()),
            });
        }
        state.rules.sort_by(|a, b| a.path.cmp(&b.path));
        state.version = 1;
        fsutil::write_json_atomic(&path, &state)?;
        Ok(state)
    })?;
    overview(&state, &id, &course, &materials)
}

/// Local digest preparation for a queued `materials.digest` job. Callers have
/// already picked a digestable role; this guard still refuses restricted
/// courses before the PDF engine is constructed.
#[allow(dead_code)] // Wave E switches the digest job runner over to this entrypoint.
pub fn prepare_digest(
    library_root: &StdPath,
    course_id: &str,
    rel: &str,
) -> Result<digest::Entry, ApiError> {
    fsutil::valid_name(course_id)
        .then_some(())
        .ok_or_else(|| ApiError::BadRequest("invalid course id".to_owned()))?;
    fsutil::check_rel(rel)?;
    let course = fsutil::safe_join(library_root, course_id)?;
    let engine = crate::pdf::production_engine(course);
    digest::prepare_local_in_library(library_root, course_id, rel, engine.as_ref())
        .map_err(|error| ApiError::BadRequest(error.to_string()))
}
