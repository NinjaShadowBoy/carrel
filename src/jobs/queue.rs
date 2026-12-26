//! Job runtime struct, queue scheduling, concurrency limits, and lifecycle transitions.

use super::failover::clip;
use super::handlers::MAX_LOG_TEXT_CHARS;
use super::installer::ToolInstaller;
use super::provider::ProviderCli;
use super::store::{
    ActivityDetail, Job, JobExecutor, JobLogEntry, JobStatus, JobStore, JobUsage, apply_route,
    cap_persisted_logs, changed_parts, new_job_id, now_iso, param_str,
};
use crate::app::AppState;
use crate::config::Config;
use crate::event_hub::EventHub;
use crate::tutor;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tokio::sync::Semaphore;

pub type PdfFactory = Arc<dyn Fn(&std::path::Path) -> Arc<dyn crate::pdf::PdfEngine> + Send + Sync>;

pub struct JobRuntime {
    pub(super) state: AppState,
    pub(super) store: JobStore,
    pub(super) events: Arc<EventHub>,
    pub(super) provider: Arc<dyn ProviderCli>,
    permits: Arc<Semaphore>,
    pub(super) tool_installer: Option<Arc<dyn ToolInstaller>>,
    pub(super) pdf_factory: Option<PdfFactory>,
    /// Weak handle back to the enclosing `Arc<JobRuntime>`, set by `enqueue_async`
    /// so multi-batch `materials.digest` jobs can schedule follow-ups asynchronously.
    self_ref: Arc<Mutex<Option<Weak<JobRuntime>>>>,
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
            permits: Arc::new(Semaphore::new(parallel_jobs())),
            tool_installer: None,
            pdf_factory: None,
            self_ref: Arc::new(Mutex::new(None)),
        }
    }

    pub fn with_tool_installer(mut self, installer: Arc<dyn ToolInstaller>) -> Self {
        self.tool_installer = Some(installer);
        self
    }

    pub fn with_pdf_factory(mut self, factory: PdfFactory) -> Self {
        self.pdf_factory = Some(factory);
        self
    }

    /// Queues a job and runs it on a blocking worker, bounded by
    /// `settings.max_parallel_jobs`. The returned snapshot stays `queued`;
    /// later snapshots arrive through the job store and SSE.
    pub fn enqueue_async(self: Arc<Self>, job: Job) -> Job {
        {
            let mut slot = self.self_ref.lock().unwrap_or_else(|e| e.into_inner());
            if slot.as_ref().and_then(Weak::upgrade).is_none() {
                *slot = Some(Arc::downgrade(&self));
            }
        }
        let queued = self.queue(job);
        let _ = self.store.register_cancel(&queued.id);
        let runtime = self.clone();
        let worker_job = queued.clone();
        let fallback_job = queued.clone();
        tokio::spawn(async move {
            while worker_job
                .after
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .any(|dep| {
                    runtime
                        .store
                        .get(dep)
                        .is_some_and(|j| matches!(j.status.as_str(), "queued" | "running"))
                })
            {
                if runtime.store.is_cancelled(&worker_job.id) {
                    runtime.store.remove_cancel(&worker_job.id);
                    return;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            let Ok(permit) = runtime.permits.clone().acquire_owned().await else {
                runtime.store.remove_cancel(&worker_job.id);
                return;
            };
            if runtime.store.is_cancelled(&worker_job.id) {
                runtime.store.remove_cancel(&worker_job.id);
                drop(permit);
                return;
            }
            let blocking = runtime.clone();
            let (job, outcome) = match tokio::task::spawn_blocking(move || {
                let mut job = worker_job;
                blocking.start(&mut job);
                let outcome = blocking.execute(&mut job);
                (job, outcome)
            })
            .await
            {
                Ok(pair) => pair,
                Err(error) => (fallback_job, Err(format!("job worker failed: {error}"))),
            };
            runtime.finish(job, outcome);
            drop(permit);
        });
        queued
    }

    pub(super) fn enqueue_followup(&self, job: Job) -> Job {
        let rt = self
            .self_ref
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(Weak::upgrade);
        if let Some(rt) = rt
            && tokio::runtime::Handle::try_current().is_ok()
        {
            rt.enqueue_async(job)
        } else {
            self.queue(job)
        }
    }

    /// Assigns an id, stores and publishes the queued snapshot.
    fn queue(&self, mut job: Job) -> Job {
        job.id = new_job_id();
        job.status = JobStatus::Queued;
        job.created = now_iso();
        job.log = Some(Vec::new());
        apply_route(&mut job);
        self.store.insert(job.clone());
        self.publish_job(&job);
        tracing::info!(
            job_id = %job.id,
            job_type = %job.kind,
            course = %job.course,
            "job queued"
        );
        job
    }

    fn start(&self, job: &mut Job) {
        job.status = JobStatus::Running;
        job.started = Some(now_iso());
        self.save(job);
        self.publish_job(job);
    }

    /// The provider call plus the existing panic/cancellation guards.
    fn execute(&self, job: &mut Job) -> Result<bool, String> {
        if job.kind == "thread.answer" {
            let course = job.course.clone();
            let lesson = param_str(&job.params, "lesson").to_owned();
            let root = self.state.library_root_display();
            match tutor::with_tutor_lock(Path::new(&root), &course, &lesson, || {
                Ok(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                    || self.run(job),
                )))
            }) {
                Ok(Ok(outcome)) => outcome,
                Ok(Err(_)) => Err("job panicked".to_owned()),
                Err(error) => Err(error),
            }
        } else {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.run(job)))
                .unwrap_or_else(|_| Err("job panicked".to_owned()))
        }
    }

    /// Shared completion path for inline and async jobs.
    fn finish(&self, mut job: Job, outcome: Result<bool, String>) -> Job {
        let mut exam_written = false;
        let cancelled = self.store.is_cancelled(&job.id);
        match outcome {
            Ok(wrote) => exam_written = wrote,
            Err(error) if cancelled || error == "cancelled" => {
                job.status = JobStatus::Cancelled;
                job.error = Some("cancelled".to_owned());
                tracing::info!(job_id = %job.id, job_type = %job.kind, "job cancelled");
            }
            Err(error) => {
                job.status = JobStatus::Failed;
                job.error = Some(error.clone());
                self.push_log(&mut job, "error", &error);
                tracing::warn!(job_id = %job.id, job_type = %job.kind, error = %error, "job failed");
            }
        }
        if !matches!(job.status, JobStatus::Failed | JobStatus::Cancelled) {
            job.status = JobStatus::Done;
            tracing::info!(job_id = %job.id, job_type = %job.kind, "job finished");
        }
        job.finished = Some(now_iso());
        let finished = self.save_final(&job);
        self.store.remove_cancel(&finished.id);
        #[cfg(feature = "analytics")]
        super::analytics::record_job_event(&finished);
        if let Some(result) = &finished.result {
            self.publish_changed(&finished, &result.changed, exam_written);
        } else if finished.status == JobStatus::Cancelled && finished.kind == "thread.answer" {
            let _ = self.finish_thread(&finished, Err("cancelled"), "", false, &finished.provider);
            self.publish_changed(&finished, &[], false);
        }
        self.publish_job(&finished);
        finished
    }

    pub(super) fn publish_job(&self, job: &Job) {
        let mut snapshot = job.clone();
        snapshot.log = None;
        self.events
            .publish(json!({ "type": "job", "job": snapshot }));
    }

    /// Go's `publishChanged`: provider paths mapped by `ChangedParts`, then the
    /// kind overlay from `job.params["lesson"]`, deduped by first-seen pair.
    pub(super) fn publish_changed(&self, job: &Job, changed: &[String], exam_written: bool) {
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

    fn flush_live_logs_into(&self, job: &mut Job) {
        let extra = self.store.drain_live_logs(&job.id);
        if !extra.is_empty() {
            let log = job.log.get_or_insert_with(Vec::new);
            log.extend(extra);
            cap_persisted_logs(log);
        }
    }

    pub(super) fn flush_live_logs_sse(&self, job: &Job) {
        for entry in self.store.flush_all_live_logs(&job.id) {
            self.events
                .publish(json!({ "type": "job.log", "id": job.id, "entry": entry }));
        }
    }

    pub(super) fn save(&self, job: &mut Job) {
        self.flush_live_logs_into(job);
        let snapshot = job.clone();
        if self
            .store
            .update(&job.id, |stored| {
                let was_cancelled = stored.status == JobStatus::Cancelled;
                *stored = snapshot;
                if was_cancelled {
                    stored.status = JobStatus::Cancelled;
                }
            })
            .is_none()
        {
            tracing::warn!(job_id = %job.id, "job record disappeared while updating");
        }
    }

    /// Go's `finish`: a cancellation made while the provider ran wins over the
    /// local done/failed snapshot.
    fn save_final(&self, job: &Job) -> Job {
        let mut final_job = job.clone();
        self.flush_live_logs_into(&mut final_job);
        self.store
            .update(&final_job.id, |stored| {
                if stored.status == JobStatus::Cancelled {
                    let mut finished = final_job.clone();
                    finished.status = JobStatus::Cancelled;
                    finished.error = Some("cancelled".to_owned());
                    *stored = finished;
                } else {
                    *stored = final_job.clone();
                }
            })
            .unwrap_or_else(|| {
                tracing::warn!(job_id = %final_job.id, "job record disappeared while updating");
                final_job
            })
    }

    pub(super) fn push_log(&self, job: &mut Job, kind: &str, text: &str) {
        self.push_log_entry(job, kind, text, None);
    }

    pub(super) fn push_log_entry(
        &self,
        job: &mut Job,
        kind: &str,
        text: &str,
        detail: Option<ActivityDetail>,
    ) {
        let is_delta = matches!(
            detail,
            Some(
                ActivityDetail::Thinking { delta: true, .. } | ActivityDetail::Text { delta: true }
            )
        );
        let text = if is_delta {
            crate::agent::stream::clip_bytes(text, MAX_LOG_TEXT_CHARS)
        } else {
            clip(text, MAX_LOG_TEXT_CHARS)
        };
        let mut entry = JobLogEntry {
            t: now_iso(),
            kind: kind.to_owned(),
            text,
            detail,
        };
        entry.clamp_preview();
        for ready in self.store.append_live_log_coalesced(&job.id, entry) {
            self.events
                .publish(json!({ "type": "job.log", "id": job.id, "entry": ready }));
        }
    }

    pub(super) fn push_usage_id(&self, job_id: &str, usage: &JobUsage, elapsed_ms: u64) {
        self.events.publish(json!({
            "type": "job.usage",
            "id": job_id,
            "usage": {
                "input_tokens": usage.input_tokens.max(0) as u64,
                "output_tokens": usage.output_tokens.max(0) as u64,
                "cache_read_tokens": usage.cache_read_tokens.unwrap_or(0).max(0) as u64,
                "elapsed_ms": elapsed_ms,
            }
        }));
    }
}

impl JobExecutor for JobRuntime {
    /// Inline path kept for the deterministic offline contract tests.
    fn enqueue(&self, job: Job) -> Job {
        let mut job = self.queue(job);
        self.start(&mut job);
        let outcome = self.execute(&mut job);
        self.finish(job, outcome)
    }
}

/// Go's `Settings.MaxParallelJobs`, clamped to 1..=8.
fn parallel_jobs() -> usize {
    let configured = Config::load()
        .settings
        .get("max_parallel_jobs")
        .and_then(Value::as_u64)
        .unwrap_or(2);
    usize::try_from(configured).unwrap_or(2).clamp(1, 8)
}
