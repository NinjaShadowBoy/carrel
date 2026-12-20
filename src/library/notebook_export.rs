//! Single-file Gemini Notebook / NotebookLM course context dump generator.
//!
//! Produces a self-contained UTF-8 Markdown document (served as `.txt` or `.md`)
//! with explicit three-tier provenance instructions so an AI notebook can tell
//! authoritative course sources apart from learner hints and learner work.
//!
//! Layering: stays inside `library` and reads exam JSON directly through an
//! explicit allowlist (no dependency on the `exam` module) so the top-level
//! module graph remains acyclic.

use crate::fsutil::{self, FsError};
use crate::library::{Library, first_heading};
use crate::materials::{self, MaterialsState};
use crate::model::{Course, Syllabus};
use crate::timeutil;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Read as _;
use std::path::Path;
use thiserror::Error;

/// Per-file text cap to prevent a single huge log/transcript from exhausting RAM.
const MAX_SINGLE_TEXT_BYTES: usize = 512 * 1024;
/// Total document soft cap; once reached, bulky raw attachments are skipped with a notice.
const MAX_TOTAL_BYTES: usize = 32 * 1024 * 1024;
/// Maximum raw non-PDF text attachments embedded per non-digest role bucket.
const MAX_NOTES_TEXT_FILES: usize = 40;
const MAX_WORK_TEXT_FILES: usize = 40;
const MAX_SOURCE_TEXT_FILES: usize = 40;
/// Cap code/test/answer snippets inside JSON fields.
const MAX_FIELD_CHARS: usize = 16_000;

/// Supported output formats for the context dump.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Txt,
    Md,
}

impl ExportFormat {
    pub fn parse(raw: Option<&str>) -> Result<Self, NotebookExportError> {
        match raw.map(str::trim).filter(|s| !s.is_empty()) {
            None => Ok(Self::Txt),
            Some(s) if s.eq_ignore_ascii_case("txt") || s.eq_ignore_ascii_case("text") => {
                Ok(Self::Txt)
            }
            Some(s) if s.eq_ignore_ascii_case("md") || s.eq_ignore_ascii_case("markdown") => {
                Ok(Self::Md)
            }
            Some(other) => Err(NotebookExportError::InvalidFormat(other.to_owned())),
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Txt => "txt",
            Self::Md => "md",
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Txt => "text/plain; charset=utf-8",
            Self::Md => "text/markdown; charset=utf-8",
        }
    }
}

#[derive(Debug, Error)]
pub enum NotebookExportError {
    #[error("unknown course")]
    NotFound,
    #[error("restricted courses cannot be exported to Gemini Notebook / NotebookLM")]
    Restricted,
    #[error("invalid export format '{0}': expected txt or md")]
    InvalidFormat(String),
    #[error(transparent)]
    Fs(#[from] FsError),
}

#[derive(Debug, Clone)]
pub struct NotebookExportResult {
    pub content: String,
    pub filename: String,
    pub content_type: &'static str,
    pub stats: NotebookExportStats,
}

#[derive(Debug, Clone, Default)]
pub struct NotebookExportStats {
    pub bytes: usize,
    pub materials_total: usize,
    pub digests_included: usize,
    pub lessons_included: usize,
    pub references_included: usize,
    pub finished_attempts_included: usize,
    pub in_progress_attempts_excluded: usize,
    pub threads_included: usize,
    pub truncated_items: usize,
    pub total_cap_hit: bool,
}

/// Build the safe ASCII attachment filename `<safe-id>-notebooklm.<ext>`.
pub fn safe_filename(course_id: &str, format: ExportFormat) -> String {
    let mut slug = String::with_capacity(course_id.len());
    let mut prev_dash = false;
    for ch in course_id.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            slug.push(lower);
            prev_dash = false;
        } else if (matches!(ch, '-' | '_' | ' ' | '.')) && !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let slug = slug.trim_matches('-');
    let base = if slug.is_empty() { "course" } else { slug };
    let base = truncate_ascii(base, 64);
    format!("{base}-notebooklm.{}", format.extension())
}

fn truncate_ascii(s: &str, max_len: usize) -> &str {
    if s.len() <= max_len {
        return s;
    }
    let mut end = max_len;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Export a course into a single Gemini Notebook / NotebookLM context file.
pub fn export_course_notebook(
    library: &Library,
    library_root: &Path,
    course_id: &str,
    format: ExportFormat,
) -> Result<NotebookExportResult, NotebookExportError> {
    if !fsutil::valid_name(course_id) || course_id.starts_with('.') {
        return Err(NotebookExportError::NotFound);
    }
    let course = library
        .course(course_id)?
        .ok_or(NotebookExportError::NotFound)?;
    if course.restricted
        || fsutil::restricted_folders(library_root).contains(&course_id.to_ascii_lowercase())
    {
        tracing::warn!(
            course = %course_id,
            "refused notebook export for restricted course"
        );
        return Err(NotebookExportError::Restricted);
    }
    let course_dir = library
        .course_dir(course_id)?
        .ok_or(NotebookExportError::NotFound)?;
    let study_dir = fsutil::safe_join(&course_dir, "study")?;

    let materials = materials::load(&course_dir)?;
    let syllabus = library.syllabus(course_id).unwrap_or_default();
    let digest_index = read_json_opt(&study_dir.join("digest").join("index.json"));
    let glossary = read_json_opt(&study_dir.join("glossary.json"));
    let bank = read_json_opt(&study_dir.join("exam").join("bank.json"));
    let exam_progress = read_json_opt(&study_dir.join("exam").join("progress.json"));
    let (finished_attempts, in_progress_count) = load_attempts_safe(&study_dir)?;

    let mut stats = NotebookExportStats {
        materials_total: materials.files.len(),
        in_progress_attempts_excluded: in_progress_count,
        ..Default::default()
    };

    let now_iso = timeutil::now_iso();
    let today = timeutil::today_date();
    let material_rows = build_material_rows(&materials, &study_dir, digest_index.as_ref());
    let lesson_order = collect_lesson_order(&syllabus, &study_dir);
    let lesson_progress_map = load_lesson_progress_map(&study_dir, &lesson_order);
    let concept_titles = extract_concept_titles(bank.as_ref(), &course.primary_language);
    let fsrs_summary = summarize_fsrs(exam_progress.as_ref(), &today);
    let (lesson_done, lesson_reading, lesson_ready, lesson_planned) =
        count_lesson_statuses(&syllabus);

    let mut out = String::with_capacity(64 * 1024);

    // 1. Top-level header, metadata, and provenance contract.
    write_header_and_contract(
        &mut out,
        &course,
        &now_iso,
        &material_rows,
        (lesson_done, lesson_reading, lesson_ready, lesson_planned),
        concept_titles.len(),
        finished_attempts.len(),
        in_progress_count,
        &fsrs_summary,
    );

    // 2. Material Classification Manifest.
    write_material_manifest(&mut out, &materials, &material_rows);

    // 3. Course Mission, Resources & Syllabus.
    write_mission_and_syllabus(
        &mut out,
        &course,
        &study_dir,
        &syllabus,
        &lesson_progress_map,
        &mut stats,
    );

    // 4. Glossary.
    write_glossary(&mut out, glossary.as_ref(), &course.primary_language);

    // 5. Extracted Course & Exercise Knowledge (Tier 1 digests + small non-PDF source text).
    write_tier1_sources(
        &mut out,
        &course_dir,
        &study_dir,
        &material_rows,
        digest_index.as_ref(),
        &mut stats,
    );

    // 6. Generated Lessons & Reference Sheets.
    write_lessons_and_references(
        &mut out,
        &course,
        &study_dir,
        &lesson_order,
        &lesson_progress_map,
        &mut stats,
    );

    // 7. Learner Progress, FSRS Status, Weak Areas & Learning Records.
    write_progress_and_records(
        &mut out,
        &course,
        &study_dir,
        &lesson_order,
        &lesson_progress_map,
        &fsrs_summary,
        &concept_titles,
        &mut stats,
    );

    // 8. Exam Bank & Completed Exam Attempts (with strict in_progress secret gate).
    write_exam_section(
        &mut out,
        &course,
        bank.as_ref(),
        &finished_attempts,
        in_progress_count,
        &mut stats,
    );

    // 9. Tutor Q&A Threads.
    write_tutor_threads(&mut out, &study_dir, &lesson_order, &mut stats);

    // 10. Notes (Tier 2) & Learner Work (Tier 3).
    write_notes_and_work(
        &mut out,
        &course_dir,
        &study_dir,
        &material_rows,
        &mut stats,
    );

    // 11. Closing grounding reminder & export summary.
    write_footer(&mut out, &now_iso, &stats);
    stats.bytes = out.len();

    let filename = safe_filename(course_id, format);
    tracing::info!(
        course = %course_id,
        format = %format.extension(),
        bytes = stats.bytes,
        materials = stats.materials_total,
        digests = stats.digests_included,
        lessons = stats.lessons_included,
        references = stats.references_included,
        finished_attempts = stats.finished_attempts_included,
        in_progress_excluded = stats.in_progress_attempts_excluded,
        threads = stats.threads_included,
        truncated_items = stats.truncated_items,
        total_cap_hit = stats.total_cap_hit,
        "generated notebook context export"
    );

    Ok(NotebookExportResult {
        content: out,
        filename,
        content_type: format.content_type(),
        stats,
    })
}

struct MaterialRow {
    path: String,
    role: String,
    by: String,
    size: i64,
    planned: bool,
    digest_status: String,
    digest_pages: Option<i64>,
    digest_rel: Option<String>,
}

struct FsrsRow {
    id: String,
    box_index: i64,
    reps: u32,
    stability: f64,
    difficulty: f64,
    lapses: i64,
    seen: i64,
    confident_error: bool,
    last_r: Option<f64>,
    due: String,
    is_due: bool,
}

struct FsrsSummary {
    rows: Vec<FsrsRow>,
    due_count: usize,
    weak_count: usize,
}

fn read_json_opt(path: &Path) -> Option<Value> {
    match fsutil::read_json::<Value>(path) {
        Ok(Some(v)) => Some(v),
        Ok(None) => None,
        Err(err) => {
            tracing::warn!(path = %path.display(), error = %err, "skipping unreadable JSON during notebook export");
            None
        }
    }
}

fn trust_tier_label(role: &str) -> &'static str {
    match role {
        "course" | "exercise" => "TIER 1 — SOURCE OF TRUTH",
        "notes" => "TIER 2 — HINTS ONLY",
        "work" => "TIER 3 — LEARNER WORK (NOT SOURCE OF TRUTH)",
        "ignore" => "IGNORED",
        _ => "UNCLASSIFIED",
    }
}

