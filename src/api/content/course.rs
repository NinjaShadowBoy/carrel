//! Read-only course content endpoints: materials, digests, files, glossary,
//! resources, records and reference sheets.

use super::support;
use crate::{
    api::{
        ApiError,
        authoring_routes::jobs as authoring_jobs,
        jobs::{JobExecutor, JobStore},
    },
    app::{AppState, MaterialPlan, MaterialStatus},
    config::Config,
    fsutil::{self, FsError},
    library::{first_heading, reference_sheets},
    materials::{self, MaterialsState, Seen, is_digestable_role, is_truth, match_rule, resolve},
    model::RefSheet,
    search as course_search,
};
use axum::{
    Json,
    extract::{Extension, Path, Query, State},
    response::IntoResponse,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path as StdPath,
    sync::Arc,
};

const MAX_PDFS: usize = 200;
const MAX_SCAN_FILES: usize = 5_000;

#[derive(Debug, Deserialize)]
pub struct MaterialsQuery {
    #[serde(default)]
    path: String,
}

#[derive(Debug, Deserialize)]
pub struct LangQuery {
    #[serde(default)]
    lang: String,
}

#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    k: usize,
    #[serde(default)]
    lessons: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct SearchHit {
    file: String,
    page: Option<i32>,
    title: Option<String>,
    snippet: String,
    score: f64,
}

#[derive(Debug, Serialize)]
pub struct SearchResponse {
    hits: Vec<SearchHit>,
}

#[derive(Debug, Serialize)]
pub struct MaterialEntry {
    name: String,
    dir: bool,
    size: u64,
    ext: String,
}

