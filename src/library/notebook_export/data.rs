//! Loads and summarises the course data that the export writes out.

use super::NotebookExportError;
use super::text::format_bilingual_text;
use crate::fsutil;
use crate::materials::{self, MaterialsState};
use crate::model::Syllabus;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

pub(super) struct MaterialRow {
    pub(super) path: String,
    pub(super) role: String,
    pub(super) by: String,
    pub(super) size: i64,
    pub(super) planned: bool,
    pub(super) digest_status: String,
    pub(super) digest_pages: Option<i64>,
    pub(super) digest_rel: Option<String>,
}

pub(super) struct FsrsRow {
    pub(super) id: String,
    pub(super) box_index: i64,
    pub(super) reps: u32,
    pub(super) stability: f64,
    pub(super) difficulty: f64,
    pub(super) lapses: i64,
    pub(super) seen: i64,
    pub(super) confident_error: bool,
    pub(super) last_r: Option<f64>,
    pub(super) due: String,
    pub(super) is_due: bool,
}

pub(super) struct FsrsSummary {
    pub(super) rows: Vec<FsrsRow>,
    pub(super) due_count: usize,
    pub(super) weak_count: usize,
}

pub(super) fn read_json_opt(path: &Path) -> Option<Value> {
    match fsutil::read_json::<Value>(path) {
        Ok(Some(v)) => Some(v),
        Ok(None) => None,
        Err(err) => {
            tracing::warn!(path = %path.display(), error = %err, "skipping unreadable JSON during notebook export");
            None
        }
    }
}

pub(super) fn trust_tier_label(role: &str) -> &'static str {
    match role {
        "course" | "exercise" => "TIER 1 — SOURCE OF TRUTH",
        "notes" => "TIER 2 — HINTS ONLY",
        "work" => "TIER 3 — LEARNER WORK (NOT SOURCE OF TRUTH)",
        "ignore" => "IGNORED",
        _ => "UNCLASSIFIED",
    }
}

pub(super) fn build_material_rows(
    materials: &MaterialsState,
    study_dir: &Path,
    digest_index: Option<&Value>,
) -> Vec<MaterialRow> {
    let mut rows = Vec::with_capacity(materials.files.len());
    for (rel, seen) in &materials.files {
        let (role, by, _, _) = materials::resolve(&materials.rules, rel);
        let is_pdf = rel.to_ascii_lowercase().ends_with(".pdf");
        let (digest_status, digest_pages, digest_rel) =
            if is_pdf && materials::is_digestable_role(role) {
                let rel_digest = format!("digest/{rel}.md");
                let exists = fsutil::safe_join(study_dir, &rel_digest).is_ok_and(|p| p.is_file());
                let entry = digest_index.and_then(|idx| idx.get(rel));
                let pages = entry.and_then(|e| e.get("pages")).and_then(Value::as_i64);
                let pending = entry
                    .and_then(|e| e.get("figures_pending"))
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len);
                let status = if exists {
                    if pending > 0 {
                        format!("ready ({pending} fig. pending)")
                    } else {
                        "ready".to_owned()
                    }
                } else {
                    "missing/pending".to_owned()
                };
                (status, pages, exists.then_some(rel_digest))
            } else if is_pdf {
                ("skipped (role)".to_owned(), None, None)
            } else {
                ("n/a".to_owned(), None, None)
            };
        rows.push(MaterialRow {
            path: rel.clone(),
            role: role.to_owned(),
            by: by.to_owned(),
            size: seen.size,
            planned: seen.planned,
            digest_status,
            digest_pages,
            digest_rel,
        });
    }
    rows
}

pub(super) fn count_lesson_statuses(syllabus: &Syllabus) -> (usize, usize, usize, usize) {
    let mut done = 0;
    let mut reading = 0;
    let mut ready = 0;
    let mut planned = 0;
    for module in &syllabus.modules {
        for lesson in &module.lessons {
            match lesson.status.as_str() {
                "done" => done += 1,
                "reading" => reading += 1,
                "ready" => ready += 1,
                _ => planned += 1,
            }
        }
    }
    (done, reading, ready, planned)
}

pub(super) fn collect_lesson_order(syllabus: &Syllabus, study_dir: &Path) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for module in &syllabus.modules {
        for lesson in &module.lessons {
            if fsutil::valid_name(&lesson.id) && seen.insert(lesson.id.clone()) {
                out.push(lesson.id.clone());
            }
        }
    }
    let lessons_dir = study_dir.join("lessons");
    if let Ok(entries) = fs::read_dir(lessons_dir) {
        let mut extras: Vec<String> = entries
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| {
                fsutil::valid_name(name) && !name.starts_with('.') && !seen.contains(name)
            })
            .collect();
        extras.sort();
        out.extend(extras);
    }
    out
}

