//! Provider-backed job execution for the five supported job kinds.
//! Jobs run inline in `enqueue` so offline tests need no background task.
// Included by #[path] in contract tests where most helpers stay unused.
#![allow(dead_code)]

use crate::api::event_hub::EventHub;
use crate::api::jobs::{
    Job, JobExecutor, JobLogEntry, JobResult, JobStore, JobUsage, changed_parts, new_job_id,
    now_iso, param_str,
};
use crate::app::AppState;
use serde_json::{Value, json};
use std::sync::Arc;

const MAX_LOG_ENTRIES: usize = 2000;
const MAX_LOG_TEXT_CHARS: usize = 4000;
const MAX_OUTPUT_CHARS: usize = 64 * 1024;

/// Inline prompt per supported kind. No placeholders: there is no template
/// engine here, so an unknown `{{...}}` can never survive interpolation.
pub fn prompt_for(kind: &str) -> Option<&'static str> {
    match kind {
        "exam.grade" => Some(
            "Grade this exam attempt against its rubric. Return structured grades for every item and a short summary.",
        ),
        "bank.build" => Some(
            "Build exam questions covering the course concepts named in the task. Return the questions with their rubrics.",
        ),
        "diagram.redraw" => Some(
            "Redraw the requested diagram as a self-contained semantic SVG with preserved labels.",
        ),
        "text.polish" => Some(
            "Improve grammar and clarity of the draft while preserving every meaning and fact. Return only the revised text.",
        ),
        "icon.generate" => Some(
            "Design a crisp, minimal monochrome 24x24 SVG icon for the course. Return only the SVG markup.",
        ),
        "thread.answer" => Some(
            "Answer the learner's question about this lesson using the lesson material. Return only the answer.",
        ),
        _ => None,
    }
}

#[derive(Clone, Debug)]
pub struct ProviderRequest {
    pub kind: String,
    pub prompt: String,
    pub course: String,
}

#[derive(Clone, Debug)]
pub struct ProviderLog {
    pub kind: String,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct ProviderReply {
    pub text: String,
    pub structured: Option<Value>,
    pub logs: Vec<ProviderLog>,
    pub usage: JobUsage,
    /// Study paths the provider reports as changed, mirrored into `JobResult`.
    pub changed: Vec<String>,
}

/// Seam for a provider CLI adapter. No process is spawned here.
pub trait ProviderCli: Send + Sync {
    fn run(&self, request: ProviderRequest) -> Result<ProviderReply, String>;
}

/// Fixed summary returned by the production runtime; no CLI is ever invoked.
pub const OFFLINE_SUMMARY: &str = "Offline job completed; no provider CLI was run.";

/// Deterministic provider for production `serve`: one info log, zero usage.
pub struct OfflineProvider;

impl ProviderCli for OfflineProvider {
    fn run(&self, _request: ProviderRequest) -> Result<ProviderReply, String> {
        Ok(ProviderReply {
            text: OFFLINE_SUMMARY.to_owned(),
            structured: None,
            logs: vec![ProviderLog {
                kind: "info".to_owned(),
                text: OFFLINE_SUMMARY.to_owned(),
            }],
            usage: JobUsage::default(),
            changed: Vec::new(),
        })
    }
}

pub struct JobRuntime {
    state: AppState,
    store: JobStore,
    events: Arc<EventHub>,
    provider: Arc<dyn ProviderCli>,
}

impl JobRuntime {
    pub fn new(
        state: AppState,
        store: JobStore,
        events: Arc<EventHub>,
        provider: Arc<dyn ProviderCli>,
    ) -> Self {
        Self {
            state,
            store,
            events,
            provider,
        }
    }

    fn publish_job(&self, job: &Job) {
        let mut snapshot = job.clone();
        snapshot.log = None;
        self.events
            .publish(json!({ "type": "job", "job": snapshot }));
    }

