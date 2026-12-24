//! Exam jobs: grading attempts and verifying the oracles of a new bank.

use crate::jobs::provider::ProviderReply;
use crate::jobs::queue::JobRuntime;
use crate::jobs::store::{Job, JobResult};
use crate::{agent, digest, exam, fsutil};
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;

const MAX_GRADE_SOURCE_BYTES: usize = 32_000;

impl JobRuntime {
    pub(super) fn exam_store(&self, course_id: &str) -> Result<exam::Store, String> {
        if !fsutil::valid_name(course_id) {
            return Err("unknown course".to_owned());
        }
        let course = self
            .state
            .library()
            .course(course_id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "unknown course".to_owned())?;
        let root_display = self.state.library_root_display();
        let course_dir = fsutil::safe_join(Path::new(&root_display), course_id)
            .map_err(|error| error.to_string())?;
        let bank_dir = course_dir.join("study").join("exam");
        Ok(exam::Store::new(
            bank_dir,
            course_id.to_owned(),
            course.primary_language,
        ))
    }

    /// Grade an attempt without AI when every item allows it. Returns the number
    /// of items graded, or `None` when a provider is still needed.
    pub(super) fn grade_without_ai(
        &self,
        job: &mut Job,
        store: &exam::Store,
        attempt_id: &str,
    ) -> Option<i64> {
        if self.provider.is_offline() || store.load_attempt(attempt_id).ok()?.mode == "paper" {
            return None;
        }
        let (updated, graded) = store.grade_locally(attempt_id).ok()?;
        if exam::grading::has_pending(&updated) {
            return None;
        }
        job.result = Some(JobResult {
            summary: if graded > 0 {
                format!("Graded {graded} item(s) locally")
            } else {
                "Already graded".to_owned()
            },
            changed: Vec::new(),
        });
        Some(graded)
    }

    /// Apply the grader's structured output. Returns its summary.
    pub(super) fn apply_exam_grade(
        &self,
        job: &mut Job,
        attempt_id: &str,
        reply: &ProviderReply,
    ) -> Result<String, String> {
        let store = self.exam_store(&job.course)?;
        let applied = parse_grade(reply).and_then(|output| {
            exam::apply_grades(&store, attempt_id, &output)
                .map(|applied| (output.summary, applied.missing))
                .map_err(|error| format!("invalid grading output: {error}"))
        });
        let (summary, missing) = match applied {
            Ok(applied) => applied,
            Err(message) => {
                let _ = store.mark_grading_error(attempt_id, &message);
                self.publish_changed(job, &[], true);
                return Err(message);
            }
        };
        if !missing.is_empty() {
            self.publish_changed(job, &[], true);
            return Err(format!("the grader skipped items {missing:?}"));
        }
        Ok(summary)
    }

    /// Run the bank's oracles in the sandbox when the learner enabled it.
    pub(super) fn verify_bank(&self, job: &mut Job, study_dir: &Path) -> Result<(), String> {
        let enabled = crate::config::Config::load()
            .settings
            .get("practical_runner_enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let bank_path = study_dir.join("exam").join("bank.json");
        if !enabled || !bank_path.is_file() {
            return Ok(());
        }
        let report = crate::library::exam_bank::verify_bank_oracles(
            &bank_path,
            self.state.sandbox().as_ref(),
        );
        if report.checked > 0 || report.skipped > 0 {
            let kind = if report.failures.is_empty() {
                "info"
            } else {
                "error"
            };
            self.push_log(
                job,
                kind,
                &format!(
                    "Oracle verification: {}/{} passed, {} skipped",
                    report.passed, report.checked, report.skipped
                ),
            );
        }
        if report.failures.is_empty() {
            return Ok(());
        }
        for f in &report.failures {
            self.push_log(
                job,
                "error",
                &format!("{} ({}): {}", f.variant_id, f.scope, f.reason),
            );
        }
        let names: Vec<String> = report
            .failures
            .iter()
            .map(|f| format!("{} ({})", f.variant_id, f.scope))
            .collect();
        Err(format!(
            "oracle verification failed for: {}",
            names.join(", ")
        ))
    }
}

fn parse_grade(reply: &ProviderReply) -> Result<exam::GradeOutput, String> {
    let raw = reply
        .structured
        .as_ref()
        .ok_or("the grader returned no structured output")?;
    if raw.get("items").is_none_or(Value::is_null) {
        return Err("invalid grading output: no items".to_owned());
    }
    exam::from_codex_grade(raw).map_err(|error| format!("invalid grading output: {error}"))
}

pub(super) fn grade_is_single(pa: &exam::PendingAttempt) -> bool {
    !pa.needs_transcription && pa.items.iter().all(|it| it.contest.is_none())
}

pub(super) fn grade_sources(
    course_dir: &Path,
    pa: &exam::PendingAttempt,
) -> Option<agent::prompt::Doc> {
    let study_dir = course_dir.join("study");
    let course_base = course_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let mut seen = HashSet::new();
    let mut out = String::new();
    for item in &pa.items {
        for raw_ref in &item.sources {
            let Some((file, from, to)) = digest::source_pages(raw_ref) else {
                continue;
            };
            let key = format!("{file}#{from}-{to}");
            if !seen.insert(key) {
                continue;
            }
            let stripped = file
                .strip_prefix(&format!("{course_base}/"))
                .unwrap_or(&file);
            for cand in [file.as_str(), stripped] {
                let text = digest::pages(&study_dir, cand, from, to);
                if !text.is_empty() {
                    if out.len() + text.len() <= MAX_GRADE_SOURCE_BYTES {
                        out.push_str(&format!("### {cand} p. {from}-{to}\n\n{text}\n\n"));
                    }
                    break;
                }
            }
        }
    }
    (!out.is_empty()).then(|| agent::prompt::Doc {
        title: "Course pages the items cite".to_owned(),
        body: out,
    })
}
