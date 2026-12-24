//! Progress, exams, tutor threads, notes and the learner's own work.

use super::data::{FsrsRow, FsrsSummary, MaterialRow, read_json_opt};
use super::text::{
    append_bounded_file, check_material_rel, compact_value, format_bilingual_text, format_bytes,
    is_text_extension, pretty_learner_answer, read_utf8_text_bounded, truncate_chars,
    write_fenced_text, write_truncation_notice,
};
use super::{
    MAX_FIELD_CHARS, MAX_NOTES_TEXT_FILES, MAX_TOTAL_BYTES, MAX_WORK_TEXT_FILES,
    NotebookExportStats,
};
use crate::fsutil;
use crate::library::first_heading;
use crate::model::Course;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

#[allow(clippy::too_many_arguments)]
pub(super) fn write_progress_and_records(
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

pub(super) fn write_exam_section(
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

pub(super) fn write_bank_variant(out: &mut String, variant: &Value, primary: &str) {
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

pub(super) fn write_tutor_threads(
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

pub(super) fn write_notes_and_work(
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

pub(super) fn write_footer(out: &mut String, exported_at: &str, stats: &NotebookExportStats) {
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
