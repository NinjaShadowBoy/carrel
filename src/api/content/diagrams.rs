//! Lesson assets, diagram variants and Tier B SVG cache.

use super::{store, support};
use crate::{
    api::ApiError,
    app::AppState,
    fsutil::{self, FsError},
};
use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;

#[derive(Debug, Deserialize)]
pub struct AssetQuery {
    #[serde(default)]
    path: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct DiagramVariant {
    id: String,
    src: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    preset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    created: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct VariantsManifest {
    active: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    updated: Option<String>,
    variants: Vec<DiagramVariant>,
}

impl Default for VariantsManifest {
    fn default() -> Self {
        Self {
            active: "original".into(),
            updated: None,
            variants: Vec::new(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ActiveBody {
    #[serde(alias = "variant")]
    active: String,
}

#[derive(Debug, Deserialize)]
pub struct CacheBody {
    #[serde(default)]
    scope: String,
    #[serde(default)]
    lesson: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    svg: String,
}

fn manifest_path(dir: &std::path::Path, name: &str) -> Result<std::path::PathBuf, ApiError> {
    if !fsutil::valid_name(name) {
        return Err(ApiError::BadRequest("invalid diagram name".into()));
    }
    Ok(fsutil::safe_join(
        dir,
        &format!("diagrams/{name}.variants.json"),
    )?)
}

fn stamp_manifest(manifest: &mut VariantsManifest) {
    let now = support::now_utc();
    manifest.updated = Some(now.clone());
    for variant in &mut manifest.variants {
        if variant.created.as_deref().unwrap_or("").is_empty() {
            variant.created = Some(now.clone());
        }
    }
}

fn read_manifest(path: &std::path::Path) -> Result<VariantsManifest, ApiError> {
    let mut manifest: VariantsManifest = support::read_json(path)?.unwrap_or_default();
    if manifest.active.is_empty() {
        manifest.active = "original".into();
    }
    Ok(manifest)
}

pub async fn asset(
    State(state): State<AppState>,
    Path((id, lid)): Path<(String, String)>,
    Query(q): Query<AssetQuery>,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let dir = support::lesson_dir(&state, &id, &lid)?;
    let path = fsutil::safe_join(&dir, &q.path)?;
    if !path.is_file() {
        return Err(ApiError::NotFound("asset not found"));
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(support::file_response(
        &name,
        fs::read(path).map_err(FsError::from)?,
    ))
}

pub async fn variants(
    State(state): State<AppState>,
    Path((id, lid, name)): Path<(String, String, String)>,
) -> Result<Json<VariantsManifest>, ApiError> {
    let dir = support::lesson_dir(&state, &id, &lid)?;
    let path = manifest_path(&dir, &name)?;
    Ok(Json(read_manifest(&path)?))
}

pub async fn put_active(
    State(state): State<AppState>,
    Path((id, lid, name)): Path<(String, String, String)>,
    Json(body): Json<ActiveBody>,
) -> Result<Json<VariantsManifest>, ApiError> {
    let dir = support::lesson_dir(&state, &id, &lid)?;
    let path = manifest_path(&dir, &name)?;
    let active = body.active.trim().to_owned();
    if active.is_empty() {
        return Err(ApiError::BadRequest("active is required".into()));
    }
    let manifest = store::with_lock(&path, || {
        let mut manifest = read_manifest(&path)?;
        let known =
            active == "original" || manifest.variants.iter().any(|variant| variant.id == active);
        if !known {
            return Err(ApiError::BadRequest(format!("unknown variant {active}")));
        }
        manifest.active = active;
        stamp_manifest(&mut manifest);
        store::write_json(&path, &manifest)?;
        Ok(manifest)
    })?;
    Ok(Json(manifest))
}

pub async fn delete_variant(
    State(state): State<AppState>,
    Path((id, lid, name, vid)): Path<(String, String, String, String)>,
) -> Result<Json<VariantsManifest>, ApiError> {
    let dir = support::lesson_dir(&state, &id, &lid)?;
    let path = manifest_path(&dir, &name)?;
    if !fsutil::valid_name(&vid) {
        return Err(ApiError::BadRequest("invalid variant name".into()));
    }
    if vid == "original" {
        return Err(ApiError::BadRequest(
            "cannot delete original diagram".into(),
        ));
    }
    let manifest = store::with_lock(&path, || {
        let mut manifest = read_manifest(&path)?;
        let Some(index) = manifest.variants.iter().position(|v| v.id == vid) else {
            return Err(ApiError::NotFound("variant not found"));
        };
        let removed = manifest.variants.remove(index);
        if manifest.active == vid {
            manifest.active = "original".into();
        }
        if fsutil::valid_name(&removed.src) {
            for ext in [
                ".d2",
                ".fig.json",
                ".svg",
                ".puml",
                ".crop.png",
                ".labels.json",
            ] {
                let file = format!("diagrams/{}{ext}", removed.src);
                if let Ok(file) = fsutil::safe_join(&dir, &file) {
                    let _ = fs::remove_file(file);
                }
            }
        }
        stamp_manifest(&mut manifest);
        store::write_json(&path, &manifest)?;
        Ok(manifest)
    })?;
    Ok(Json(manifest))
}

fn unsafe_svg(svg: &str) -> bool {
    if svg.len() > 2 * 1024 * 1024 || svg.is_empty() {
        return true;
    }
    let trimmed = svg.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("<svg") || lower.starts_with("<?xml"))
        || !lower.contains("</svg>")
        || lower.contains("<script")
        || lower.contains("javascript:")
    {
        return true;
    }
    // Equivalent of Go's \bon[a-z]+\s*= without pulling in a regex crate.
    // RE2's \b is an ASCII word boundary: the preceding byte must not be a
    // letter, digit or underscore, so `<svg/onload=` and `x="1"onclick=` match.
    let bytes = lower.as_bytes();
    for i in 0..bytes.len().saturating_sub(2) {
        if bytes[i] != b'o' || bytes[i + 1] != b'n' {
            continue;
        }
        if i > 0 {
            let prev = bytes[i - 1];
            if prev.is_ascii_alphanumeric() || prev == b'_' {
                continue;
            }
        }
        let mut j = i + 2;
        while j < bytes.len() && bytes[j].is_ascii_lowercase() {
            j += 1;
        }
        if j == i + 2 {
            continue;
        }
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if bytes.get(j) == Some(&b'=') {
            return true;
        }
    }
    false
}

fn stamp_svg(svg: &str, now: &str) -> String {
    let mut stamped = svg.to_owned();
    while let Some(start) = stamped.find("<!-- carrel:generated=")
        && let Some(end) = stamped[start..].find("-->")
    {
        stamped.replace_range(start..=start + end + 2, "");
    }
    if let Some(pos) = stamped.find("</svg>") {
        stamped.insert_str(pos, &format!("<!-- carrel:generated={now} -->\n"));
    }
    stamped
}

pub async fn put_cache(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<CacheBody>,
) -> Result<Json<Value>, ApiError> {
    let course = support::course_dir(&state, &id)?;
    if !fsutil::valid_name(&body.name) {
        return Err(ApiError::BadRequest("invalid diagram name".into()));
    }
    let target_dir = match body.scope.as_str() {
        "lesson" => {
            let lesson = support::lesson_dir(&state, &id, &body.lesson)?;
            fsutil::safe_join(&lesson, "diagrams")?
        }
        "exam" => fsutil::safe_join(&course, "study/exam/diagrams")?,
        _ => return Err(ApiError::BadRequest("scope must be lesson or exam".into())),
    };
    let spec = fsutil::safe_join(&target_dir, &format!("{}.fig.json", body.name))?;
    if !spec.is_file() {
        return Err(ApiError::NotFound("diagram spec not found"));
    }
    if unsafe_svg(&body.svg) {
        return Err(ApiError::BadRequest("unsafe or invalid svg".into()));
    }
    let svg_path = fsutil::safe_join(&target_dir, &format!("{}.svg", body.name))?;
    let svg = stamp_svg(&body.svg, &support::now_utc());
    store::with_lock(&svg_path, || store::write_bytes(&svg_path, svg.as_bytes()))?;
    Ok(Json(json!({ "ok": true })))
}