fn build_material_rows(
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

fn count_lesson_statuses(syllabus: &Syllabus) -> (usize, usize, usize, usize) {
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

fn collect_lesson_order(syllabus: &Syllabus, study_dir: &Path) -> Vec<String> {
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

fn load_lesson_progress_map(study_dir: &Path, lesson_ids: &[String]) -> BTreeMap<String, Value> {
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

fn extract_concept_titles(bank: Option<&Value>, primary: &str) -> BTreeMap<String, String> {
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

fn summarize_fsrs(progress: Option<&Value>, today: &str) -> FsrsSummary {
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
fn load_attempts_safe(study_dir: &Path) -> Result<(Vec<Value>, usize), NotebookExportError> {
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

#[allow(clippy::too_many_arguments)]
fn write_header_and_contract(
    out: &mut String,
    course: &Course,
    exported_at: &str,
    materials: &[MaterialRow],
    lesson_counts: (usize, usize, usize, usize),
    concept_count: usize,
    finished_attempts: usize,
    in_progress_excluded: usize,
    fsrs: &FsrsSummary,
) {
    let title_suffix = if course.short.is_empty() {
        String::new()
    } else {
        format!(" ({})", course.short)
    };
    let _ = writeln!(
        out,
        "# {}{} — Carrel Course Context Dump for Gemini Notebook (NotebookLM)\n",
        course.title, title_suffix
    );

    out.push_str("## SYSTEM CONTEXT & PROVENANCE CONTRACT (READ FIRST)\n\n");
    out.push_str(
        "This single file is a complete study snapshot exported from **Carrel**. Every section is tagged with one of **three strict trust tiers**. Follow these rules whenever answering questions, building study guides, or quizzing the learner:\n\n",
    );
    out.push_str(
        "1. **[TIER 1 — SOURCE OF TRUTH]**: Official `course` and `exercise` materials (and their extracted PDF digests), the course mission, syllabus, glossary, generated lessons, and reference sheets. Base factual claims, definitions, formulas, and exam expectations on Tier 1.\n",
    );
    out.push_str(
        "   - **[TIER 1B — GENERATED ASSESSMENT BANK]**: Questions, rubrics, and model answers in `study/exam/bank.json` (derived from course sources; prefer Tier 1 slides/exercises if anything conflicts). Secret fields are omitted while an exam attempt is `in_progress`.\n",
    );
    out.push_str(
        "2. **[TIER 2 — HINTS ONLY]**: Learner `notes` materials and Carrel learning `records`. Treat them as helpful context or observations, NEVER as authoritative over Tier 1. If a note contradicts Tier 1, trust Tier 1 and point out the discrepancy.\n",
    );
    out.push_str(
        "3. **[TIER 3 — LEARNER WORK (NOT SOURCE OF TRUTH!)]**: `work` materials (student answers, code, reports), inline lesson quiz responses, **completed exam attempt answers / grades / feedback**, and **tutor Q&A threads**. **NEVER treat learner answers, student code, or exam attempt responses as correct facts — use them ONLY to diagnose mistakes, misconceptions, and what the student should practice next.**\n\n",
    );
    out.push_str(
        "> **Language instruction:** When course material is bilingual or contains French terms (e.g., Ensimag slides/TPs), explain clearly while preserving the original French technical terms alongside the English equivalents so exam vocabulary stays exact.\n\n",
    );

    let mut role_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for row in materials {
        *role_counts.entry(row.role.as_str()).or_default() += 1;
    }
    let (done, reading, ready, planned) = lesson_counts;

    out.push_str("## Course Metadata\n\n");
    let _ = writeln!(out, "- **Course ID:** `{}`", course.id);
    let _ = writeln!(out, "- **Title:** {}", course.title);
    if !course.short.is_empty() {
        let _ = writeln!(out, "- **Code / Short:** `{}`", course.short);
    }
    let _ = writeln!(out, "- **Exported at (UTC):** `{exported_at}`");
    let _ = writeln!(
        out,
        "- **Languages:** `{}` (primary: `{}`)",
        course.languages.join(", "),
        course.primary_language
    );
    let _ = writeln!(out, "- **Mode:** `{}`", course.mode);
    if let Some(level) = course.level.as_deref().filter(|s| !s.is_empty()) {
        let _ = writeln!(out, "- **Level:** {level}");
    }
    if let Some(exam_date) = course.exam_date.as_deref().filter(|s| !s.is_empty()) {
        let _ = writeln!(out, "- **Exam date:** `{exam_date}`");
    }
    let _ = writeln!(
        out,
        "- **Materials:** {} total (course: {}, exercise: {}, notes: {}, work: {}, ignore: {})",
        materials.len(),
        role_counts.get("course").copied().unwrap_or(0),
        role_counts.get("exercise").copied().unwrap_or(0),
        role_counts.get("notes").copied().unwrap_or(0),
        role_counts.get("work").copied().unwrap_or(0),
        role_counts.get("ignore").copied().unwrap_or(0),
    );
    let _ = writeln!(
        out,
        "- **Lessons:** {} total (done: {}, reading: {}, ready: {}, planned: {})",
        done + reading + ready + planned,
        done,
        reading,
        ready,
        planned
    );
    let _ = writeln!(
        out,
        "- **Exam bank concepts:** {} | **FSRS due now:** {} | **Weak/flagged concepts:** {}",
        concept_count, fsrs.due_count, fsrs.weak_count
    );
    let _ = writeln!(
        out,
        "- **Exam attempts:** {} completed included | {} in-progress excluded\n",
        finished_attempts, in_progress_excluded
    );
}

fn write_material_manifest(out: &mut String, materials: &MaterialsState, rows: &[MaterialRow]) {
    out.push_str("---\n\n## 1. Material Classification Manifest (`study/materials.json`)\n\n");
    if rows.is_empty() {
        out.push_str("_No materials indexed in `study/materials.json` yet._\n\n");
        return;
    }
    out.push_str(
        "| Path | Role | Trust Tier | By | Size | Planned | Digest |\n|---|---|---|---|---|---|---|\n",
    );
    for row in rows {
        let pages = row
            .digest_pages
            .map(|p| format!(" ({p}p)"))
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "| `{}` | `{}` | {} | `{}` | {} | {} | {}{} |",
            escape_md_cell(&row.path),
            row.role,
            trust_tier_label(&row.role),
            row.by,
            format_bytes(row.size),
            if row.planned { "yes" } else { "no" },
            row.digest_status,
            pages
        );
    }
    if !materials.rules.is_empty() {
        out.push_str("\n### Classification Rules\n\n");
        for rule in &materials.rules {
            let why = rule
                .why
                .as_deref()
                .filter(|s| !s.is_empty())
                .map(|s| format!(" — {s}"))
                .unwrap_or_default();
            let _ = writeln!(
                out,
                "- `{}` -> `{}` (by `{}`){}",
                rule.path, rule.role, rule.by, why
            );
        }
    }
    out.push('\n');
}

fn write_mission_and_syllabus(
    out: &mut String,
    course: &Course,
    study_dir: &Path,
    syllabus: &Syllabus,
    lesson_progress_map: &BTreeMap<String, Value>,
    stats: &mut NotebookExportStats,
) {
    out.push_str(
        "---\n\n## 2. Course Mission, Resources & Syllabus [TIER 1 — SOURCE OF TRUTH]\n\n",
    );
    let mission_path = study_dir.join("mission.md");
    if mission_path.is_file() {
        out.push_str("### Mission (`study/mission.md`)\n\n");
        append_bounded_file(out, &mission_path, stats);
        out.push('\n');
    }
    let resources_path = study_dir.join("resources.md");
    if resources_path.is_file() {
        out.push_str("### Resources (`study/resources.md`)\n\n");
        append_bounded_file(out, &resources_path, stats);
        out.push('\n');
    }
    out.push_str("### Syllabus (`study/syllabus.json`)\n\n");
    if syllabus.modules.is_empty() {
        out.push_str("_No syllabus modules planned yet._\n\n");
        return;
    }
    for module in &syllabus.modules {
        let mtitle = format_bilingual_text(&module.title, &course.primary_language);
        let _ = writeln!(out, "#### Module `{}`: {}\n", module.id, mtitle);
        for lesson in &module.lessons {
            let ltitle = format_bilingual_text(&lesson.title, &course.primary_language);
            let skipped = if lesson.skipped.unwrap_or(false) {
                " [SKIPPED]"
            } else {
                ""
            };
            let langs = if lesson.langs.is_empty() {
                "none".to_owned()
            } else {
                lesson.langs.join(", ")
            };
            let _ = writeln!(
                out,
                "- **`{}`** — {} _(status: `{}`, langs: `{}`){}_",
                lesson.id, ltitle, lesson.status, langs, skipped
            );
            if let Some(summary) = lesson.summary.as_ref() {
                let stext = format_bilingual_text(summary, &course.primary_language);
                if !stext.is_empty() {
                    let _ = writeln!(out, "  - Summary: {stext}");
                }
            }
            if !lesson.concepts.is_empty() {
                let _ = writeln!(out, "  - Concepts: `{}`", lesson.concepts.join("`, `"));
            }
            if let Some(sources) = lesson.sources.as_ref() {
                let s = match sources {
                    Value::Array(arr) => arr
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join("; "),
                    Value::String(s) => s.trim().to_owned(),
                    other => compact_value(other, 600),
                };
                if !s.is_empty() {
                    let _ = writeln!(out, "  - Sources: {s}");
                }
            }
            if let Some(prog) = lesson_progress_map.get(&lesson.id)
                && let Some(quiz) = prog.get("quiz").and_then(Value::as_object)
                && !quiz.is_empty()
            {
                let correct = quiz
                    .values()
                    .filter(|v| v.get("correct").and_then(Value::as_bool) == Some(true))
                    .count();
                let _ = writeln!(out, "  - Inline quiz: {correct}/{} correct", quiz.len());
            }
        }
        out.push('\n');
    }
}

fn write_glossary(out: &mut String, glossary: Option<&Value>, primary: &str) {
    out.push_str("---\n\n## 3. Glossary (`study/glossary.json`) [TIER 1 — SOURCE OF TRUTH]\n\n");
    let Some(terms) = glossary
        .and_then(|g| g.get("terms"))
        .and_then(Value::as_array)
    else {
        out.push_str("_No glossary terms recorded yet._\n\n");
        return;
    };
    if terms.is_empty() {
        out.push_str("_No glossary terms recorded yet._\n\n");
        return;
    }
    for term in terms {
        let id = term.get("id").and_then(Value::as_str).unwrap_or("");
        let label = term
            .get("term")
            .map(|t| format_bilingual_text(t, primary))
            .unwrap_or_else(|| id.to_owned());
        let def = term
            .get("definition")
            .map(|d| format_bilingual_text(d, primary))
            .unwrap_or_default();
        let _ = writeln!(out, "- **{label}** (`{id}`): {def}");
        if let Some(src) = term
            .get("source")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            let _ = writeln!(out, "  - Source: {src}");
        }
        if let Some(lessons) = term.get("lessons").and_then(Value::as_array) {
            let ids: Vec<&str> = lessons.iter().filter_map(Value::as_str).collect();
            if !ids.is_empty() {
                let _ = writeln!(out, "  - Lessons: `{}`", ids.join("`, `"));
            }
        }
    }
    out.push('\n');
}

fn write_tier1_sources(
    out: &mut String,
    course_dir: &Path,
    study_dir: &Path,
    rows: &[MaterialRow],
    digest_index: Option<&Value>,
    stats: &mut NotebookExportStats,
) {
    out.push_str(
        "---\n\n## 4. Extracted Course & Exercise Knowledge [TIER 1 — SOURCE OF TRUTH]\n\n",
    );
    let mut wrote_any = false;
    let mut embedded_raw = 0usize;

    for row in rows {
        if !materials::is_truth(&row.role) {
            continue;
        }
        if let Some(digest_rel) = row.digest_rel.as_deref() {
            if out.len() >= MAX_TOTAL_BYTES {
                stats.total_cap_hit = true;
                out.push_str(
                    "\n> _Export size cap (32 MiB) reached; remaining digests omitted._\n\n",
                );
                return;
            }
            let Ok(digest_path) = fsutil::safe_join(study_dir, digest_rel) else {
                continue;
            };
            if !digest_path.is_file() {
                continue;
            }
            let meta_note = digest_index
                .and_then(|idx| idx.get(&row.path))
                .map(|entry| {
                    let pages = entry.get("pages").and_then(Value::as_i64).unwrap_or(0);
                    let model = entry.get("model").and_then(Value::as_str).unwrap_or("");
                    if model.is_empty() {
                        format!("{pages} pages")
                    } else {
                        format!("{pages} pages, model: {model}")
                    }
                })
                .unwrap_or_else(|| "digest".to_owned());
            let _ = writeln!(
                out,
                "### [TIER 1 — SOURCE OF TRUTH | role: `{}`] `{}` ({meta_note})\n",
                row.role, row.path
            );
            append_bounded_file(out, &digest_path, stats);
            out.push_str("\n\n");
            stats.digests_included += 1;
            wrote_any = true;
        } else if !row.path.to_ascii_lowercase().ends_with(".pdf")
            && is_text_extension(&row.path)
            && embedded_raw < MAX_SOURCE_TEXT_FILES
        {
            if out.len() >= MAX_TOTAL_BYTES {
                stats.total_cap_hit = true;
                out.push_str(
                    "\n> _Export size cap (32 MiB) reached; remaining source files omitted._\n\n",
                );
                return;
            }
            let Ok(clean) = check_material_rel(&row.path) else {
                continue;
            };
            let Ok(full) = fsutil::safe_join(course_dir, clean) else {
                continue;
            };
            if !full.is_file() {
                continue;
            }
            if let Some((text, truncated, orig_len)) = read_utf8_text_bounded(&full) {
                let _ = writeln!(
                    out,
                    "### [TIER 1 — SOURCE OF TRUTH | role: `{}`] `{}` ({})\n",
                    row.role,
                    row.path,
                    format_bytes(orig_len as i64)
                );
                write_fenced_text(out, &row.path, &text);
                if truncated {
                    write_truncation_notice(out, orig_len);
                    stats.truncated_items += 1;
                }
                out.push('\n');
                embedded_raw += 1;
                wrote_any = true;
            }
        }
    }

    if !wrote_any {
        out.push_str("_No digested PDFs or text course/exercise sources available yet._\n\n");
    }
}

fn write_lessons_and_references(
    out: &mut String,
    course: &Course,
    study_dir: &Path,
    lesson_order: &[String],
    lesson_progress_map: &BTreeMap<String, Value>,
    stats: &mut NotebookExportStats,
) {
    out.push_str(
        "---\n\n## 5. Generated Lessons & Reference Sheets [TIER 1 — GENERATED FROM COURSE SOURCES]\n\n",
    );
    let mut lang_order: Vec<&str> = Vec::new();
    if !course.primary_language.is_empty() {
        lang_order.push(course.primary_language.as_str());
    }
    for lang in ["fr", "en"] {
        if !lang_order.contains(&lang) {
            lang_order.push(lang);
        }
    }

    let mut wrote_lessons = false;
    for lid in lesson_order {
        let Ok(lesson_dir) = fsutil::safe_join(study_dir, &format!("lessons/{lid}")) else {
            continue;
        };
        if !lesson_dir.is_dir() {
            continue;
        }
        let meta = read_json_opt(&lesson_dir.join("lesson.json"));
        let mut lang_files = Vec::new();
        for lang in &lang_order {
            let candidate = lesson_dir.join(format!("lesson.{lang}.md"));
            if candidate.is_file() {
                lang_files.push((*lang, candidate));
            }
        }
        if lang_files.is_empty() {
            continue;
        }
        if out.len() >= MAX_TOTAL_BYTES {
            stats.total_cap_hit = true;
            out.push_str("\n> _Export size cap (32 MiB) reached; remaining lessons omitted._\n\n");
            break;
        }
        let title = meta
            .as_ref()
            .and_then(|m| m.get("title"))
            .map(|t| format_bilingual_text(t, &course.primary_language))
            .unwrap_or_else(|| lid.clone());
        let status = lesson_progress_map
            .get(lid)
            .and_then(|p| p.get("status"))
            .and_then(Value::as_str)
            .unwrap_or("ready");
        let _ = writeln!(out, "### Lesson `{lid}`: {title} _(status: `{status}`)_\n");
        if let Some(meta) = meta.as_ref()
            && let Some(src) = meta.get("primary_source")
        {
            let stitle = src.get("title").and_then(Value::as_str).unwrap_or("");
            let surl = src.get("url").and_then(Value::as_str).unwrap_or("");
            if !stitle.is_empty() || !surl.is_empty() {
                let _ = writeln!(out, "- **Primary source:** {stitle} (`{surl}`)\n");
            }
        }
        for (lang, path) in lang_files {
            let _ = writeln!(
                out,
                "#### `{lid}` — Language: `{lang}` [TIER 1 — GENERATED FROM COURSE SOURCES]\n"
            );
            append_bounded_file(out, &path, stats);
            out.push_str("\n\n");
        }
        stats.lessons_included += 1;
        wrote_lessons = true;
    }
    if !wrote_lessons {
        out.push_str("_No written lessons yet._\n\n");
    }

    // Reference sheets.
    let ref_dir = study_dir.join("reference");
    if let Ok(entries) = fs::read_dir(&ref_dir) {
        let mut files: Vec<String> = entries
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".md") && !n.starts_with('.'))
            .collect();
        files.sort();
        if !files.is_empty() {
            out.push_str("### Reference Sheets (`study/reference/*.md`)\n\n");
            for name in files {
                if out.len() >= MAX_TOTAL_BYTES {
                    stats.total_cap_hit = true;
                    out.push_str(
                        "\n> _Export size cap (32 MiB) reached; remaining reference sheets omitted._\n\n",
                    );
                    break;
                }
                let Ok(path) = fsutil::safe_join(&ref_dir, &name) else {
                    continue;
                };
                let _ = writeln!(
                    out,
                    "#### `{name}` [TIER 1 — GENERATED FROM COURSE SOURCES]\n"
                );
                append_bounded_file(out, &path, stats);
                out.push_str("\n\n");
                stats.references_included += 1;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn write_progress_and_records(
    out: &mut String,
    course: &Course,
    study_dir: &Path,
    lesson_order: &[String],
    lesson_progress_map: &BTreeMap<String, Value>,
    fsrs: &FsrsSummary,
    concept_titles: &BTreeMap<String, String>,
    stats: &mut NotebookExportStats,
) {
    out.push_str("---\n\n## 6. Learner Progress, FSRS-5 Status & Weak Areas\n\n");
    out.push_str(
        "> Telemetry below reflects the learner's practice history. Use it to prioritize weak and due concepts.\n\n",
    );

    // Weak areas highlight.
    out.push_str("### Priority / Weak Concepts (FSRS-5)\n\n");
    let weak: Vec<&FsrsRow> = fsrs
        .rows
        .iter()
        .filter(|r| {
            r.confident_error || r.is_due || r.lapses > 0 || r.last_r.is_some_and(|v| v < 0.7)
        })
        .collect();
    if weak.is_empty() {
        out.push_str("_No due or weak FSRS concepts recorded yet._\n\n");
    } else {
        for r in &weak {
            let title = concept_titles
                .get(&r.id)
                .map(String::as_str)
                .unwrap_or(&r.id);
            let mut flags = Vec::new();
            if r.confident_error {
                flags.push("confident_error");
            }
            if r.is_due {
                flags.push("due_now");
            }
            if r.lapses > 0 {
                flags.push("lapses");
            }
            if r.last_r.is_some_and(|v| v < 0.7) {
                flags.push("low_last_score");
            }
            let _ = writeln!(
                out,
                "- `{}` ({}) — flags: `[{}]` | due: `{}` | stability: `{:.1}d` | difficulty: `{:.1}` | lapses: `{}` | seen: `{}`",
                r.id,
                title,
                flags.join(", "),
                r.due,
                r.stability,
                r.difficulty,
                r.lapses,
                r.seen
            );
        }
        out.push('\n');
    }

    // Full FSRS concept table.
    if !fsrs.rows.is_empty() {
        out.push_str("### All Tracked Concepts (`study/exam/progress.json`)\n\n");
        out.push_str(
            "| Concept | Box | Reps | Stability (d) | Difficulty | Lapses | Seen | Last Score | Due | Due Now |\n|---|---|---|---|---|---|---|---|---|---|\n",
        );
        for r in &fsrs.rows {
            let last_r = r
                .last_r
                .map(|v| format!("{:.2}", v))
                .unwrap_or_else(|| "-".to_owned());
            let _ = writeln!(
                out,
                "| `{}` | {} | {} | {:.1} | {:.1} | {} | {} | {} | `{}` | {} |",
                r.id,
                r.box_index,
                r.reps,
                r.stability,
                r.difficulty,
                r.lapses,
                r.seen,
                last_r,
                r.due,
                if r.is_due { "YES" } else { "no" }
            );
        }
        out.push('\n');
    }

    // Inline lesson quiz responses (explicitly Tier 3).
    let mut quiz_lines = Vec::new();
    for lid in lesson_order {
        let Some(prog) = lesson_progress_map.get(lid) else {
            continue;
        };
        let Some(quiz) = prog.get("quiz").and_then(Value::as_object) else {
            continue;
        };
        for (qid, entry) in quiz {
            let correct = entry.get("correct").and_then(Value::as_bool);
            let status = match correct {
                Some(true) => "correct",
                Some(false) => "incorrect",
                None => "ungraded",
            };
            let answer = entry
                .get("answer")
                .map(|v| compact_value(v, 300))
                .unwrap_or_default();
            quiz_lines.push(format!(
                "- `{lid}` / `{qid}`: **{status}** (learner response: `{answer}`)"
            ));
        }
    }
    if !quiz_lines.is_empty() {
        out.push_str(
            "### Inline Lesson Quiz Responses [TIER 3 — LEARNER RESPONSES (NOT SOURCE OF TRUTH)]\n\n",
        );
        for line in quiz_lines {
            out.push_str(&line);
            out.push('\n');
        }
        out.push('\n');
    }

    // Learning records (Tier 2).
    let records_dir = study_dir.join("records");
    if let Ok(entries) = fs::read_dir(&records_dir) {
        let mut names: Vec<String> = entries
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".md") && !n.starts_with('.'))
            .collect();
        names.sort_by(|a, b| b.cmp(a));
        if !names.is_empty() {
            let _ = writeln!(
                out,
                "### Learning Records (`study/records/*.md`, `{}`) [TIER 2 — HINTS / OBSERVATIONS]\n",
                course.id
            );
            for name in names {
                let Ok(path) = fsutil::safe_join(&records_dir, &name) else {
                    continue;
                };
                let preview_title = fsutil::read_text_or_empty(&path);
                let heading = first_heading(&preview_title);
                let label = if heading.is_empty() {
                    name.clone()
                } else {
                    format!("{name} — {heading}")
                };
                let _ = writeln!(out, "#### {label}\n");
                append_bounded_file(out, &path, stats);
                out.push_str("\n\n");
            }
        }
    }
}

fn write_exam_section(
    out: &mut String,
    course: &Course,
    bank: Option<&Value>,
    finished_attempts: &[Value],
    in_progress_count: usize,
    stats: &mut NotebookExportStats,
) {
    out.push_str("---\n\n## 7. Exam Bank & Completed Exam Attempts\n\n");

    if in_progress_count > 0 {
        let _ = writeln!(
            out,
            "> **SECURITY NOTICE:** {in_progress_count} in-progress exam attempt(s) were excluded. Secret fields omitted because an exam attempt is currently in progress. (`key`, `rubric`, `model_answer`, `explanation`, `solution_diagram`, `oracle`, `tests`, `matcher`, and variant prompts are hidden until all active attempts are submitted or abandoned.)\n"
        );
    }

    // Exam bank.
    out.push_str("### 7.1 Exam Bank (`study/exam/bank.json`) ");
    if in_progress_count > 0 {
        out.push_str("[TIER 1B — STRUCTURE ONLY: SECRET FIELDS OMITTED DURING ACTIVE EXAM]\n\n");
    } else {
        out.push_str(
            "[TIER 1B — GENERATED ASSESSMENT BANK (derived from course sources; prefer Tier 1 slides/exercises if anything conflicts)]\n\n",
        );
    }

    match bank {
        None => out.push_str("_No exam bank created yet._\n\n"),
        Some(bank) => {
            if let Some(topics) = bank.get("topics").and_then(Value::as_array)
                && !topics.is_empty()
            {
                out.push_str("#### Topics\n\n");
                for topic in topics {
                    let id = topic.get("id").and_then(Value::as_str).unwrap_or("");
                    let title = topic
                        .get("title")
                        .map(|t| format_bilingual_text(t, &course.primary_language))
                        .unwrap_or_default();
                    let _ = writeln!(out, "- `{id}`: {title}");
                }
                out.push('\n');
            }
            if let Some(concepts) = bank.get("concepts").and_then(Value::as_array)
                && !concepts.is_empty()
            {
                out.push_str("#### Concepts & Variants\n\n");
                for concept in concepts {
                    let id = concept.get("id").and_then(Value::as_str).unwrap_or("");
                    let title = concept
                        .get("title")
                        .map(|t| format_bilingual_text(t, &course.primary_language))
                        .unwrap_or_default();
                    let topic = concept.get("topic").and_then(Value::as_str).unwrap_or("");
                    let variants = concept
                        .get("variants")
                        .and_then(Value::as_array)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]);
                    let _ = writeln!(
                        out,
                        "##### Concept `{id}`: {title} _(topic: `{topic}`, variants: {})_\n",
                        variants.len()
                    );
                    if let Some(lessons) = concept.get("lessons").and_then(Value::as_array) {
                        let lids: Vec<&str> = lessons.iter().filter_map(Value::as_str).collect();
                        if !lids.is_empty() {
                            let _ = writeln!(out, "- Linked lessons: `{}`", lids.join("`, `"));
                        }
                    }
                    if in_progress_count > 0 {
                        out.push_str("- _Variant prompts and grading secrets redacted while an exam attempt is in progress._\n\n");
                        continue;
                    }
                    for variant in variants {
                        write_bank_variant(out, variant, &course.primary_language);
                    }
                }
            } else {
                out.push_str("_No concepts in exam bank yet._\n\n");
            }
        }
    }

    // Completed attempts (strictly Tier 3).
    out.push_str(
        "### 7.2 Completed Exam Attempts [TIER 3 — LEARNER ATTEMPTS (NOT SOURCE OF TRUTH)]\n\n",
    );
    if finished_attempts.is_empty() {
        out.push_str("_No completed exam attempts recorded yet._\n\n");
        return;
    }
    for attempt in finished_attempts {
        if out.len() >= MAX_TOTAL_BYTES {
            stats.total_cap_hit = true;
            out.push_str("\n> _Export size cap (32 MiB) reached; remaining attempts omitted._\n\n");
            break;
        }
        let aid = attempt.get("id").and_then(Value::as_str).unwrap_or("");
        let kind = attempt.get("kind").and_then(Value::as_str).unwrap_or("");
        let mode = attempt.get("mode").and_then(Value::as_str).unwrap_or("");
        let status = attempt.get("status").and_then(Value::as_str).unwrap_or("");
        let created = attempt.get("created").and_then(Value::as_str).unwrap_or("");
        let finished = attempt
            .get("finished")
            .and_then(Value::as_str)
            .unwrap_or("");
        let lang = attempt.get("lang").and_then(Value::as_str).unwrap_or("");
        let score_line = attempt
            .get("score")
            .map(|s| {
                let pts = s.get("pts").and_then(Value::as_f64).unwrap_or(0.0);
                let max = s.get("max").and_then(Value::as_f64).unwrap_or(0.0);
                let on20 = s.get("on20").and_then(Value::as_f64).unwrap_or(0.0);
                let pending = s.get("pending_items").and_then(Value::as_i64).unwrap_or(0);
                format!("{pts:.2}/{max:.2} ({on20:.2}/20, pending: {pending})")
            })
            .unwrap_or_else(|| "unscored".to_owned());

        let _ = writeln!(
            out,
            "#### Attempt `{aid}` _(kind: `{kind}`, mode: `{mode}`, status: `{status}`, lang: `{lang}`, score: {score_line})_\n"
        );
        let _ = writeln!(out, "- Created: `{created}` | Finished: `{finished}`\n");

        if let Some(items) = attempt.get("items").and_then(Value::as_array) {
            for item in items {
                let n = item.get("n").and_then(Value::as_i64).unwrap_or(0);
                let concept = item.get("concept").and_then(Value::as_str).unwrap_or("");
                let points = item.get("points").and_then(Value::as_f64).unwrap_or(0.0);
                let prompt = item
                    .get("q")
                    .and_then(|q| q.get("prompt"))
                    .map(|p| format_bilingual_text(p, &course.primary_language))
                    .unwrap_or_default();
                let _ = writeln!(
                    out,
                    "**Item {n}** (`{concept}`, {points:.1} pts): {}\n",
                    truncate_chars(&prompt, MAX_FIELD_CHARS)
                );

                // Explicitly fence learner answer as Tier 3.
                out.push_str(">>> BEGIN TIER 3 — LEARNER ANSWER (NOT SOURCE OF TRUTH)\n");
                let ans = item
                    .get("answer")
                    .map(pretty_learner_answer)
                    .unwrap_or_else(|| "_(empty)_".to_owned());
                out.push_str(&ans);
                if !ans.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str("<<< END TIER 3 — LEARNER ANSWER\n\n");

                if let Some(auto) = item.get("auto") {
                    let pts = auto.get("pts").and_then(Value::as_f64).unwrap_or(0.0);
                    let max = auto.get("max").and_then(Value::as_f64).unwrap_or(0.0);
                    let _ = writeln!(out, "- **Auto score:** {pts:.2}/{max:.2}");
                }
                if let Some(exec) = item.get("exec") {
                    let passed = exec.get("passed").and_then(Value::as_i64);
                    let total = exec.get("total").and_then(Value::as_i64);
                    let ok = exec.get("ok").and_then(Value::as_bool);
                    let _ = writeln!(
                        out,
                        "- **Sandbox execution:** ok={ok:?}, passed={passed:?}, total={total:?}"
                    );
                }
                if let Some(grading) = item.get("grading") {
                    let gstatus = grading.get("status").and_then(Value::as_str).unwrap_or("");
                    let gpts = grading.get("pts").and_then(Value::as_f64);
                    let gmax = grading.get("max").and_then(Value::as_f64);
                    let _ = write!(out, "- **Grading:** status=`{gstatus}`");
                    if let (Some(p), Some(m)) = (gpts, gmax) {
                        let _ = write!(out, ", score={p:.2}/{m:.2}");
                    }
                    out.push('\n');
                    if let Some(feedback) = grading
                        .get("feedback")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        let _ = writeln!(
                            out,
                            "- **Feedback:** {}",
                            truncate_chars(feedback, MAX_FIELD_CHARS)
                        );
                    }
                    if let Some(gpoints) = grading.get("points").and_then(Value::as_array) {
                        for gp in gpoints {
                            let gid = gp.get("id").and_then(Value::as_str).unwrap_or("");
                            let award = gp.get("award").and_then(Value::as_f64).unwrap_or(0.0);
                            let comment = gp.get("comment").and_then(Value::as_str).unwrap_or("");
                            let _ = writeln!(
                                out,
                                "  - Criterion `{gid}` (award `{award:.2}`): {}",
                                truncate_chars(comment, 2000)
                            );
                        }
                    }
                    if let Some(err) = grading
                        .get("error")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        let _ = writeln!(out, "- **Grading error:** {err}");
                    }
                }
                if let Some(contest) = item.get("contest") {
                    let note = contest.get("note").and_then(Value::as_str).unwrap_or("");
                    let res = contest
                        .get("resolution")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let _ = writeln!(out, "- **Contest note:** {note}");
                    if !res.is_empty() {
                        let _ = writeln!(out, "- **Contest resolution:** {res}");
                    }
                }
                out.push('\n');
            }
        }
        stats.finished_attempts_included += 1;
    }
}

fn write_bank_variant(out: &mut String, variant: &Value, primary: &str) {
    let vid = variant.get("id").and_then(Value::as_str).unwrap_or("");
    let format = variant.get("format").and_then(Value::as_str).unwrap_or("");
    let difficulty = variant
        .get("difficulty")
        .or_else(|| variant.get("level"))
        .map(|d| compact_value(d, 40))
        .unwrap_or_default();
    let prompt = variant
        .get("prompt")
        .map(|p| format_bilingual_text(p, primary))
        .unwrap_or_default();
    let diff_note = if difficulty.is_empty() {
        String::new()
    } else {
        format!(", difficulty: `{difficulty}`")
    };
    let _ = writeln!(
        out,
        "- **Variant `{vid}`** (`{format}`{diff_note}): {}",
        truncate_chars(&prompt, MAX_FIELD_CHARS)
    );
    if let Some(options) = variant.get("options").and_then(Value::as_array) {
        for (idx, opt) in options.iter().enumerate() {
            let _ = writeln!(out, "  - [{idx}] {}", format_bilingual_text(opt, primary));
        }
    }
    if let Some(key) = variant.get("key") {
        let _ = writeln!(out, "  - Key: `{}`", compact_value(key, 600));
    }
    if let Some(model_answer) = variant.get("model_answer") {
        let _ = writeln!(
            out,
            "  - Model answer: {}",
            truncate_chars(
                &format_bilingual_text(model_answer, primary),
                MAX_FIELD_CHARS
            )
        );
    }
    if let Some(explanation) = variant.get("explanation") {
        let _ = writeln!(
            out,
            "  - Explanation: {}",
            truncate_chars(
                &format_bilingual_text(explanation, primary),
                MAX_FIELD_CHARS
            )
        );
    }
    if let Some(rubric) = variant.get("rubric").and_then(Value::as_array)
        && !rubric.is_empty()
    {
        out.push_str("  - Rubric:\n");
        for rp in rubric {
            let rid = rp.get("id").and_then(Value::as_str).unwrap_or("");
            let pts = rp.get("pts").and_then(Value::as_f64).unwrap_or(0.0);
            let point = rp
                .get("point")
                .map(|p| format_bilingual_text(p, primary))
                .unwrap_or_default();
            let _ = writeln!(out, "    - `{rid}` ({pts:.1} pts): {point}");
        }
    }
    if let Some(matcher) = variant.get("matcher") {
        let kind = matcher
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("objective");
        let _ = writeln!(out, "  - Objective matcher: `{kind}` (auto-graded offline)");
    }
    if variant.get("oracle").is_some() || variant.get("tests").is_some() {
        let has_oracle = variant.get("oracle").is_some();
        let has_tests = variant.get("tests").is_some();
        let _ = writeln!(
            out,
            "  - Practical sandbox: oracle={has_oracle}, tests={has_tests} (summary only; full harnesses omitted)"
        );
    }
    if let Some(sources) = variant.get("sources").and_then(Value::as_array) {
        let s: Vec<&str> = sources.iter().filter_map(Value::as_str).collect();
        if !s.is_empty() {
            let _ = writeln!(out, "  - Sources: {}", s.join("; "));
        }
    }
}

fn write_tutor_threads(
    out: &mut String,
    study_dir: &Path,
    lesson_order: &[String],
    stats: &mut NotebookExportStats,
) {
    out.push_str(
        "---\n\n## 8. Tutor Q&A Threads [TIER 3 — LEARNER CONVERSATION / QUESTIONS (NOT SOURCE OF TRUTH)]\n\n",
    );
    out.push_str(
        "> Learner statements and questions inside threads may contain misconceptions. Use them to spot confusion points, not as ground truth.\n\n",
    );
    let mut wrote_any = false;
    for lid in lesson_order {
        let Ok(path) = fsutil::safe_join(study_dir, &format!("lessons/{lid}/threads.json")) else {
            continue;
        };
        let Some(val) = read_json_opt(&path) else {
            continue;
        };
        let threads = match val {
            Value::Object(ref map) => map.get("threads").and_then(Value::as_array),
            Value::Array(ref arr) => Some(arr),
            _ => None,
        };
        let Some(threads) = threads else {
            continue;
        };
        if threads.is_empty() {
            continue;
        }
        let _ = writeln!(out, "### Lesson `{lid}` Threads\n");
        for thread in threads {
            if out.len() >= MAX_TOTAL_BYTES {
                stats.total_cap_hit = true;
                out.push_str(
                    "\n> _Export size cap (32 MiB) reached; remaining threads omitted._\n\n",
                );
                return;
            }
            let tid = thread.get("id").and_then(Value::as_str).unwrap_or("");
            let kind = thread.get("kind").and_then(Value::as_str).unwrap_or("");
            let status = thread.get("status").and_then(Value::as_str).unwrap_or("");
            let lang = thread.get("lang").and_then(Value::as_str).unwrap_or("");
            let _ = writeln!(
                out,
                "#### Thread `{tid}` _(kind: `{kind}`, status: `{status}`, lang: `{lang}`)_\n"
            );
            if let Some(quote) = thread
                .get("anchor")
                .and_then(|a| a.get("quote"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                let _ = writeln!(out, "> Anchor: \"{quote}\"\n");
            }
            if let Some(msgs) = thread.get("messages").and_then(Value::as_array) {
                for msg in msgs {
                    let role = msg.get("role").and_then(Value::as_str).unwrap_or("unknown");
                    let at = msg.get("at").and_then(Value::as_str).unwrap_or("");
                    let text = msg.get("text").and_then(Value::as_str).unwrap_or("");
                    let tier_tag = if role == "learner" {
                        "TIER 3 — LEARNER"
                    } else {
                        "TUTOR REPLY"
                    };
                    let _ = writeln!(
                        out,
                        "**[{tier_tag}]** (`{at}`):\n\n{}\n",
                        truncate_chars(text, MAX_FIELD_CHARS)
                    );
                }
            }
            stats.threads_included += 1;
            wrote_any = true;
        }
    }
    if !wrote_any {
        out.push_str("_No tutor Q&A threads recorded yet._\n\n");
    }
}

fn write_notes_and_work(
    out: &mut String,
    course_dir: &Path,
    study_dir: &Path,
    rows: &[MaterialRow],
    stats: &mut NotebookExportStats,
) {
    // Tier 2: Notes.
    out.push_str("---\n\n## 9. Learner Notes [TIER 2 — HINTS ONLY]\n\n");
    out.push_str(
        "> Notes are helpful hints and summaries, NEVER authoritative over Tier 1 course/exercise sources.\n\n",
    );
    let mut wrote_notes = false;
    let study_notes = study_dir.join("notes.md");
    if study_notes.is_file() {
        out.push_str("### `study/notes.md` [TIER 2 — HINTS ONLY]\n\n");
        append_bounded_file(out, &study_notes, stats);
        out.push_str("\n\n");
        wrote_notes = true;
    }
    let mut notes_embedded = 0usize;
    for row in rows {
        if row.role != "notes" {
            continue;
        }
        if let Some(digest_rel) = row.digest_rel.as_deref() {
            if out.len() >= MAX_TOTAL_BYTES {
                stats.total_cap_hit = true;
                out.push_str(
                    "\n> _Export size cap (32 MiB) reached; remaining notes omitted._\n\n",
                );
                break;
            }
            let Ok(path) = fsutil::safe_join(study_dir, digest_rel) else {
                continue;
            };
            if path.is_file() {
                let _ = writeln!(out, "### [TIER 2 — HINTS ONLY] `{}` (digest)\n", row.path);
                append_bounded_file(out, &path, stats);
                out.push_str("\n\n");
                stats.digests_included += 1;
                wrote_notes = true;
            }
        } else if !row.path.to_ascii_lowercase().ends_with(".pdf")
            && is_text_extension(&row.path)
            && notes_embedded < MAX_NOTES_TEXT_FILES
        {
            if out.len() >= MAX_TOTAL_BYTES {
                stats.total_cap_hit = true;
                break;
            }
            let Ok(clean) = check_material_rel(&row.path) else {
                continue;
            };
            let Ok(full) = fsutil::safe_join(course_dir, clean) else {
                continue;
            };
            if let Some((text, truncated, orig_len)) = read_utf8_text_bounded(&full) {
                let _ = writeln!(
                    out,
                    "### [TIER 2 — HINTS ONLY] `{}` ({})\n",
                    row.path,
                    format_bytes(orig_len as i64)
                );
                write_fenced_text(out, &row.path, &text);
                if truncated {
                    write_truncation_notice(out, orig_len);
                    stats.truncated_items += 1;
                }
                out.push('\n');
                notes_embedded += 1;
                wrote_notes = true;
            }
        }
    }
    if !wrote_notes {
        out.push_str("_No learner notes available._\n\n");
    }

    // Tier 3: Learner Work.
    out.push_str("---\n\n## 10. Learner Work [TIER 3 — LEARNER WORK (NOT SOURCE OF TRUTH)]\n\n");
    out.push_str(
        "> **WARNING:** Everything in this section is student-produced work (answers, code, reports). It may be incomplete or WRONG. NEVER cite it as authoritative course fact; use it ONLY to review errors and suggest improvements.\n\n",
    );
    let mut wrote_work = false;
    let mut work_embedded = 0usize;
    for row in rows {
        if row.role != "work" {
            continue;
        }
        if is_text_extension(&row.path) && work_embedded < MAX_WORK_TEXT_FILES {
            if out.len() >= MAX_TOTAL_BYTES {
                stats.total_cap_hit = true;
                out.push_str(
                    "\n> _Export size cap (32 MiB) reached; remaining work files omitted._\n\n",
                );
                break;
            }
            let Ok(clean) = check_material_rel(&row.path) else {
                continue;
            };
            let Ok(full) = fsutil::safe_join(course_dir, clean) else {
                continue;
            };
            if let Some((text, truncated, orig_len)) = read_utf8_text_bounded(&full) {
                let _ = writeln!(
                    out,
                    "### `{}` ({})\n",
                    row.path,
                    format_bytes(orig_len as i64)
                );
                out.push_str(">>> BEGIN TIER 3 — LEARNER WORK (NOT SOURCE OF TRUTH)\n");
                write_fenced_text(out, &row.path, &text);
                if truncated {
                    write_truncation_notice(out, orig_len);
                    stats.truncated_items += 1;
                }
                out.push_str("<<< END TIER 3 — LEARNER WORK\n\n");
                work_embedded += 1;
                wrote_work = true;
                continue;
            }
        }
        let _ = writeln!(
            out,
            "- Skipped raw/binary or over-limit work file: `{}` ({})",
            row.path,
            format_bytes(row.size)
        );
        wrote_work = true;
    }
    if !wrote_work {
        out.push_str("_No learner work files indexed._\n\n");
    }
}

fn write_footer(out: &mut String, exported_at: &str, stats: &NotebookExportStats) {
    out.push_str("---\n\n## End of Carrel Context Dump\n\n");
    let _ = writeln!(
        out,
        "- Exported at (UTC): `{exported_at}`\n- Digests included: {}\n- Lessons included: {}\n- Reference sheets included: {}\n- Completed exam attempts included: {}\n- In-progress exam attempts excluded: {}\n- Tutor threads included: {}\n- Truncated items: {}\n- Total size cap hit: {}\n",
        stats.digests_included,
        stats.lessons_included,
        stats.references_included,
        stats.finished_attempts_included,
        stats.in_progress_attempts_excluded,
        stats.threads_included,
        stats.truncated_items,
        stats.total_cap_hit
    );
    out.push_str(
        "\n_Reminder: Tier 1 = source of truth, Tier 2 = hints only, Tier 3 = learner work/attempts/threads (never source of truth)._\n",
    );
}

fn check_material_rel(raw: &str) -> Result<&str, FsError> {
    if raw.is_empty() || raw.contains('\\') || raw.starts_with('/') {
        return Err(FsError::UnsafePath);
    }
    let first = raw.split('/').next().unwrap_or("");
    if first.eq_ignore_ascii_case("study") || first.starts_with('.') || materials::skip_dir(first) {
        return Err(FsError::UnsafePath);
    }
    fsutil::check_rel(raw)?;
    Ok(raw)
}

fn is_text_extension(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let Some((_, ext)) = lower.rsplit_once('.') else {
        return false;
    };
    matches!(
        ext,
        "md" | "txt"
            | "tex"
            | "bib"
            | "csv"
            | "tsv"
            | "json"
            | "yaml"
            | "yml"
            | "toml"
            | "xml"
            | "html"
            | "css"
            | "sql"
            | "py"
            | "rs"
            | "go"
            | "java"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "js"
            | "ts"
            | "ex"
            | "exs"
            | "sh"
            | "makefile"
            | "mk"
            | "r"
            | "ocaml"
            | "ml"
            | "mli"
            | "scala"
            | "kt"
            | "vue"
    )
}

fn append_bounded_file(out: &mut String, path: &Path, stats: &mut NotebookExportStats) {
    if out.len() >= MAX_TOTAL_BYTES {
        stats.total_cap_hit = true;
        out.push_str("_Skipped: export size cap (32 MiB) reached._");
        return;
    }
    match read_utf8_text_bounded(path) {
        Some((text, truncated, orig_len)) => {
            out.push_str(text.trim_end());
            out.push('\n');
            if truncated {
                write_truncation_notice(out, orig_len);
                stats.truncated_items += 1;
            }
        }
        None => out.push_str("_Skipped: unreadable or binary file._\n"),
    }
}

/// Read up to `MAX_SINGLE_TEXT_BYTES` from a regular file. Rejects files containing NUL bytes.
fn read_utf8_text_bounded(path: &Path) -> Option<(String, bool, usize)> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let orig_len = meta.len() as usize;
    let mut file = File::open(path).ok()?;
    let to_read = orig_len.min(MAX_SINGLE_TEXT_BYTES);
    let mut buf = vec![0u8; to_read];
    let read = file.read(&mut buf).ok()?;
    buf.truncate(read);
    if buf.contains(&0) {
        return None;
    }
    let truncated = orig_len > read;
    // Strip UTF-8 BOM if present.
    let slice = buf.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&buf);
    let text = match std::str::from_utf8(slice) {
        Ok(s) => s.to_owned(),
        Err(err) if truncated => {
            let valid_up_to = err.valid_up_to();
            String::from_utf8_lossy(&slice[..valid_up_to]).into_owned()
        }
        Err(_) => String::from_utf8_lossy(slice).into_owned(),
    };
    Some((text, truncated, orig_len))
}