pub(super) fn load_lesson_progress_map(
    study_dir: &Path,
    lesson_ids: &[String],
) -> BTreeMap<String, Value> {
    let mut map = BTreeMap::new();
    for lid in lesson_ids {
        let Ok(path) = fsutil::safe_join(study_dir, &format!("lessons/{lid}/progress.json")) else {
            continue;
        };
        if let Some(val) = read_json_opt(&path) {
            map.insert(lid.clone(), val);
        }
    }
    map
}

pub(super) fn extract_concept_titles(
    bank: Option<&Value>,
    primary: &str,
) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Some(concepts) = bank
        .and_then(|b| b.get("concepts"))
        .and_then(Value::as_array)
    else {
        return map;
    };
    for concept in concepts {
        let Some(id) = concept.get("id").and_then(Value::as_str) else {
            continue;
        };
        let title = concept
            .get("title")
            .map(|t| format_bilingual_text(t, primary))
            .unwrap_or_else(|| id.to_owned());
        map.insert(id.to_owned(), title);
    }
    map
}

pub(super) fn summarize_fsrs(progress: Option<&Value>, today: &str) -> FsrsSummary {
    let mut rows = Vec::new();
    let Some(concepts) = progress
        .and_then(|p| p.get("concepts"))
        .and_then(Value::as_object)
    else {
        return FsrsSummary {
            rows,
            due_count: 0,
            weak_count: 0,
        };
    };
    for (id, val) in concepts {
        let box_index = val.get("box").and_then(Value::as_i64).unwrap_or(0);
        let reps = val.get("reps").and_then(Value::as_u64).unwrap_or(0) as u32;
        let stability = val.get("stability").and_then(Value::as_f64).unwrap_or(0.0);
        let difficulty = val.get("difficulty").and_then(Value::as_f64).unwrap_or(0.0);
        let lapses = val.get("lapses").and_then(Value::as_i64).unwrap_or(0);
        let seen = val.get("seen").and_then(Value::as_i64).unwrap_or(0);
        let confident_error = val
            .get("confident_error")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let due = val
            .get("due")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let last_r = val
            .get("history")
            .and_then(Value::as_array)
            .and_then(|h| h.last())
            .and_then(|entry| entry.get("r"))
            .and_then(Value::as_f64);
        let is_due = !due.is_empty() && due.chars().take(10).collect::<String>().as_str() <= today;
        rows.push(FsrsRow {
            id: id.clone(),
            box_index,
            reps,
            stability,
            difficulty,
            lapses,
            seen,
            confident_error,
            last_r,
            due,
            is_due,
        });
    }
    rows.sort_by(|a, b| {
        b.confident_error
            .cmp(&a.confident_error)
            .then_with(|| b.is_due.cmp(&a.is_due))
            .then_with(|| b.lapses.cmp(&a.lapses))
            .then_with(|| a.id.cmp(&b.id))
    });
    let due_count = rows.iter().filter(|r| r.is_due).count();
    let weak_count = rows
        .iter()
        .filter(|r| r.confident_error || r.lapses > 0 || r.last_r.is_some_and(|r| r < 0.7))
        .count();
    FsrsSummary {
        rows,
        due_count,
        weak_count,
    }
}

/// Load attempts from `study/exam/attempts/*.json`, strictly separating `in_progress`
/// (counted only, never returned) from finished attempts.
pub(super) fn load_attempts_safe(
    study_dir: &Path,
) -> Result<(Vec<Value>, usize), NotebookExportError> {
    let dir = fsutil::safe_join(study_dir, "exam/attempts")?;
    let Ok(entries) = fs::read_dir(&dir) else {
        return Ok((Vec::new(), 0));
    };
    let mut finished = Vec::new();
    let mut in_progress = 0usize;
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".json") && !n.starts_with('.'))
        .collect();
    names.sort();
    for name in names {
        let Ok(path) = fsutil::safe_join(&dir, &name) else {
            continue;
        };
        let Some(val) = read_json_opt(&path) else {
            continue;
        };
        let status = val.get("status").and_then(Value::as_str).unwrap_or("");
        if status == "in_progress" {
            in_progress += 1;
            continue;
        }
        finished.push(val);
    }
    finished.sort_by(|a, b| {
        let ca = a.get("created").and_then(Value::as_str).unwrap_or("");
        let cb = b.get("created").and_then(Value::as_str).unwrap_or("");
        cb.cmp(ca)
    });
    Ok((finished, in_progress))
}