    /// Go's `publishChanged`: provider paths mapped by `ChangedParts`, then the
    /// kind overlay from `job.params["lesson"]`, deduped by first-seen pair.
    fn publish_changed(&self, job: &Job, changed: &[String], exam_written: bool) {
        let mut parts = changed_parts(changed);
        let lesson = param_str(&job.params, "lesson").to_owned();
        match job.kind.as_str() {
            "thread.answer" => parts.push(("threads".to_owned(), lesson)),
            "exam.grade" => parts.push(("exam".to_owned(), String::new())),
            "diagram.redraw" => parts.push(("lesson".to_owned(), lesson)),
            _ => {}
        }
        if exam_written {
            parts.push(("exam".to_owned(), String::new()));
        }
        let mut seen: Vec<(String, String)> = Vec::new();
        for part in parts {
            if seen.contains(&part) {
                continue;
            }
            seen.push(part.clone());
            let mut event = json!({
                "type": "changed",
                "course": job.course,
                "what": part.0,
            });
            if !part.1.is_empty() {
                event["id"] = json!(part.1);
            }
            self.events.publish(event);
        }
    }

    /// Persist the provider result on the tutor thread; events stay in `publish_changed`.
    fn finish_thread(&self, job: &Job, result: Result<&str, &str>) {
        if job.kind != "thread.answer" {
            return;
        }
        let lesson = param_str(&job.params, "lesson");
        let thread = param_str(&job.params, "thread");
        let learner = param_str(&job.params, "learner");
        if lesson.is_empty() || thread.is_empty() {
            return;
        }
        if let Err(error) = crate::api::content_routes::interactions::finish_thread(
            &self.state,
            &job.course,
            lesson,
            thread,
            learner,
            &job.id,
            result,
        ) {
            tracing::warn!(job_id = %job.id, error = ?error, "could not finish tutor thread");
        }
    }

    fn save(&self, job: &Job) {
        if self
            .store
            .update(&job.id, |stored| *stored = job.clone())
            .is_none()
        {
            tracing::warn!(job_id = %job.id, "job record disappeared while updating");
        }
    }

    fn push_log(&self, job: &mut Job, kind: &str, text: &str) {
        let entry = JobLogEntry {
            t: now_iso(),
            kind: kind.to_owned(),
            text: clip(text, MAX_LOG_TEXT_CHARS),
        };
        let log = job.log.get_or_insert_with(Vec::new);
        log.push(entry.clone());
        if log.len() > MAX_LOG_ENTRIES {
            log.drain(..log.len() - MAX_LOG_ENTRIES);
        }
        self.events
            .publish(json!({ "type": "job.log", "id": job.id, "entry": entry }));
    }

