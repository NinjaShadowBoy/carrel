//! Read-only course content endpoints: materials, digests, files, glossary,
//! resources, records and reference sheets.

use super::{store, support};
use crate::{
    api::ApiError,
    app::AppState,
    fsutil::{self, FsError},
};
use axum::{
    Json,
    extract::{Path, Query, State},
    response::IntoResponse,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path as StdPath,
};

const SKIP_DIRS: &[&str] = &[
    "study",
    ".git",
    "node_modules",
    "target",
    "_build",
    "deps",
    ".venv",
    "venv",
    "__pycache__",
];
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

#[derive(Debug, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct Seen {
    size: i64,
    first_seen: String,
    planned: bool,
}

#[derive(Debug, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct Rule {
    path: String,
    role: String,
    by: String,
    why: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct MaterialsState {
    version: i64,
    files: BTreeMap<String, Seen>,
    rules: Vec<Rule>,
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
pub struct FilesOverview {
    files: Vec<FileRow>,
    unplanned: Vec<String>,
    pending: usize,
    restricted: bool,
    scanned: String,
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
pub struct RefSheet {
    slug: String,
    title: String,
    langs: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct ReferenceDoc {
    slug: String,
    lang: String,
    markdown: String,
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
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
        if name.starts_with('.') || (is_dir && SKIP_DIRS.contains(&name.as_str())) {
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
    Ok(support::read_json(&course.join("study").join("materials.json"))?.unwrap_or_default())
}

fn match_rule<'a>(rules: &'a [Rule], rel: &str) -> Option<&'a Rule> {
    let mut best: Option<(i32, &'a Rule)> = None;
    for rule in rules {
        let score = if rule.path == rel {
            100_000
        } else if rule.path.ends_with('/') && rel.starts_with(&rule.path) {
            rule.path.len() as i32 * 10
        } else {
            continue;
        };
        let score = score
            + match rule.by.as_str() {
                "learner" => 3,
                "ai" => 2,
                _ => 1,
            };
        if best.is_none_or(|(current, _)| score > current) {
            best = Some((score, rule));
        }
    }
    best.map(|(_, rule)| rule)
}

/// Token-boundary hint match, mirroring Go's `(^|[/_. -])hint([/_. -]|\d|$)`.
fn has_hint(text: &str, hints: &[&str]) -> bool {
    hints.iter().any(|hint| {
        text.match_indices(hint).any(|(start, _)| {
            let bytes = text.as_bytes();
            let before = start == 0 || matches!(bytes[start - 1], b'/' | b'_' | b'.' | b' ' | b'-');
            let end = start + hint.len();
            let after = end == bytes.len()
                || matches!(bytes[end], b'/' | b'_' | b'.' | b' ' | b'-' | b'0'..=b'9');
            before && after
        })
    })
}

fn guess_role(rel: &str) -> &'static str {
    const NOTES: &[&str] = &[
        "notes",
        "note",
        "perso",
        "resume",
        "résumé",
        "summary",
        "fiche",
        "revision",
        "révision",
        "cr",
    ];
    const WORK: &[&str] = &[
        "report", "rapport", "rendu", "answers", "reponses", "my", "mon", "ma", "mes",
    ];
    const EXERCISE: &[&str] = &[
        "td",
        "tp",
        "lab",
        "labs",
        "exo",
        "exos",
        "exercice",
        "exercices",
        "exercise",
        "exercises",
        "sujet",
        "sujets",
        "enonce",
        "énoncé",
        "annales",
        "exam",
        "examen",
        "partiel",
        "ds",
        "devoir",
        "homework",
        "corrige",
        "corrigé",
        "correction",
        "solution",
        "quiz",
        "projet",
        "project",
    ];
    const COURSE: &[&str] = &[
        "cours", "course", "courses", "lecture", "lectures", "slide", "slides", "chap", "chapitre",
        "chapter", "poly", "amphi", "cm", "lesson", "module",
    ];
    let lower = rel.to_ascii_lowercase();
    let (dir, name) = lower.rsplit_once('/').unwrap_or(("", lower.as_str()));
    let ext = name.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
    let doc = matches!(
        ext,
        "pdf" | "ppt" | "pptx" | "odp" | "key" | "docx" | "doc" | "odt" | "epub" | "djvu"
    );
    let text = matches!(
        ext,
        "md" | "txt" | "rtf" | "org" | "adoc" | "rst" | "html" | "htm" | "tex"
    );
    if has_hint(name, NOTES) || has_hint(dir, NOTES) {
        return "notes";
    }
    if has_hint(name, WORK) || has_hint(dir, WORK) {
        return "work";
    }
    if has_hint(name, EXERCISE) || name.starts_with("readme") || name.starts_with("makefile") {
        return "exercise";
    }
    if has_hint(name, COURSE) {
        return "course";
    }
    if doc {
        return if has_hint(dir, EXERCISE) {
            "exercise"
        } else {
            "course"
        };
    }
    if text {
        return if has_hint(dir, EXERCISE) {
            "work"
        } else {
            "notes"
        };
    }
    "ignore"
}

fn resolve<'a>(rules: &'a [Rule], rel: &str) -> (&'a str, &'a str, &'a str, &'a str) {
    if let Some(rule) = match_rule(rules, rel) {
        return (&rule.role, &rule.by, &rule.why, &rule.path);
    }
    (guess_role(rel), "auto", "", "")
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
                why: (!why.is_empty()).then(|| why.to_owned()),
                rule: (!rule.is_empty()).then(|| rule.to_owned()),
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
            if !SKIP_DIRS.contains(&name.as_str()) {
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
            if !SKIP_DIRS.contains(&name.as_str()) {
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
fn rescan_materials(course: &StdPath, course_id: &str) -> Result<(), ApiError> {
    let path = fsutil::safe_join(course, "study/materials.json")?;
    store::with_lock(&path, || {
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
                Some(rule) => matches!(rule.role.as_str(), "course" | "exercise"),
                None => matches!(guess_role(rel), "course" | "exercise"),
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
        if added + changed + removed > 0 {
            // An unchanged scan is a no-op, so the existing `scanned` value stays put.
            state.version = 1;
            state.scanned = now;
            store::write_json(&path, &state)?;
            tracing::info!(course = %course_id, added, changed, removed, "course materials rescanned");
        }
        Ok(())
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
                    && matches!(row.role.as_str(), "course" | "exercise" | "notes")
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
                let hash = sha256_hex(&fs::read(&pdf).map_err(FsError::from)?);
                if entry["sha256"].as_str() == Some(hash.as_str())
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

pub async fn files(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<FilesOverview>, ApiError> {
    let course = support::course_dir(&state, &id)?;
    let is_restricted = restricted(&state, &id)?;
    rescan_materials(&course, &id)?;
    let materials = load_materials(&course)?;
    let mut rows = file_rows(&materials);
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
    let pending = rows.iter().filter(|row| row.by == "auto").count();
    Ok(Json(FilesOverview {
        files: rows,
        unplanned,
        pending,
        restricted: is_restricted,
        scanned: materials.scanned,
    }))
}

pub async fn glossary(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let course = support::course_dir(&state, &id)?;
    let path = course.join("study/glossary.json");
    if !path.is_file() {
        return Ok(Json(json!({"terms": []})));
    }
    let bytes = fs::read(&path).map_err(FsError::from)?;
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| ApiError::from(FsError::Invalid("glossary.json is not valid JSON".into())))?;
    Ok(Json(value))
}

pub async fn resources(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let course = support::course_dir(&state, &id)?;
    let markdown = support::read_text(&course.join("study/resources.md"));
    Ok(Json(json!({ "markdown": markdown })))
}

fn heading(md: &str) -> String {
    md.lines()
        .find_map(|line| line.trim().strip_prefix("# "))
        .unwrap_or("")
        .trim()
        .to_owned()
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
                let title = heading(&markdown);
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
    let dir = course.join("study/reference");
    let mut sheets: BTreeMap<String, RefSheet> = BTreeMap::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries {
            let entry = entry.map_err(FsError::from)?;
            if !entry.file_type().map_err(FsError::from)?.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some((slug, lang)) = name.strip_suffix(".md").and_then(|stem| {
                let (slug, lang) = stem.rsplit_once('.')?;
                (lang == "fr" || lang == "en").then_some((slug, lang))
            }) else {
                continue;
            };
            let title = heading(&support::read_text(&entry.path()));
            let sheet = sheets.entry(slug.to_owned()).or_insert_with(|| RefSheet {
                slug: slug.to_owned(),
                title: slug.to_owned(),
                langs: Vec::new(),
            });
            sheet.langs.push(lang.to_owned());
            if !title.is_empty() && (sheet.title == slug || lang == primary) {
                sheet.title = title;
            }
        }
    }
    let mut out: Vec<RefSheet> = sheets.into_values().collect();
    for sheet in &mut out {
        sheet.langs.sort();
    }
    Ok(Json(out))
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
