//! Header, material manifest, mission, syllabus, glossary, lessons and course sources.

use super::data::{FsrsSummary, MaterialRow, read_json_opt, trust_tier_label};
use super::text::{
    append_bounded_file, check_material_rel, compact_value, escape_md_cell, format_bilingual_text,
    format_bytes, is_text_extension, read_utf8_text_bounded, write_fenced_text,
    write_truncation_notice,
};
use super::{MAX_SOURCE_TEXT_FILES, MAX_TOTAL_BYTES, NotebookExportStats};
use crate::fsutil;
use crate::materials::{self, MaterialsState};
use crate::model::{Course, Syllabus};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

#[allow(clippy::too_many_arguments)]
pub(super) fn write_header_and_contract(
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

pub(super) fn write_material_manifest(
    out: &mut String,
    materials: &MaterialsState,
    rows: &[MaterialRow],
) {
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

pub(super) fn write_mission_and_syllabus(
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

pub(super) fn write_glossary(out: &mut String, glossary: Option<&Value>, primary: &str) {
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

pub(super) fn write_tier1_sources(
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

pub(super) fn write_lessons_and_references(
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