    /// Returns whether the exam bank was written, so `enqueue` can publish the
    /// extra `changed(exam)` part alongside the thread change.
    fn run(&self, job: &mut Job) -> Result<bool, String> {
        let Some(prompt) = prompt_for(&job.kind) else {
            return Err(format!("unsupported job type \"{}\"", job.kind));
        };
        let course = self
            .state
            .library()
            .course(&job.course)
            .map_err(|error| format!("course lookup failed: {error}"))?
            .ok_or_else(|| "unknown course".to_owned())?;
        if course.restricted {
            return Err("restricted courses cannot run AI jobs".to_owned());
        }
        let mut reply = match self.provider.run(ProviderRequest {
            kind: job.kind.clone(),
            prompt: prompt.to_owned(),
            course: job.course.clone(),
        }) {
            Ok(reply) => reply,
            // Go defers publishChanged once the provider returns, even on error.
            Err(error) => {
                self.finish_thread(job, Err(error.as_str()));
                self.publish_changed(job, &[], false);
                return Err(error);
            }
        };
        for entry in std::mem::take(&mut reply.logs) {
            self.push_log(job, &entry.kind, &entry.text);
        }

        let mut exam_written = false;
        if job.kind == "thread.answer" {
            if let Some(topic) = need_request(&reply.text).map(str::to_owned) {
                self.push_log(
                    job,
                    "info",
                    &format!("The tutor asked for course pages about: {topic}"),
                );
                // shortcut: no course-page search/BM25 yet; Go's no-pages prompt stands in for it.
                let retry_prompt = no_pages_prompt(&topic);
                let retry = match self.provider.run(ProviderRequest {
                    kind: job.kind.clone(),
                    prompt: retry_prompt,
                    course: job.course.clone(),
                }) {
                    Ok(retry) => retry,
                    Err(error) => {
                        job.usage = Some(reply.usage);
                        self.finish_thread(job, Err(error.as_str()));
                        self.publish_changed(job, &[], false);
                        return Err(error);
                    }
                };
                add_usage(&mut reply.usage, retry.usage);
                for entry in retry.logs {
                    self.push_log(job, &entry.kind, &entry.text);
                }
                reply.changed.extend(retry.changed);
                if need_again(&retry.text) {
                    let error =
                        "the tutor asked for more pages twice instead of answering".to_owned();
                    job.usage = Some(reply.usage);
                    self.finish_thread(job, Err(error.as_str()));
                    self.publish_changed(job, &[], false);
                    return Err(error);
                }
                reply.text = retry.text;
            }

            let (text, misconceptions) = take_misconceptions(&reply.text);
            if !misconceptions.is_empty() {
                let recorded = crate::api::exam::store_for(&self.state, &job.course)
                    .map_err(|error| {
                        let message = match error {
                            crate::api::ApiError::Fs(error) => error.to_string(),
                            crate::api::ApiError::NotFound(message) => message.to_owned(),
                            crate::api::ApiError::BadRequest(message)
                            | crate::api::ApiError::TooLarge(message) => message,
                        };
                        format!("recording misconceptions: {message}")
                    })
                    .and_then(|store| {
                        store
                            .add_misconceptions(&misconceptions)
                            .map_err(|error| format!("recording misconceptions: {error}"))
                    });
                match recorded {
                    Ok(0) => {}
                    Ok(n) => {
                        self.push_log(
                            job,
                            "info",
                            &format!("Recorded {n} misconception(s) in the exam bank"),
                        );
                        exam_written = true;
                    }
                    Err(error) => self.push_log(job, "error", &error),
                }
            }
            reply.text = text;
        }
        // shortcut: no diagram fence extraction/rendering yet; fenced blocks stay as plain text.

        let answer = reply.text.clone();
        let changed = reply.changed;
        let summary = if answer.trim().is_empty() {
            reply
                .structured
                .map(|value| value.to_string())
                .unwrap_or_default()
        } else {
            answer.clone()
        };
        self.finish_thread(job, Ok(answer.as_str()));
        job.result = Some(JobResult {
            summary: clip(&summary, MAX_OUTPUT_CHARS),
            changed,
        });
        job.usage = Some(reply.usage);
        Ok(exam_written)
    }
}

impl JobExecutor for JobRuntime {
    fn enqueue(&self, mut job: Job) -> Job {
        job.id = new_job_id();
        job.status = "queued".to_owned();
        job.created = now_iso();
        job.log = Some(Vec::new());
        self.store.insert(job.clone());
        self.publish_job(&job);
        tracing::info!(
            job_id = %job.id,
            job_type = %job.kind,
            course = %job.course,
            "job queued"
        );

        job.status = "running".to_owned();
        job.started = Some(now_iso());
        self.save(&job);
        self.publish_job(&job);

        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.run(&mut job)));
        let mut exam_written = false;
        let failure = match outcome {
            Ok(Ok(wrote)) => {
                exam_written = wrote;
                None
            }
            Ok(Err(error)) => Some(error),
            Err(_) => Some("job panicked".to_owned()),
        };
        if let Some(error) = failure {
            job.status = "failed".to_owned();
            job.error = Some(error.clone());
            self.push_log(&mut job, "error", &error);
            tracing::warn!(job_id = %job.id, job_type = %job.kind, error = %error, "job failed");
        } else {
            job.status = "done".to_owned();
            tracing::info!(job_id = %job.id, job_type = %job.kind, "job finished");
        }
        job.finished = Some(now_iso());
        super::analytics::record_job_event(&job);
        self.save(&job);
        if let Some(result) = &job.result {
            self.publish_changed(&job, &result.changed, exam_written);
        }
        self.publish_job(&job);
        job
    }
}

