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
use crate::library::Library;
use crate::materials::{self};
use crate::timeutil;
use std::path::Path;
use thiserror::Error;

mod course_sections;
mod data;
mod learner_sections;
mod text;

use course_sections::{
    write_glossary, write_header_and_contract, write_lessons_and_references,
    write_material_manifest, write_mission_and_syllabus, write_tier1_sources,
};
use data::{
    build_material_rows, collect_lesson_order, count_lesson_statuses, extract_concept_titles,
    load_attempts_safe, load_lesson_progress_map, read_json_opt, summarize_fsrs,
};
use learner_sections::{
    write_exam_section, write_footer, write_notes_and_work, write_progress_and_records,
    write_tutor_threads,
};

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

#[cfg(test)]
mod tests;