fn write_truncation_notice(out: &mut String, orig_len: usize) {
    let _ = writeln!(
        out,
        "\n[... truncated at {}; original size: {} ...]",
        format_bytes(MAX_SINGLE_TEXT_BYTES as i64),
        format_bytes(orig_len as i64)
    );
}

fn write_fenced_text(out: &mut String, path: &str, text: &str) {
    let ext = path
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    let fence = if text.contains("```") { "````" } else { "```" };
    let _ = writeln!(out, "{fence}{ext}");
    out.push_str(text);
    if !text.ends_with('\n') {
        out.push('\n');
    }
    let _ = writeln!(out, "{fence}");
}

fn format_bilingual_text(value: &Value, primary: &str) -> String {
    match value {
        Value::String(s) => s.trim().to_owned(),
        Value::Object(map) => {
            let mut parts: Vec<String> = Vec::new();
            let mut seen = BTreeSet::new();
            let mut push_lang = |lang: &str| {
                if let Some(s) = map.get(lang).and_then(Value::as_str).map(str::trim)
                    && !s.is_empty()
                    && seen.insert(lang.to_owned())
                {
                    parts.push(format!("{s} [{lang}]"));
                }
            };
            if !primary.is_empty() {
                push_lang(primary);
            }
            push_lang("fr");
            push_lang("en");
            for (k, v) in map {
                if !seen.contains(k)
                    && let Some(s) = v.as_str().map(str::trim)
                    && !s.is_empty()
                {
                    parts.push(format!("{s} [{k}]"));
                }
            }
            parts.join(" / ")
        }
        Value::Null => String::new(),
        other => compact_value(other, 600),
    }
}