fn clip(text: &str, max: usize) -> String {
    let mut chars = text.chars();
    let mut out: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

/// Go's `needRe` plus its single-line guard: only a whole trimmed reply is a request.
fn need_request(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    if trimmed.contains('\n') {
        return None;
    }
    let topic = trimmed.strip_prefix("NEED:")?.trim();
    (!topic.is_empty()).then_some(topic)
}

/// Go's second check has no single-line guard: any NEED marker fails the retry.
fn need_again(text: &str) -> bool {
    text.trim().contains("NEED:")
}

/// Mirrors Go's `needPrompt` when no course page can be found.
fn no_pages_prompt(topic: &str) -> String {
    format!(
        "No course page matches {topic:?}. Answer the learner now from what you have, and say what the course does not cover. NEED is no longer available."
    )
}

/// Go's `takeMisconceptions`: strip whole marker lines and collect their fields.
fn take_misconceptions(text: &str) -> (String, Vec<(String, String)>) {
    let mut kept = String::with_capacity(text.len());
    let mut found = Vec::new();
    for line in text.split_inclusive('\n') {
        let body = line.strip_suffix('\n').unwrap_or(line);
        if let Some((concept, detail)) = misconception_line(body) {
            found.push((concept.to_owned(), detail.to_owned()));
        } else {
            kept.push_str(line);
        }
    }
    (kept.trim().to_owned(), found)
}

fn misconception_line(line: &str) -> Option<(&str, &str)> {
    let line = line.strip_suffix('\r').unwrap_or(line);
    let rest = line
        .trim_start_matches(|c: char| c == ' ' || c == '\t')
        .strip_prefix("MISCONCEPTION")?;
    if !rest
        .as_bytes()
        .first()
        .is_some_and(|byte| *byte == b' ' || *byte == b'\t')
    {
        return None;
    }
    let rest = rest.trim_start_matches(|c: char| c == ' ' || c == '\t');
    let colon = rest.find(':')?;
    let concept = &rest[..colon];
    if concept.is_empty()
        || !concept
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
    {
        return None;
    }
    let detail = rest[colon + 1..].trim_matches(|c: char| c == ' ' || c == '\t');
    if detail.is_empty() {
        return None;
    }
    Some((concept, detail))
}

fn add_usage(dst: &mut JobUsage, src: JobUsage) {
    dst.input_tokens += src.input_tokens;
    dst.output_tokens += src.output_tokens;
    macro_rules! add {
        ($field:ident) => {
            if let Some(value) = src.$field {
                dst.$field = Some(dst.$field.unwrap_or(0) + value);
            }
        };
    }
    add!(cache_read_tokens);
    add!(cache_write_tokens);
    add!(cached_output);
    add!(turns);
    add!(llm_trips);
    add!(tool_calls);
    add!(duration_ms);
    add!(diagrams_rendered);
    add!(diagrams_redrawn);
    add!(lessons_in_syllabus);
    add!(jobs);
    if let Some(value) = src.cost_usd {
        dst.cost_usd = Some(dst.cost_usd.unwrap_or(0.0) + value);
    }
    if src.cost_estimated == Some(true) {
        dst.cost_estimated = Some(true);
    }
}

#[cfg(test)]
mod tests {
    use super::{need_again, need_request, take_misconceptions};

    #[test]
    fn need_request_only_matches_one_trimmed_line() {
        assert_eq!(
            need_request("  NEED: validation à deux phases \n"),
            Some("validation à deux phases")
        );
        assert_eq!(need_request("The answer.\nNEED: x"), None);
        assert_eq!(need_request("NEED:"), None);
        assert_eq!(need_request("answer then NEED: x"), None);
        assert!(need_again("Answer.\nNEED: more"));
        assert!(!need_again("A plain answer."));
    }

    #[test]
    fn misconception_lines_are_removed_and_collected() {
        let input = "2PC blocks when the coordinator fails [p. 25](source:a.pdf#page=25).\n\nMISCONCEPTION 2pc-blocking: Thinks participants can abort alone after voting yes.\n";
        let (text, misconceptions) = take_misconceptions(input);
        assert_eq!(
            text,
            "2PC blocks when the coordinator fails [p. 25](source:a.pdf#page=25)."
        );
        assert_eq!(
            misconceptions,
            vec![(
                "2pc-blocking".to_owned(),
                "Thinks participants can abort alone after voting yes.".to_owned(),
            )]
        );
    }

    #[test]
    fn only_whole_well_formed_marker_lines_count() {
        let input = concat!(
            "See MISCONCEPTION c1: inline text stays.\n",
            "MISCONCEPTION bad id: no.\n",
            "MISCONCEPTION c/1: bad id.\n",
            "MISCONCEPTION c1:\n",
            "MISCONCEPTION_c1: no separating space.\n",
            "```text\n",
            "MISCONCEPTION c1: fenced line is stripped like Go.\n",
            "```\n",
        );
        let (text, misconceptions) = take_misconceptions(input);
        assert_eq!(
            misconceptions,
            vec![(
                "c1".to_owned(),
                "fenced line is stripped like Go.".to_owned()
            )]
        );
        for kept in [
            "inline text stays",
            "bad id",
            "c/1",
            "no separating space",
            "```text",
        ] {
            assert!(text.contains(kept), "missing {kept:?} in {text:?}");
        }
        assert!(!text.contains("fenced line is stripped"));
    }
}