#[derive(Debug, Serialize)]
pub struct MaterialsListing {
    path: String,
    entries: Vec<MaterialEntry>,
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
pub struct FilesOverview {
    files: Vec<FileRow>,
    unplanned: Vec<String>,
    pending: usize,
    restricted: bool,
    scanned: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    missing_files: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct DigestFile {
    path: String,
    pages: i64,
    size: i64,
    state: &'static str,
    digest: String,
}

#[derive(Debug, Serialize)]
pub struct Record {
    id: String,
    title: String,
    date: String,
    markdown: String,
}

#[derive(Debug, Serialize)]
pub struct ReferenceDoc {
    slug: String,
    lang: String,
    markdown: String,
}

fn restricted(state: &AppState, id: &str) -> Result<bool, ApiError> {
    Ok(state
        .library()
        .course(id)?
        .is_some_and(|course| course.restricted))
}

pub async fn materials(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<MaterialsQuery>,
) -> Result<Json<MaterialsListing>, ApiError> {
    let course = support::course_dir(&state, &id)?;
    let dir = fsutil::safe_join(&course, &q.path)?;
    if !dir.is_dir() {
        return Err(ApiError::BadRequest("folder not found".into()));
    }
    let mut entries = Vec::new();
    for entry in fs::read_dir(&dir).map_err(FsError::from)? {
        let entry = entry.map_err(FsError::from)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_dir = entry.file_type().map_err(FsError::from)?.is_dir();
        if name.starts_with('.') || (is_dir && materials::skip_dir(&name)) {
            continue;
        }
        let meta = entry.metadata().map_err(FsError::from)?;
        let ext = StdPath::new(&name)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        entries.push(MaterialEntry {
            name,
            dir: is_dir,
            size: meta.len(),
            ext,
        });
    }
    entries.sort_by(|a, b| {
        a.dir.cmp(&b.dir).reverse().then_with(|| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        })
    });
    Ok(Json(MaterialsListing {
        path: q.path,
        entries,
    }))
}

pub(crate) fn load_materials(course: &StdPath) -> Result<MaterialsState, ApiError> {
    Ok(materials::load(course)?)
}

pub(crate) fn file_rows(state: &MaterialsState) -> Vec<FileRow> {
    state
        .files
        .iter()
        .map(|(rel, seen)| {
            let (role, by, why, rule) = resolve(&state.rules, rel);
            FileRow {
                path: rel.clone(),
                size: seen.size,
                role: role.to_owned(),
                by: by.to_owned(),
                why: why.map(str::to_owned),
                rule: rule.map(str::to_owned),
                first_seen: seen.first_seen.clone(),
                planned: seen.planned,
                digest: None,
                pages: None,
            }
        })
        .collect()
}

fn walk_pdfs(dir: &StdPath, rel: &str, out: &mut Vec<String>) -> Result<(), ApiError> {
    for entry in fs::read_dir(dir).map_err(FsError::from)? {
        if out.len() >= MAX_PDFS {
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
            if !materials::skip_dir(&name) {
                let child_rel = if rel.is_empty() {
                    name
                } else {
                    format!("{rel}/{name}")
                };
                walk_pdfs(&child, &child_rel, out)?;
            }
        } else if kind.is_file() && name.to_ascii_lowercase().ends_with(".pdf") {
            out.push(if rel.is_empty() {
                name
            } else {
                format!("{rel}/{name}")
            });
        }
    }
    Ok(())
}

/// File discovery for the materials rescan. Only file metadata is touched:
/// restricted courses never have their PDF bytes read here.
fn walk_scan_files(
    dir: &StdPath,
    rel: &str,
    out: &mut BTreeMap<String, u64>,
) -> Result<(), ApiError> {
    for entry in fs::read_dir(dir).map_err(FsError::from)? {
        if out.len() >= MAX_SCAN_FILES {
            break;
        }
        let entry = entry.map_err(FsError::from)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.starts_with("~$") {
            continue;
        }
        let Ok(child) = fsutil::safe_join(dir, &name) else {
            continue;
        };
        let child_rel = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        let kind = entry.file_type().map_err(FsError::from)?;
        if kind.is_dir() {
            if !materials::skip_dir(&name) {
                walk_scan_files(&child, &child_rel, out)?;
            }
        } else if kind.is_file() {
            out.insert(child_rel, entry.metadata().map_err(FsError::from)?.len());
        }
    }
    Ok(())
}

/// Mirrors Go's `materials.Scan` file-discovery step: pick up newly arrived
/// course/exercise material, refresh sizes and drop missing files under the
/// materials lock. No PDF extraction or classification job runs offline.
fn rescan_materials(course: &StdPath, course_id: &str) -> Result<bool, ApiError> {
    let path = fsutil::safe_join(course, "study/materials.json")?;
    fsutil::with_path_lock(&path, || -> Result<bool, ApiError> {
        let mut state: MaterialsState = support::read_json(&path)?.unwrap_or_default();
        let first = state.scanned.is_empty();
        let has_syllabus = support::read_json::<Value>(&course.join("study/syllabus.json"))?
            .and_then(|doc| {
                doc.get("modules")
                    .and_then(Value::as_array)
                    .filter(|m| !m.is_empty())
                    .map(|_| ())
            })
            .is_some();
        let mut found = BTreeMap::new();
        walk_scan_files(course, "", &mut found)?;
        let now = support::now_utc();
        let mut added = 0usize;
        let mut changed = 0usize;
        for (rel, size) in &found {
            let size = *size as i64;
            let is_material = match match_rule(&state.rules, rel) {
                Some(rule) => is_truth(&rule.role),
                None => is_truth(materials::guess_role(rel)),
            };
            match state.files.get_mut(rel) {
                Some(seen) if seen.size != size => {
                    seen.size = size;
                    changed += 1;
                }
                Some(_) => {}
                None if is_material => {
                    state.files.insert(
                        rel.clone(),
                        Seen {
                            size,
                            first_seen: now.clone(),
                            planned: first && has_syllabus,
                        },
                    );
                    added += 1;
                }
                None => {}
            }
        }
        let before = state.files.len();
        state.files.retain(|rel, _| found.contains_key(rel));
        let removed = before - state.files.len();
        let dirty = added + changed + removed > 0;
        if dirty {
            // An unchanged scan is a no-op, so the existing `scanned` value stays put.
            state.version = 1;
            state.scanned = now;
            fsutil::write_json_atomic(&path, &state)?;
            tracing::info!(course = %course_id, added, changed, removed, "course materials rescanned");
        }
        Ok(dirty)
    })
}

fn digest_rows(
    course: &StdPath,
    materials: &MaterialsState,
) -> Result<Vec<(String, i64)>, ApiError> {
    let mut rows: Vec<(String, i64)> = if materials.files.is_empty() {
        let mut pdfs = Vec::new();
        walk_pdfs(course, "", &mut pdfs)?;
        pdfs.sort();
        let mut out = Vec::new();
        for rel in pdfs {
            // Go's `digestable()` filters by resolved role even before a scan.
            let (role, _, _, _) = resolve(&materials.rules, &rel);
            if !is_digestable_role(role) {
                continue;
            }
            let path = fsutil::safe_join(course, &rel)?;
            out.push((rel, path.metadata().map_err(FsError::from)?.len() as i64));
        }
        out
    } else {
        file_rows(materials)
            .into_iter()
            .filter(|row| {
                row.size > 0
                    && row.path.to_ascii_lowercase().ends_with(".pdf")
                    && is_digestable_role(&row.role)
            })
            .filter_map(|row| {
                fsutil::safe_join(course, &row.path)
                    .ok()
                    .map(|_| (row.path, row.size))
            })
            .collect()
    };
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(rows)
}

fn digest_statuses(
    course: &StdPath,
    materials: &MaterialsState,
) -> Result<Vec<DigestFile>, ApiError> {
    let index: Value = support::read_json(&course.join("study/digest/index.json"))?
        .unwrap_or_else(|| json!({"files": {}}));
    let mut out = Vec::new();
    for (rel, size) in digest_rows(course, materials)? {
        let digest = format!("digest/{rel}.md");
        let entry = &index["files"][rel.as_str()];
        let pages = entry["pages"].as_i64().unwrap_or(0);
        let pdf = fsutil::safe_join(course, &rel)?;
        let mut state = "missing";
        if entry.is_object() {
            state = "stale";
            if entry["size"].as_i64() == Some(size) && pdf.is_file() {
                // Go requires size AND SHA-256 AND the digest file before "ready".
                if fsutil::sha256_file(&pdf)
                    .is_ok_and(|(hash, _)| entry["sha256"].as_str() == Some(hash.as_str()))
                    && fsutil::safe_join(&course.join("study"), &digest).is_ok_and(|p| p.is_file())
                {
                    state = "ready";
                }
            }
        }
        out.push(DigestFile {
            path: rel,
            pages,
            size,
            state,
            digest,
        });
    }
    Ok(out)
}

pub async fn digests(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<DigestFile>>, ApiError> {
    let course = support::course_dir(&state, &id)?;
    if restricted(&state, &id)? {
        return Ok(Json(Vec::new()));
    }
    Ok(Json(digest_statuses(&course, &load_materials(&course)?)?))
}

#[allow(clippy::too_many_arguments)]
fn prepare_scanned_course(
    state: &AppState,
    store: &JobStore,
    executor: &dyn JobExecutor,
    id: &str,
    course: &StdPath,
    is_restricted: bool,
    materials: &MaterialsState,
    rows: &[FileRow],
) -> Result<(), ApiError> {
    let pending = rows.iter().filter(|row| row.by == "auto").count();
    let sources = state
        .library()
        .course(id)?
        .is_some_and(|course| course.mode == "sources");
    let manual = Config::load()
        .settings
        .get("manual_materials")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let status = MaterialStatus {
        course: id.to_owned(),
        restricted: is_restricted,
        sources,
        manual,
        pending,
        digest_files: digest_rows(course, materials)?,
    };
    match state.material_preparer().plan(&status) {
        MaterialPlan::Skip => {}
        MaterialPlan::Classify => {
            authoring_jobs::ensure_classify(id, store, executor);
        }
        MaterialPlan::Digests(files) => {
            authoring_jobs::ensure_digests(course, id, files, true, store, executor)?;
        }
    }
    Ok(())
}

/// Rescan all courses in the active library and enqueue auto-digests (Go `StartWatcher` tick).
pub fn scan_library_once(
    state: &AppState,
    store: &JobStore,
    executor: &dyn JobExecutor,
    events: &crate::api::event_hub::EventHub,
) {
    if !state.has_library() {
        return;
    }
    let Ok(courses) = state.library().courses() else {
        return;
    };
    for course_meta in courses {
        let Ok(course) = support::course_dir(state, &course_meta.id) else {
            continue;
        };
        let Ok(dirty) = rescan_materials(&course, &course_meta.id) else {
            continue;
        };
        if dirty {
            events.publish(json!({
                "type": "changed",
                "course": course_meta.id,
                "what": "materials",
            }));
        }
        let Ok(materials) = load_materials(&course) else {
            continue;
        };
        let rows = file_rows(&materials);
        let _ = prepare_scanned_course(
            state,
            store,
            executor,
            &course_meta.id,
            &course,
            course_meta.restricted,
            &materials,
            &rows,
        );
    }
}

pub async fn files(
    State(state): State<AppState>,
    Extension(store): Extension<JobStore>,
    Extension(executor): Extension<Arc<dyn JobExecutor>>,
    Path(id): Path<String>,
) -> Result<Json<FilesOverview>, ApiError> {
    let course = support::course_dir(&state, &id)?;
    let is_restricted = restricted(&state, &id)?;
    let _ = rescan_materials(&course, &id)?;
    let materials = load_materials(&course)?;
    let mut rows = file_rows(&materials);
    let pending = rows.iter().filter(|row| row.by == "auto").count();
    prepare_scanned_course(
        &state,
        &store,
        executor.as_ref(),
        &id,
        &course,
        is_restricted,
        &materials,
        &rows,
    )?;
    if !is_restricted {
        let statuses = digest_statuses(&course, &materials)?;
        for row in &mut rows {
            if let Some(digest) = statuses.iter().find(|d| d.path == row.path) {
                row.digest = Some(digest.state.to_owned());
                row.pages = Some(digest.pages);
            }
        }
    }
    let unplanned = rows
        .iter()
        .filter(|row| matches!(row.role.as_str(), "course" | "exercise") && !row.planned)
        .map(|row| row.path.clone())
        .collect();
    let missing_files = if is_restricted {
        Vec::new()
    } else {
        crate::api::lifecycle_routes::missing_course_files(&course)
    };
    Ok(Json(FilesOverview {
        files: rows,
        unplanned,
        pending,
        restricted: is_restricted,
        scanned: materials.scanned,
        missing_files,
    }))
}

pub async fn glossary(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let course = support::course_dir(&state, &id)?;
    let path = course.join("study/glossary.json");
    let value: Value = fsutil::read_json(&path)
        .map_err(|_| ApiError::from(FsError::Invalid("glossary.json is not valid JSON".into())))?
        .unwrap_or_else(|| json!({"terms": []}));
    Ok(Json(value))
}

pub async fn resources(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let course = support::course_dir(&state, &id)?;
    let path = course.join("study/resources.md");
    let markdown = support::read_text(&path);
    Ok(Json(json!({ "markdown": markdown })))
}

pub async fn records(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<Record>>, ApiError> {
    let course = support::course_dir(&state, &id)?;
    let dir = course.join("study/records");
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries {
            let entry = entry.map_err(FsError::from)?;
            if !entry.file_type().map_err(FsError::from)?.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".md") {
                continue;
            }
            let markdown = support::read_text(&entry.path());
            let id = name.trim_end_matches(".md").to_owned();
            let title = {
                let title = first_heading(&markdown);
                if title.is_empty() { id.clone() } else { title }
            };
            let date = markdown
                .lines()
                .find_map(|line| {
                    let value = line.trim().strip_prefix("Date: ")?;
                    let date = value.trim();
                    (date.len() >= 10 && date.as_bytes()[4] == b'-' && date.as_bytes()[7] == b'-')
                        .then(|| date[..10].to_owned())
                })
                .unwrap_or_default();
            out.push(Record {
                id,
                title,
                date,
                markdown,
            });
        }
    }
    out.sort_by(|a, b| b.id.cmp(&a.id));
    Ok(Json(out))
}

pub async fn reference_list(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<RefSheet>>, ApiError> {
    let course = support::course_dir(&state, &id)?;
    let primary = state
        .library()
        .course(&id)?
        .map(|c| c.primary_language)
        .unwrap_or_default();
    Ok(Json(reference_sheets(&course.join("study"), &primary)?))
}

pub async fn reference(
    State(state): State<AppState>,
    Path((id, slug)): Path<(String, String)>,
    Query(q): Query<LangQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let course = support::course_dir(&state, &id)?;
    if !fsutil::valid_name(&slug) || slug.starts_with('.') {
        return Err(ApiError::NotFound("invalid reference slug"));
    }
    let primary = state
        .library()
        .course(&id)?
        .map(|c| c.primary_language)
        .unwrap_or_default();
    let mut tried = BTreeSet::new();
    for lang in [q.lang.as_str(), primary.as_str(), "fr", "en"] {
        if lang.is_empty() || !tried.insert(lang) {
            continue;
        }
        let file = format!("{slug}.{lang}.md");
        if !fsutil::valid_name(&file) {
            return Err(ApiError::NotFound("invalid reference slug"));
        }
        let path = fsutil::safe_join(&course.join("study/reference"), &file)?;
        if path.is_file() {
            return Ok(Json(ReferenceDoc {
                slug,
                lang: lang.to_owned(),
                markdown: support::read_text(&path),
            }));
        }
    }
    Err(ApiError::NotFound("reference not found"))
}

pub async fn search(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<SearchQuery>,
) -> Result<Json<SearchResponse>, ApiError> {
    let course = support::course_dir(&state, &id)?;
    if let Some(msg) = course_search::restricted_error(&course) {
        return Err(ApiError::Forbidden(msg));
    }
    let query = q.q.trim().to_owned();
    if query.is_empty() {
        return Ok(Json(SearchResponse { hits: Vec::new() }));
    }
    let k = if q.k == 0 { 10 } else { q.k.min(50) };
    let kinds = match q.lessons {
        Some(false) => vec![course_search::KIND_PAGE],
        Some(true) | None => Vec::new(),
    };
    let opt = course_search::Options {
        k,
        kinds,
        files: Vec::new(),
    };
    let hits = tokio::task::spawn_blocking(move || course_search::search(&course, &query, &opt))
        .await
        .map_err(|e| ApiError::Fs(FsError::Invalid(format!("search task failed: {e}"))))?;
    let hits = hits
        .into_iter()
        .map(|hit| {
            let is_lesson = hit.kind == course_search::KIND_LESSON;
            SearchHit {
                file: if is_lesson { hit.lesson } else { hit.file },
                page: (!is_lesson && hit.page > 0).then_some(hit.page as i32),
                title: (!hit.heading.is_empty()).then_some(hit.heading),
                snippet: course_search::snippet(&hit.text, 240),
                score: hit.score,
            }
        })
        .collect();
    Ok(Json(SearchResponse { hits }))
}

/// `POST /courses/{id}/files` — upload user-supplied course materials (photos,
/// PDFs, notes) safely into the course root (or a safe single-segment folder),
/// never overwriting existing files, optionally setting a `materials.json` role.
pub async fn upload_files(
    State(state): State<AppState>,
    Path(id): Path<String>,
    axum::extract::Extension(hub): axum::extract::Extension<
        std::sync::Arc<crate::api::event_hub::EventHub>,
    >,
    spill: Option<axum::extract::Extension<std::sync::Arc<dyn crate::api::upload::UploadSpill>>>,
    request: axum::extract::Request,
) -> Result<Json<serde_json::Value>, ApiError> {
    use crate::api::upload::{PartData, SpillBudget, from_extension, read_part_with_budget};
    use crate::exam::types::sanitize_scan_name;
    use axum::extract::{FromRequest, Multipart};
    use axum::http::header;

    let spill = from_extension(spill);
    let content_type = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let base = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if base != "multipart/form-data" {
        return Err(ApiError::BadRequest(
            "expected multipart/form-data upload".to_owned(),
        ));
    }

    let course_dir = support::course_dir(&state, &id)?;
    let mut multipart = Multipart::from_request(request, &state)
        .await
        .map_err(|e| ApiError::BadRequest(format!("bad upload: {e}")))?;

    let mut role = String::new();
    let mut folder = String::new();
    let mut parts: Vec<(String, PartData)> = Vec::new();
    let budget = SpillBudget::new(64 << 20);
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::BadRequest(format!("bad upload: {e}")))?
    {
        let field_name = field.name().unwrap_or("").to_owned();
        match field_name.as_str() {
            "role" => {
                let text = field
                    .text()
                    .await
                    .map_err(|e| ApiError::BadRequest(format!("bad role field: {e}")))?;
                let trimmed = text.trim().to_owned();
                if !trimmed.is_empty() && !crate::materials::valid_role(&trimmed) {
                    return Err(ApiError::BadRequest(format!("invalid role: {trimmed}")));
                }
                role = trimmed;
            }
            "folder" => {
                let text = field
                    .text()
                    .await
                    .map_err(|e| ApiError::BadRequest(format!("bad folder field: {e}")))?;
                let trimmed = text.trim().trim_matches('/').to_owned();
                if !trimmed.is_empty() {
                    if !fsutil::valid_name(&trimmed)
                        || trimmed.eq_ignore_ascii_case("study")
                        || trimmed.starts_with('.')
                    {
                        return Err(ApiError::BadRequest(
                            "bad upload: unsafe folder name".to_owned(),
                        ));
                    }
                    folder = trimmed;
                }
            }
            "files[]" | "files" => {
                let Some(raw_name) = field.file_name().map(str::to_owned) else {
                    continue;
                };
                if !raw_name.is_empty() && fsutil::check_rel(&raw_name).is_err() {
                    return Err(ApiError::BadRequest(
                        "bad upload: unsafe file name".to_owned(),
                    ));
                }
                let sanitized = sanitize_scan_name(&raw_name);
                let data = read_part_with_budget(field, 64 << 20, spill.as_ref(), &budget, |e| {
                    ApiError::BadRequest(format!("bad upload: {e}"))
                })
                .await?;
                parts.push((sanitized, data));
            }
            _ => {}
        }
    }

    if parts.is_empty() {
        return Err(ApiError::BadRequest("no files attached".to_owned()));
    }

    let mut saved: Vec<serde_json::Value> = Vec::new();
    let mut saved_paths: Vec<String> = Vec::new();
    for (idx, (sanitized, data)) in parts.into_iter().enumerate() {
        let name = if sanitized.is_empty() {
            format!("upload-{}", idx + 1)
        } else {
            sanitized
        };
        if !fsutil::valid_name(&name) || name.starts_with('.') {
            return Err(ApiError::BadRequest(
                "bad upload: unsafe file name".to_owned(),
            ));
        }
        let target_dir = if folder.is_empty() {
            course_dir.clone()
        } else {
            fsutil::safe_join(&course_dir, &folder)?
        };
        std::fs::create_dir_all(&target_dir)
            .map_err(|e| ApiError::Fs(FsError::from_io(Some(&target_dir), e)))?;
        let ext = std::path::Path::new(&name)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let stem = if ext.is_empty() {
            name.as_str()
        } else {
            &name[..name.len() - ext.len() - 1]
        };
        let mut candidate = name.clone();
        let mut suffix = 2_u32;
        let dest = loop {
            let rel = if folder.is_empty() {
                candidate.clone()
            } else {
                format!("{folder}/{candidate}")
            };
            let path = fsutil::safe_join(&course_dir, &rel)?;
            match std::fs::symlink_metadata(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break (rel, path),
                Ok(_) => {
                    candidate = if ext.is_empty() {
                        format!("{stem}-{suffix}")
                    } else {
                        format!("{stem}-{suffix}.{ext}")
                    };
                    suffix += 1;
                }
                Err(e) => return Err(ApiError::Fs(FsError::from_io(Some(&path), e))),
            }
        };
        let mut reader = data.into_reader()?;
        fsutil::write_atomic_from_reader(&dest.1, &mut reader)?;
        let size = std::fs::metadata(&dest.1).map(|m| m.len()).unwrap_or(0);
        saved_paths.push(dest.0.clone());
        saved.push(serde_json::json!({ "path": dest.0, "size": size }));
    }

    if !role.is_empty() {
        let now = crate::timeutil::now_iso();
        let paths_clone = saved_paths.clone();
        let role_clone = role.clone();
        let _ = crate::materials::update_state(&course_dir, |mat| {
            for rel in &paths_clone {
                mat.rules.retain(|r| r.path != *rel);
                mat.rules.push(crate::materials::Rule {
                    path: rel.clone(),
                    role: role_clone.clone(),
                    by: "user".to_owned(),
                    why: None,
                    at: Some(now.clone()),
                });
            }
            Ok(())
        });
    }

    hub.publish(serde_json::json!({
        "type": "changed",
        "course": id,
        "what": "materials",
    }));
    Ok(Json(serde_json::json!({ "files": saved })))
}
