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
    fn publish_changed(&self, job: &Job, changed: &[String]) {
        let mut parts = changed_parts(changed);
        let lesson = param_str(&job.params, "lesson").to_owned();
        match job.kind.as_str() {
            "thread.answer" => parts.push(("threads".to_owned(), lesson)),
            "exam.grade" => parts.push(("exam".to_owned(), String::new())),
            "diagram.redraw" => parts.push(("lesson".to_owned(), lesson)),
            _ => {}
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

    fn run(&self, job: &mut Job) -> Result<(), String> {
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
        let reply = match self.provider.run(ProviderRequest {
            kind: job.kind.clone(),
            prompt: prompt.to_owned(),
            course: job.course.clone(),
        }) {
            Ok(reply) => reply,
            // Go defers publishChanged once the provider returns, even on error.
            Err(error) => {
                self.finish_thread(job, Err(error.as_str()));
                self.publish_changed(job, &[]);
                return Err(error);
            }
        };
        let answer = reply.text.clone();
        let changed = reply.changed;
        for entry in reply.logs {
            self.push_log(job, &entry.kind, &entry.text);
        }
        let summary = if reply.text.trim().is_empty() {
            reply
                .structured
                .map(|value| value.to_string())
                .unwrap_or_default()
        } else {
            reply.text
        };
        self.finish_thread(job, Ok(answer.as_str()));
        job.result = Some(JobResult {
            summary: clip(&summary, MAX_OUTPUT_CHARS),
            changed,
        });
        job.usage = Some(reply.usage);
        Ok(())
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
        let failure = match outcome {
            Ok(Ok(())) => None,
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
            self.publish_changed(&job, &result.changed);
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
