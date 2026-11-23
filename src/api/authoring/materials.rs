//! File-role maintenance for `study/materials.json`.

use super::store;
use crate::{
    api::{ApiError, jobs},
    app::AppState,
    fsutil::{self, FsError},
};
use axum::{Json, extract::Path, extract::State};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path as StdPath};

const ROLES: &[&str] = &["course", "exercise", "notes", "work", "ignore"];

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct Seen {
    size: i64,
    #[serde(alias = "first")]
    first_seen: String,
    planned: bool,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct Rule {
    path: String,
    role: String,
    by: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct MaterialsState {
    version: i64,
    rules: Vec<Rule>,
    files: BTreeMap<String, Seen>,
    scanned: String,
}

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

fn resolve<'a>(
    rules: &'a [Rule],
    rel: &str,
) -> (&'a str, &'a str, Option<&'a str>, Option<&'a str>) {
    let mut best: Option<(i32, &Rule)> = None;
    for rule in rules {
        let score = if rule.path == rel {
            100_000
        } else if rule.path.ends_with('/') && rel.starts_with(&rule.path) {
            rule.path.len() as i32 * 10
        } else {
            continue;
        } + match rule.by.as_str() {
            "learner" => 3,
            "ai" => 2,
            _ => 1,
        };
        if best.is_none_or(|(current, _)| score > current) {
            best = Some((score, rule));
        }
    }
    if let Some((_, rule)) = best {
        return (
            &rule.role,
            &rule.by,
            rule.why.as_deref().filter(|s| !s.is_empty()),
            Some(rule.path.as_str()),
        );
    }
    let lower = rel.to_ascii_lowercase();
    let role = if lower.ends_with(".pdf") || lower.ends_with(".md") {
        "notes"
    } else {
        "ignore"
    };
    (role, "auto", None, None)
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn digest_status(
    course: &StdPath,
    rel: &str,
    size: i64,
    rules: &[Rule],
) -> Result<Option<(String, i64)>, ApiError> {
    let lower = rel.to_ascii_lowercase();
    if !lower.ends_with(".pdf") || !matches!(resolve(rules, rel).0, "course" | "exercise" | "notes")
    {
        return Ok(None);
    }
    let index: Value = store::read_json(&store::safe_rel(course, "study/digest/index.json")?)?
        .unwrap_or(Value::Null);
    let entry = &index["files"][rel];
    if !entry.is_object() {
        return Ok(Some(("missing".into(), 0)));
    }
    let pages = entry["pages"].as_i64().unwrap_or(0);
    let pdf = store::safe_rel(course, rel)?;
    let ready = entry["size"].as_i64() == Some(size)
        && pdf.is_file()
        && entry["sha256"].as_str()
            == Some(sha256_hex(&fs::read(&pdf).map_err(FsError::from)?).as_str())
        && store::safe_rel(course, &format!("study/digest/{rel}.md"))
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
        if matches!(role, "course" | "exercise") && !seen.planned {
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
    if !role.is_empty() && !ROLES.contains(&role) {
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
    store::safe_rel(&course, rel)?;
    let path = store::safe_rel(&course, "study/materials.json")?;
    let now = jobs::now_iso();
    let materials = store::with_lock(&path, || {
        let mut state: MaterialsState = store::read_json(&path)?.unwrap_or_default();
        state
            .rules
            .retain(|rule| !(rule.path == rel && rule.by == "learner"));
        if !role.is_empty() {
            state.rules.push(Rule {
                path: rel.to_owned(),
                role: role.to_owned(),
                by: "learner".into(),
                why: None,
                at: Some(now.clone()),
            });
        }
        state.rules.sort_by(|a, b| a.path.cmp(&b.path));
        state.version = 1;
        store::write_json(&path, &state)?;
        Ok(state)
    })?;
    overview(&state, &id, &course, &materials)
}