fn pretty_learner_answer(value: &Value) -> String {
    if value.is_null() {
        return "_(no answer)_".to_owned();
    }
    if let Some(s) = value.as_str() {
        let trimmed = s.trim();
        return if trimmed.is_empty() {
            "_(empty)_".to_owned()
        } else {
            truncate_chars(trimmed, MAX_FIELD_CHARS)
        };
    }
    let rendered = serde_json::to_string_pretty(value)
        .unwrap_or_else(|_| compact_value(value, MAX_FIELD_CHARS));
    truncate_chars(&rendered, MAX_FIELD_CHARS)
}

fn compact_value(value: &Value, max_chars: usize) -> String {
    let raw = match value {
        Value::String(s) => s.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    };
    truncate_chars(&raw, max_chars)
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected} [truncated]")
    } else {
        collected
    }
}

fn format_bytes(bytes: i64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn escape_md_cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_course(root: &Path, id: &str, restricted: bool) -> std::path::PathBuf {
        let course = root.join(id);
        let study = course.join("study");
        fs::create_dir_all(study.join("digest")).unwrap();
        fs::create_dir_all(study.join("lessons/0001-intro")).unwrap();
        fs::create_dir_all(study.join("reference")).unwrap();
        fs::create_dir_all(study.join("records")).unwrap();
        fs::create_dir_all(study.join("exam/attempts")).unwrap();
        fs::write(
            study.join("course.json"),
            serde_json::json!({
                "title": "Distributed Systems",
                "short": "AR",
                "languages": ["fr", "en"],
                "primary_language": "en",
                "mode": "materials",
                "restricted": restricted,
                "level": "M1"
            })
            .to_string(),
        )
        .unwrap();
        course
    }

    #[test]
    fn safe_filename_strips_unsafe_characters() {
        assert_eq!(
            safe_filename("Cloud Fundamentals", ExportFormat::Txt),
            "cloud-fundamentals-notebooklm.txt"
        );
        assert_eq!(
            safe_filename("GDGE", ExportFormat::Md),
            "gdge-notebooklm.md"
        );
        assert_eq!(
            safe_filename("///", ExportFormat::Txt),
            "course-notebooklm.txt"
        );
    }

    #[test]
    fn format_parser_defaults_to_txt_and_rejects_unknown() {
        assert_eq!(ExportFormat::parse(None).unwrap(), ExportFormat::Txt);
        assert_eq!(ExportFormat::parse(Some("")).unwrap(), ExportFormat::Txt);
        assert_eq!(ExportFormat::parse(Some("md")).unwrap(), ExportFormat::Md);
        assert!(ExportFormat::parse(Some("pdf")).is_err());
    }

    #[test]
    fn refuses_restricted_course_from_course_json_and_carrel_json() {
        let tmp = tempfile::tempdir().unwrap();
        setup_course(tmp.path(), "SEC", true);
        let lib = Library::open(tmp.path()).unwrap();
        assert!(matches!(
            export_course_notebook(&lib, tmp.path(), "SEC", ExportFormat::Txt),
            Err(NotebookExportError::Restricted)
        ));

        let tmp2 = tempfile::tempdir().unwrap();
        setup_course(tmp2.path(), "SSI", false);
        fs::write(
            tmp2.path().join("carrel.json"),
            r#"{"restricted_folders":["SSI"]}"#,
        )
        .unwrap();
        let lib2 = Library::open(tmp2.path()).unwrap();
        assert!(matches!(
            export_course_notebook(&lib2, tmp2.path(), "SSI", ExportFormat::Txt),
            Err(NotebookExportError::Restricted)
        ));
    }

    #[test]
    fn exports_full_tiered_context_and_excludes_in_progress_secrets() {
        let tmp = tempfile::tempdir().unwrap();
        let course = setup_course(tmp.path(), "GDGE", false);
        let study = course.join("study");

        fs::write(
            course.join("notes.txt"),
            "Remember 2PC blocks on coordinator crash",
        )
        .unwrap();
        fs::write(
            course.join("tp1-answer.py"),
            "def broken_solution(): return 42\n",
        )
        .unwrap();
        fs::write(course.join("slides.pdf"), b"%PDF-1.4 binary").unwrap();
        fs::write(
            study.join("materials.json"),
            serde_json::json!({
                "version": 1,
                "rules": [
                    {"path": "slides.pdf", "role": "course", "by": "learner"},
                    {"path": "notes.txt", "role": "notes", "by": "learner"},
                    {"path": "tp1-answer.py", "role": "work", "by": "learner"}
                ],
                "files": {
                    "slides.pdf": {"size": 15, "first_seen": "2026-01-01", "planned": true},
                    "notes.txt": {"size": 38, "first_seen": "2026-01-01", "planned": false},
                    "tp1-answer.py": {"size": 32, "first_seen": "2026-01-01", "planned": false}
                },
                "scanned": "2026-01-01"
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            study.join("digest/slides.pdf.md"),
            "# slides.pdf\n\n## p. 1\n- Validation a deux phases (2PC)\n",
        )
        .unwrap();
        fs::write(
            study.join("digest/index.json"),
            r#"{"slides.pdf":{"pages":12,"model":"local"}}"#,
        )
        .unwrap();
        fs::write(study.join("mission.md"), "## Goal\nPass GDGE exam.\n").unwrap();
        fs::write(
            study.join("syllabus.json"),
            serde_json::json!({
                "modules": [{
                    "id": "tx",
                    "title": {"en": "Transactions", "fr": "Transactions distribuées"},
                    "lessons": [{
                        "id": "0001-intro",
                        "title": {"en": "2PC", "fr": "Validation à deux phases"},
                        "concepts": ["2pc"]
                    }]
                }]
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            study.join("glossary.json"),
            serde_json::json!({
                "terms": [{
                    "id": "2pc",
                    "term": {"fr": "validation à deux phases", "en": "two-phase commit"},
                    "definition": {"en": "Atomic commit protocol"},
                    "source": "slides.pdf p.1"
                }]
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            study.join("lessons/0001-intro/lesson.json"),
            r#"{"id":"0001-intro","title":{"en":"2PC","fr":"Validation à deux phases"}}"#,
        )
        .unwrap();
        fs::write(
            study.join("lessons/0001-intro/lesson.en.md"),
            "# Two-Phase Commit\n\nCoordinator sends PREPARE.\n",
        )
        .unwrap();
        fs::write(
            study.join("lessons/0001-intro/progress.json"),
            r#"{"status":"done","quiz":{"q1":{"answer":1,"correct":false}}}"#,
        )
        .unwrap();
        fs::write(
            study.join("lessons/0001-intro/threads.json"),
            r#"{"threads":[{"id":"t1","kind":"ask","status":"answered","lang":"en","messages":[{"role":"learner","text":"Is 2PC non-blocking?","at":"2026-01-02"},{"role":"tutor","text":"No, it blocks if coordinator crashes.","at":"2026-01-02"}]}]}"#,
        )
        .unwrap();
        fs::write(
            study.join("reference/cheatsheet.en.md"),
            "# Cheatsheet\n\n2PC = blocking.\n",
        )
        .unwrap();
        fs::write(
            study.join("records/0001-mistake.md"),
            "# 0001 Confuses 2PC with 3PC\nDate: 2026-01-02\n",
        )
        .unwrap();
        fs::write(
            study.join("exam/bank.json"),
            serde_json::json!({
                "topics": [{"id": "tx", "title": {"en": "Transactions"}}],
                "concepts": [{
                    "id": "2pc",
                    "topic": "tx",
                    "title": {"en": "2PC"},
                    "variants": [{
                        "id": "v1",
                        "format": "short",
                        "prompt": {"en": "Explain 2PC blocking"},
                        "model_answer": {"en": "SECRET_BANK_MODEL_ANSWER"},
                        "key": "SECRET_BANK_KEY",
                        "oracle": "SECRET_ORACLE",
                        "tests": ["SECRET_TEST"]
                    }]
                }]
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            study.join("exam/progress.json"),
            r#"{"concepts":{"2pc":{"box":1,"reps":2,"stability":3.2,"difficulty":6.5,"lapses":1,"seen":3,"confident_error":true,"due":"2020-01-01","history":[{"r":0.25}]}}}"#,
        )
        .unwrap();
        fs::write(
            study.join("exam/attempts/a-finished.json"),
            serde_json::json!({
                "id": "a-finished",
                "kind": "exam",
                "mode": "online",
                "status": "graded",
                "created": "2026-01-01T10:00:00Z",
                "finished": "2026-01-01T10:30:00Z",
                "score": {"pts": 1.0, "max": 4.0, "on20": 5.0, "pending_items": 0},
                "items": [{
                    "n": 1,
                    "concept": "2pc",
                    "points": 4.0,
                    "q": {"prompt": {"en": "Explain 2PC blocking"}},
                    "answer": "WRONG_STUDENT_ANSWER_2PC_NEVER_BLOCKS",
                    "grading": {"status": "graded", "pts": 1.0, "max": 4.0, "feedback": "Incorrect: 2PC blocks."}
                }]
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            study.join("exam/attempts/a-active.json"),
            serde_json::json!({
                "id": "a-active",
                "status": "in_progress",
                "items": [{
                    "n": 1,
                    "concept": "2pc",
                    "q": {"prompt": "ACTIVE_PROMPT_LEAK", "key": "ACTIVE_KEY_LEAK", "rubric": [{"point": "ACTIVE_RUBRIC_LEAK"}], "model_answer": "ACTIVE_MODEL_LEAK", "explanation": "ACTIVE_EXPLANATION_LEAK", "oracle": "ACTIVE_ORACLE_LEAK", "tests": ["ACTIVE_TEST_LEAK"]},
                    "answer": "ACTIVE_LEARNER_DRAFT"
                }]
            })
            .to_string(),
        )
        .unwrap();

        let lib = Library::open(tmp.path()).unwrap();
        let result = export_course_notebook(&lib, tmp.path(), "GDGE", ExportFormat::Txt).unwrap();

        assert_eq!(result.filename, "gdge-notebooklm.txt");
        assert_eq!(result.content_type, "text/plain; charset=utf-8");
        assert_eq!(result.stats.in_progress_attempts_excluded, 1);
        assert_eq!(result.stats.finished_attempts_included, 1);
        assert_eq!(result.stats.digests_included, 1);
        assert_eq!(result.stats.lessons_included, 1);
        assert_eq!(result.stats.references_included, 1);
        assert_eq!(result.stats.threads_included, 1);

        let text = &result.content;
        // Trust tier framing present.
        assert!(text.contains("TIER 1 — SOURCE OF TRUTH"));
        assert!(text.contains("TIER 1B — GENERATED ASSESSMENT BANK"));
        assert!(
            text.contains(
                "Secret fields omitted because an exam attempt is currently in progress."
            )
        );
        assert!(text.contains("TIER 2 — HINTS ONLY"));
        assert!(text.contains("TIER 3 — LEARNER WORK (NOT SOURCE OF TRUTH!)"));
        assert!(text.contains("Validation a deux phases (2PC)"));
        assert!(text.contains("validation à deux phases"));
        assert!(text.contains("Remember 2PC blocks on coordinator crash"));
        assert!(text.contains("def broken_solution(): return 42"));
        assert!(text.contains("WRONG_STUDENT_ANSWER_2PC_NEVER_BLOCKS"));
        assert!(text.contains("BEGIN TIER 3 — LEARNER ANSWER"));
        assert!(text.contains("Is 2PC non-blocking?"));
        assert!(text.contains("confident_error"));

        // Zero secrets leaked from in-progress attempt OR bank while attempt is active.
        for leak in [
            "ACTIVE_PROMPT_LEAK",
            "ACTIVE_KEY_LEAK",
            "ACTIVE_RUBRIC_LEAK",
            "ACTIVE_MODEL_LEAK",
            "ACTIVE_EXPLANATION_LEAK",
            "ACTIVE_ORACLE_LEAK",
            "ACTIVE_TEST_LEAK",
            "ACTIVE_LEARNER_DRAFT",
            "SECRET_BANK_MODEL_ANSWER",
            "SECRET_BANK_KEY",
            "SECRET_ORACLE",
            "SECRET_TEST",
        ] {
            assert!(!text.contains(leak), "leaked secret token: {leak}");
        }
    }

    #[test]
    fn includes_bank_answers_when_no_attempt_is_in_progress() {
        let tmp = tempfile::tempdir().unwrap();
        let course = setup_course(tmp.path(), "AR", false);
        fs::write(
            course.join("study/exam/bank.json"),
            serde_json::json!({
                "topics": [{"id": "t1", "title": "Lamport"}],
                "concepts": [{
                    "id": "clocks",
                    "topic": "t1",
                    "title": "Logical Clocks",
                    "variants": [{
                        "id": "v1",
                        "format": "short",
                        "prompt": "Define happens-before",
                        "model_answer": "Strict partial order",
                        "explanation": "Lamport 1978"
                    }]
                }]
            })
            .to_string(),
        )
        .unwrap();

        let lib = Library::open(tmp.path()).unwrap();
        let result = export_course_notebook(&lib, tmp.path(), "AR", ExportFormat::Md).unwrap();
        assert_eq!(result.filename, "ar-notebooklm.md");
        assert_eq!(result.content_type, "text/markdown; charset=utf-8");
        assert!(result.content.contains("Strict partial order"));
        assert!(result.content.contains("Lamport 1978"));
    }
}
