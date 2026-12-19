//! Provider-backed job execution for the five supported job kinds.
//! `enqueue` stays inline for offline tests; `enqueue_async` uses a bounded
//! blocking worker for real CLI providers.

use crate::agent;
use crate::api::event_hub::EventHub;
use crate::api::jobs::{
    Job, JobExecutor, JobLogEntry, JobResult, JobStore, JobUsage, apply_route, changed_parts,
    handoff_note, new_job_id, now_iso, param_str,
};
use crate::app::AppState;
use crate::config::Config;
use crate::{digest, exam, fsutil, icons, materials, model, pdf, timeutil, tutor};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashSet};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tokio::sync::Semaphore;

const MAX_LOG_ENTRIES: usize = 2000;
const MAX_LOG_TEXT_CHARS: usize = 4000;
const MAX_OUTPUT_CHARS: usize = 64 * 1024;
const FIGURE_BATCH: usize = 12;
const FIGURE_DPI: i32 = 100;
const MAX_PEEK_FILES: usize = 20;
const PEEK_BYTES: usize = 500;
const MAX_GRADE_SOURCE_BYTES: usize = 32_000;

const REPAIR_NOTE: &str = concat!(
    "\n\n# Repair\n\n",
    "Finish the existing lesson in place: keep what is correct, fix what is broken and complete ",
    "the rest. Do not start over.\n"
);

const PARTIAL_NOTE: &str = concat!(
    "\n\n# Earlier attempt\n\n",
    "Another AI started this task and stopped partway because it ran out of usage. ",
    "Some study files may already hold part of the work: check them, keep what is correct ",
    "and complete the rest instead of starting over.\n"
);

const SINGLE_CALL_NOTE: &str = concat!(
    "\n# No tools\n\n",
    "This task runs in one call: you have no tools and need none. Everything you need is in ",
    "this prompt. Do not try to open, search or write files; answer with the output asked for.\n"
);

const CODEX_GRADE_NOTE: &str = concat!(
    "# Output encoding\n\n",
    "The output schema encodes the result for strict structured output:\n",
    "`answers` and `items` are arrays whose entries carry the item number in `n` (a string), ",
    "`choice` is a JSON-encoded string (for example \"1\", \"[0,2]\" or \"[true,false]\"; ",
    "\"\" when there is no closed answer), and `contest_resolution` is \"\" when the item was ",
    "not contested."
);

/// Default placeholder-free prompt per supported job kind across all 14 kinds
/// (the 12 `model::JOB_TYPES` plus `icon.generate` and `text.polish`).
pub fn prompt_for(kind: &str) -> Option<&'static str> {
    match kind {
        "course.plan" => Some(
            "Plan the course syllabus (`study/syllabus.json`) and initial outline from the course material.",
        ),
        "lesson.create" => Some(
            "Write the requested lesson from the course material, or finish the existing lesson in place when this is a repair. Return the lesson content and list the study files you changed.",
        ),
        "lesson.translate" => Some(
            "Translate the requested lesson cleanly into the target language while preserving diagrams, sources and formatting.",
        ),
        "thread.answer" => Some(
            "Answer the learner's question about this lesson using the lesson material. Return only the answer.",
        ),
        "diagram.redraw" => Some(
            "Redraw the requested diagram as a self-contained semantic SVG with preserved labels.",
        ),
        "bank.build" => Some(
            "Build exam questions covering the course concepts named in the task. Return the questions with their rubrics.",
        ),
        "bank.extend" => Some(
            "Extend the exam bank with additional variants targeting weak or untested concepts.",
        ),
        "exam.grade" => Some(
            "Grade this exam attempt against its rubric. Return structured grades for every item and a short summary.",
        ),
        "reference.create" => Some(
            "Write a concise reference sheet summarizing the requested topic from the course sources.",
        ),
        "resources.find" => {
            Some("Find and cite supplementary learning sources aligned with the course materials.")
        }
        "materials.digest" => Some(
            "Describe the figures and missing text from the rendered course PDF pages in structured JSON.",
        ),
        "materials.classify" => Some(
            "Classify pending course files into course, exercise, notes, work or ignore roles and return structured JSON rules.",
        ),
        "icon.generate" => Some(
            "Design a crisp, minimal monochrome 24x24 SVG icon for the course. Return only the SVG markup.",
        ),
        "text.polish" => Some(
            "Improve grammar and clarity of the draft while preserving every meaning and fact. Return only the revised text.",
        ),
        _ => None,
    }
}

#[derive(Clone, Debug, Default)]
pub struct ProviderRequest {
    pub kind: String,
    pub prompt: String,
    pub course: String,
    pub course_dir: PathBuf,
    pub study_dir: PathBuf,
    pub provider: String,
    pub model: String,
    pub effort: Option<String>,
    pub session: String,
    pub resume: bool,
    pub schema: String,
    pub no_tools: bool,
    pub system_prompt: String,
    pub cancel: Option<crate::procutil::CancelToken>,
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
    pub provider: String,
    pub model: String,
    pub effort: Option<String>,
    pub session: String,
    pub resumed: bool,
    pub usage_by_provider: Option<BTreeMap<String, JobUsage>>,
    pub usage_by_model: Option<BTreeMap<String, JobUsage>>,
}

/// Live log sink called as each provider CLI event arrives.
pub type LogSink<'a> = dyn FnMut(ProviderLog) + 'a;

/// Seam for a provider CLI adapter. No process is spawned here.
pub trait ProviderCli: Send + Sync {
    fn run(&self, request: ProviderRequest) -> Result<ProviderReply, String>;

    fn run_streaming(
        &self,
        request: ProviderRequest,
        on_log: &mut LogSink<'_>,
    ) -> Result<ProviderReply, String> {
        let mut reply = self.run(request)?;
        for entry in std::mem::take(&mut reply.logs) {
            on_log(entry);
        }
        Ok(reply)
    }

    fn is_offline(&self) -> bool {
        false
    }
}

/// Fixed summary returned by the production runtime; no CLI is ever invoked.
pub const OFFLINE_SUMMARY: &str = "Offline job completed; no provider CLI was run.";

/// Deterministic provider for offline contract tests: one info log, zero usage.
pub struct OfflineProvider;

impl ProviderCli for OfflineProvider {
    fn run(&self, _request: ProviderRequest) -> Result<ProviderReply, String> {
        Ok(ProviderReply {
            text: OFFLINE_SUMMARY.to_owned(),
            logs: vec![ProviderLog {
                kind: "info".to_owned(),
                text: OFFLINE_SUMMARY.to_owned(),
            }],
            ..ProviderReply::default()
        })
    }

    fn is_offline(&self) -> bool {
        true
    }
}

/// The real provider CLI adapter. Both the subprocess runner and the binary
/// detector are seams so contract tests never spawn a process.
pub struct CliProvider {
    runner: Arc<dyn agent::run::Runner>,
    probe: Arc<dyn agent::detect::DetectProbe>,
}

impl Default for CliProvider {
    fn default() -> Self {
        Self {
            runner: Arc::new(agent::run::RealRunner),
            probe: Arc::new(agent::detect::RealProbe),
        }
    }
}

impl CliProvider {
    pub fn new(
        runner: Arc<dyn agent::run::Runner>,
        probe: Arc<dyn agent::detect::DetectProbe>,
    ) -> Self {
        Self { runner, probe }
    }
}

impl ProviderCli for CliProvider {
    fn run(&self, request: ProviderRequest) -> Result<ProviderReply, String> {
        let mut logs = Vec::new();
        let mut reply = self.run_streaming(request, &mut |entry| logs.push(entry))?;
        reply.logs = logs;
        Ok(reply)
    }

    fn run_streaming(
        &self,
        request: ProviderRequest,
        on_log: &mut LogSink<'_>,
    ) -> Result<ProviderReply, String> {
        use agent::fallback::{
            FailKind, classify, clear_pause, is_free_model_limit, mark_model_exhausted,
            pause_provider,
        };

        let provider = request.provider.as_str();
        if !agent::detect::valid_provider(provider) {
            return Err(format!("unknown provider {provider}"));
        }
        let Some(bin) = self.probe.find(provider) else {
            return Err(format!(
                "{} CLI not found",
                agent::detect::provider_name(provider)
            ));
        };
        let timeout = Duration::from_secs(if request.no_tools { 5 * 60 } else { 30 * 60 });
        let spec = agent::run::Spec {
            provider: provider.to_owned(),
            bin,
            model: request.model.clone(),
            effort: request.effort.clone().unwrap_or_default(),
            prompt: request.prompt.clone(),
            course_dir: request.course_dir.clone(),
            study_dir: request.study_dir.clone(),
            session: request.session.clone(),
            resume: request.resume,
            schema: request.schema.clone(),
            no_tools: request.no_tools,
            system_prompt: request.system_prompt.clone(),
            timeout: Some(timeout),
            cancel: request.cancel.clone(),
            ..agent::run::Spec::default()
        };
        let outcome = self.runner.run(spec, &mut |log| {
            on_log(ProviderLog {
                kind: log.kind,
                text: log.text,
            });
        });
        match outcome {
            Ok(result) => {
                clear_pause(provider);
                let session = if result.session.is_empty() {
                    request.session.clone()
                } else {
                    result.session
                };
                Ok(ProviderReply {
                    text: result.text,
                    structured: result.structured,
                    logs: Vec::new(),
                    usage: job_usage(result.usage),
                    provider: provider.to_owned(),
                    model: result.model,
                    effort: request.effort.clone(),
                    session: session.clone(),
                    resumed: !session.is_empty(),
                    usage_by_provider: None,
                    usage_by_model: usage_map(result.usage_by_model),
                    ..ProviderReply::default()
                })
            }
            Err(error) => {
                if error != "cancelled" {
                    if provider == "opencode"
                        && is_free_model_limit(&error)
                        && agent::opencode::is_free_model(&request.model)
                    {
                        mark_model_exhausted(provider, &request.model);
                    } else {
                        match classify(Some(&error)) {
                            FailKind::Limit => pause_provider(provider, Duration::from_secs(3600)),
                            FailKind::Auth => pause_provider(provider, Duration::from_secs(900)),
                            FailKind::Other => {}
                        }
                    }
                }
                Err(error)
            }
        }
    }
}

fn job_usage(usage: Option<agent::stream::Usage>) -> JobUsage {
    let Some(usage) = usage else {
        return JobUsage::default();
    };
    JobUsage {
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        cache_read_tokens: usage.cache_read_tokens,
        cache_write_tokens: usage.cache_write_tokens,
        cached_output: usage.cached_output,
        turns: usage.turns,
        llm_trips: usage.llm_trips,
        tool_calls: usage.tool_calls,
        duration_ms: usage.duration_ms,
        cost_usd: usage.cost_usd,
        cost_estimated: usage.cost_estimated,
        ..JobUsage::default()
    }
}

fn usage_map(usage: BTreeMap<String, agent::stream::Usage>) -> Option<BTreeMap<String, JobUsage>> {
    (!usage.is_empty()).then(|| {
        usage
            .into_iter()
            .map(|(key, value)| (key, job_usage(Some(value))))
            .collect()
    })
}

pub trait ToolInstaller: Send + Sync {
    fn install_d2(&self, log: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String>;
    fn install_pdf(&self, log: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String>;
    fn install_opencode(&self, log: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String>;
}

#[derive(Clone, Copy, Debug)]
struct TutorReplyCtx<'a> {
    study_dir: &'a Path,
    lang: Option<&'a str>,
    provider: &'a str,
    fresh_prompt: &'a str,
    session: &'a str,
    resume: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LiveToolInstaller;

type ManagedInstallFn = fn(&dyn Fn(&str)) -> Result<PathBuf, String>;

fn install_managed_provider(
    id: &str,
    label: &str,
    install_fn: ManagedInstallFn,
    log: &(dyn Fn(&str) + Send + Sync),
) -> Result<String, String> {
    use crate::agent::detect::DetectProbe as _;

    let bin = match agent::detect::find_binary(id) {
        None => install_fn(log)?,
        Some(existing) if agent::run::is_managed(&existing) => install_fn(log)?,
        Some(existing) => {
            log(&format!(
                "Using the {label} already installed at {}",
                existing.display()
            ));
            existing
        }
    };
    if !bin.is_file() && agent::detect::find_binary(id).is_none() {
        return Err(format!(
            "{label} was installed but its executable could not be found"
        ));
    }
    agent::detect::detect(true);
    log("Checking that a free model answers");
    let check = agent::detect::RealProbe.test(id);
    if !check.ok {
        return Err(format!(
            "{label} is installed, but the free model did not answer: {}",
            check.message
        ));
    }
    log(&format!(
        "{} answered in {:.0} s",
        check.model.as_deref().unwrap_or(id),
        check.seconds
    ));
    let current = Config::load()
        .settings
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let ready = !current.is_empty()
        && agent::detect::detect(false)
            .into_iter()
            .any(|p| p.id == current && p.available);
    if current != id && !ready {
        let patch = serde_json::to_vec(&json!({ "provider": id })).map_err(|e| e.to_string())?;
        Config::update_settings(&patch).map_err(|e| e.to_string())?;
        log(&format!("Carrel now uses {label}'s free models"));
    }
    Ok("Free AI models are ready".to_owned())
}

impl ToolInstaller for LiveToolInstaller {
    fn install_d2(&self, log: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String> {
        let progress = |msg: &str| log(msg);
        let path = crate::visual::install_d2(&progress).map_err(|e| e.to_string())?;
        let info = crate::visual::detect_d2(true);
        if info.version.is_empty() {
            Ok(format!("Installed D2 at {}", path.display()))
        } else {
            Ok(format!("Installed D2 {}", info.version))
        }
    }

    fn install_pdf(&self, log: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String> {
        let progress = |msg: &str| log(msg);
        let bin = crate::pdf::install_pdf_tools(&progress).map_err(|e| e.to_string())?;
        let info = crate::pdf::detect_pdf_tool(true);
        if info.version.is_empty() {
            Ok(format!("Installed Poppler in {}", bin.display()))
        } else {
            Ok(format!("Installed Poppler {}", info.version))
        }
    }

    fn install_opencode(&self, log: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String> {
        install_managed_provider(
            "opencode",
            "OpenCode",
            agent::opencode::install_opencode,
            log,
        )
    }
}

pub type PdfFactory = Arc<dyn Fn(&std::path::Path) -> Arc<dyn crate::pdf::PdfEngine> + Send + Sync>;

pub struct JobRuntime {
    state: AppState,
    store: JobStore,
    events: Arc<EventHub>,
    provider: Arc<dyn ProviderCli>,
    permits: Arc<Semaphore>,
    tool_installer: Option<Arc<dyn ToolInstaller>>,
    pdf_factory: Option<PdfFactory>,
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

    fn enqueue_followup(&self, job: Job) -> Job {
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
        job.status = "queued".to_owned();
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
        job.status = "running".to_owned();
        job.started = Some(now_iso());
        self.save(job);
        self.publish_job(job);
    }

    /// The provider call plus the existing panic/cancellation guards.
    fn execute(&self, job: &mut Job) -> Result<bool, String> {
        if job.kind == "thread.answer" {
            let course = job.course.clone();
            let lesson = param_str(&job.params, "lesson").to_owned();
            match crate::api::content_routes::interactions::with_tutor_lock(
                &self.state,
                &course,
                &lesson,
                || {
                    Ok(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                        || self.run(job),
                    )))
                },
            ) {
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
                job.status = "cancelled".to_owned();
                job.error = Some("cancelled".to_owned());
                tracing::info!(job_id = %job.id, job_type = %job.kind, "job cancelled");
            }
            Err(error) => {
                job.status = "failed".to_owned();
                job.error = Some(error.clone());
                self.push_log(&mut job, "error", &error);
                tracing::warn!(job_id = %job.id, job_type = %job.kind, error = %error, "job failed");
            }
        }
        if job.status != "failed" && job.status != "cancelled" {
            job.status = "done".to_owned();
            tracing::info!(job_id = %job.id, job_type = %job.kind, "job finished");
        }
        job.finished = Some(now_iso());
        let finished = self.save_final(&job);
        self.store.remove_cancel(&finished.id);
        crate::api::analytics::record_job_event(&finished);
        if let Some(result) = &finished.result {
            self.publish_changed(&finished, &result.changed, exam_written);
        } else if finished.status == "cancelled" && finished.kind == "thread.answer" {
            let _ = self.finish_thread(&finished, Err("cancelled"), "", false, &finished.provider);
            self.publish_changed(&finished, &[], false);
        }
        self.publish_job(&finished);
        finished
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
    fn finish_thread(
        &self,
        job: &Job,
        result: Result<&str, &str>,
        session: &str,
        resume: bool,
        provider: &str,
    ) -> Result<(), String> {
        if job.kind != "thread.answer" {
            return Ok(());
        }
        let lesson = param_str(&job.params, "lesson");
        let thread = param_str(&job.params, "thread");
        if lesson.is_empty() || thread.is_empty() {
            return Ok(());
        }
        crate::api::content_routes::interactions::finish_thread_with_session(
            &self.state,
            &job.course,
            lesson,
            thread,
            &job.id,
            result,
            provider,
            session,
            resume,
            self.provider.is_offline(),
        )
        .map_err(|error| error.message())
    }

    fn process_tutor_diagrams(
        &self,
        job: &mut Job,
        ctx: &TutorReplyCtx<'_>,
        reply: &mut ProviderReply,
    ) -> Result<(), String> {
        fn write_and_render(
            file: &Path,
            src: &str,
            render_lang: Option<&str>,
        ) -> Result<Option<PathBuf>, crate::visual::VisualError> {
            let norm = src.trim();
            std::fs::write(file, format!("{norm}\n"))?;
            crate::visual::render_single_file(file, render_lang)
        }

        let fences = tutor::find_diagram_fences(&reply.text);
        if fences.is_empty() {
            return Ok(());
        }
        let lesson = param_str(&job.params, "lesson").to_owned();
        let tid = param_str(&job.params, "thread").to_owned();
        if lesson.is_empty() || tid.is_empty() {
            return Ok(());
        }
        let lesson_dir = fsutil::safe_join(&ctx.study_dir.join("lessons"), &lesson)
            .map_err(|e| e.to_string())?;
        let ddir = lesson_dir.join("diagrams");
        std::fs::create_dir_all(&ddir).map_err(|e| format!("create diagrams dir: {e}"))?;

        let text = std::mem::take(&mut reply.text);
        let mut repaired = false;
        let mut out = String::with_capacity(text.len());
        let mut last = 0usize;

        for fence in fences {
            out.push_str(&text[last..fence.start]);
            last = fence.end;
            let name = tutor::next_diagram_name(&ddir, &tid);
            let (ext, fence_lang, engine_label) = tutor::tutor_diagram_format(&fence.lang);
            let file_name = format!("{name}{ext}");
            let file = ddir.join(&file_name);
            let mut src = fence.src;
            let mut rendered = write_and_render(&file, &src, ctx.lang);

            if let Err(ref err) = rendered
                && !repaired
            {
                repaired = true;
                self.push_log(
                    job,
                    "info",
                    &format!(
                        "{engine_label} error, asking the tutor to fix the diagram: {}",
                        clip(&err.to_string(), 200)
                    ),
                );
                let repair_prompt = format!(
                    "{engine_label} could not render your diagram:\n\n{err}\n\nReply with the corrected diagram only, in one ```{fence_lang} block."
                );
                let (sid, continuing) = if !reply.session.is_empty() {
                    (reply.session.as_str(), true)
                } else if ctx.resume && !ctx.session.is_empty() {
                    (ctx.session, true)
                } else {
                    ("", false)
                };
                let prompt_to_send = if continuing {
                    repair_prompt
                } else {
                    format!("{}\n\n{repair_prompt}", ctx.fresh_prompt)
                };
                if let Ok(fixed) = self.provider.run_streaming(
                    self.provider_request(job, ctx.provider, prompt_to_send, sid, continuing),
                    &mut |entry| self.push_log(job, &entry.kind, &entry.text),
                ) {
                    add_usage(&mut reply.usage, fixed.usage);
                    add_usage_maps(&mut reply.usage_by_provider, fixed.usage_by_provider);
                    add_usage_maps(&mut reply.usage_by_model, fixed.usage_by_model);
                    if !fixed.session.is_empty() {
                        reply.session = fixed.session;
                    }
                    reply.resumed |= fixed.resumed;
                    reply.changed.extend(fixed.changed);
                    if let Some(first) = tutor::find_diagram_fences(&fixed.text).into_iter().next()
                    {
                        src = first.src;
                        rendered = write_and_render(&file, &src, ctx.lang);
                    }
                }
            }

            match rendered {
                Ok(svg_opt) => {
                    let rel_src = format!("study/lessons/{lesson}/diagrams/{file_name}");
                    if !reply.changed.iter().any(|p| p == &rel_src) {
                        reply.changed.push(rel_src);
                    }
                    if svg_opt.is_some() {
                        let rel_svg = format!("study/lessons/{lesson}/diagrams/{name}.svg");
                        if !reply.changed.iter().any(|p| p == &rel_svg) {
                            reply.changed.push(rel_svg);
                        }
                    }
                    let (caption, kind) = tutor::tutor_diagram_meta(&fence.lang, &src);
                    let tag = json!({ "src": name, "caption": caption, "kind": kind });
                    out.push_str(&format!("```diagram\n{tag}\n```"));
                }
                Err(err) => {
                    let _ = std::fs::remove_file(&file);
                    self.push_log(
                        job,
                        "error",
                        &format!(
                            "Diagram dropped from the answer: {}",
                            clip(&err.to_string(), 300)
                        ),
                    );
                }
            }
        }
        out.push_str(&text[last..]);
        reply.text = out.trim().to_owned();
        Ok(())
    }

    fn selected_provider(&self, job: &Job) -> String {
        if job.provider.is_empty() {
            Config::load()
                .settings
                .get("provider")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned()
        } else {
            job.provider.clone()
        }
    }

    fn provider_request(
        &self,
        job: &Job,
        provider: &str,
        prompt: String,
        session: &str,
        resume: bool,
    ) -> ProviderRequest {
        let config = Config::load();
        let setting = |key: &str| {
            config
                .settings
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or("")
        };
        let model = if job.model.is_empty() {
            setting("model")
        } else {
            job.model.as_str()
        };
        let (course_dir, study_dir) = match self.state.library().course_dir(&job.course) {
            Ok(Some(dir)) => (dir.clone(), dir.join("study")),
            _ => (PathBuf::new(), PathBuf::new()),
        };
        ProviderRequest {
            kind: job.kind.clone(),
            prompt,
            course: job.course.clone(),
            course_dir,
            study_dir,
            provider: provider.to_owned(),
            model: model.to_owned(),
            effort: job.effort.clone().or_else(|| {
                let effort = setting("codex_effort");
                (!effort.is_empty()).then(|| effort.to_owned())
            }),
            session: session.to_owned(),
            resume,
            cancel: Some(self.store.register_cancel(&job.id)),
            ..ProviderRequest::default()
        }
    }

    fn exam_store(&self, course_id: &str) -> Result<exam::Store, String> {
        crate::api::exam::store_for(&self.state, course_id).map_err(|e| e.message().to_owned())
    }

    fn run_with_failover<F>(
        &self,
        job: &mut Job,
        initial_step: model::RunStep,
        tier: &str,
        mut prepare: F,
    ) -> Result<(ProviderReply, model::RunStep), String>
    where
        F: FnMut(&Job, &model::RunStep, usize) -> Result<ProviderRequest, String>,
    {
        if self.store.is_cancelled(&job.id) {
            return Err("cancelled".to_owned());
        }
        if self.provider.is_offline() {
            let req = prepare(job, &initial_step, 0)?;
            let reply = self.provider.run_streaming(req, &mut |entry| {
                self.push_log(job, &entry.kind, &entry.text)
            })?;
            return Ok((reply, initial_step));
        }
        let settings = Config::load().settings;
        let steps = model::fallback_chain(&settings, initial_step.clone(), tier);
        let mut total_usage = JobUsage::default();
        let mut by_provider: Option<BTreeMap<String, JobUsage>> = None;
        let mut by_model: Option<BTreeMap<String, JobUsage>> = None;
        let mut last_error = String::new();
        let mut tried_oc_free: HashSet<String> = HashSet::new();

        for (idx, step) in steps.iter().enumerate() {
            if self.store.is_cancelled(&job.id) {
                return Err("cancelled".to_owned());
            }
            let has_more = idx + 1 < steps.len();
            if has_more && agent::fallback::provider_paused(&step.provider) {
                self.push_log(
                    job,
                    "info",
                    &format!("Skipping paused provider {}", step.provider),
                );
                continue;
            }
            let mut active_step = step.clone();
            if active_step.provider == "opencode"
                && agent::opencode::is_free_model(&active_step.model)
                && agent::fallback::model_exhausted("opencode", &active_step.model)
                && let Some(bin) = agent::detect::find_binary("opencode")
            {
                tried_oc_free.insert(active_step.model.clone());
                if let Some(alt) = agent::opencode::next_free(&bin, tier, &tried_oc_free) {
                    active_step.model = alt;
                } else if has_more {
                    continue;
                }
            }
            if idx > 0 {
                job.provider = active_step.provider.clone();
                // Always replace the previous provider's model so e.g. Claude's
                // "sonnet" never leaks into Codex when Codex uses its default.
                job.model = active_step.model.clone();
                job.effort = (!active_step.effort.is_empty()).then(|| active_step.effort.clone());
                self.save(job);
            }

            let mut free_retries = 0usize;
            loop {
                if self.store.is_cancelled(&job.id) {
                    return Err("cancelled".to_owned());
                }
                let mut req = prepare(job, &active_step, idx)?;
                req.cancel = Some(self.store.register_cancel(&job.id));
                match self.provider.run_streaming(req, &mut |entry| {
                    self.push_log(job, &entry.kind, &entry.text)
                }) {
                    Ok(mut reply) => {
                        if reply.provider.is_empty() {
                            reply.provider = active_step.provider.clone();
                        }
                        if reply.model.is_empty() && !active_step.model.is_empty() {
                            reply.model = active_step.model.clone();
                        }
                        if reply.effort.is_none() && !active_step.effort.is_empty() {
                            reply.effort = Some(active_step.effort.clone());
                        }
                        add_usage(&mut reply.usage, total_usage);
                        add_usage_maps(&mut reply.usage_by_provider, by_provider);
                        add_usage_maps(&mut reply.usage_by_model, by_model);
                        return Ok((reply, active_step));
                    }
                    Err(err) => {
                        if err == "cancelled" || self.store.is_cancelled(&job.id) {
                            return Err("cancelled".to_owned());
                        }
                        if active_step.provider == "opencode"
                            && agent::fallback::is_free_model_limit(&err)
                            && agent::opencode::is_free_model(&active_step.model)
                        {
                            agent::fallback::mark_model_exhausted("opencode", &active_step.model);
                            tried_oc_free.insert(active_step.model.clone());
                            if free_retries < 4
                                && let Some(bin) = agent::detect::find_binary("opencode")
                                && let Some(next_model) =
                                    agent::opencode::next_free(&bin, tier, &tried_oc_free)
                            {
                                free_retries += 1;
                                self.push_log(
                                    job,
                                    "info",
                                    &format!(
                                        "OpenCode free model {} hit a limit; switching to {next_model}",
                                        active_step.model
                                    ),
                                );
                                active_step.model = next_model.clone();
                                job.model = next_model;
                                self.save(job);
                                continue;
                            }
                        }
                        let kind = agent::fallback::classify(Some(&err));
                        if has_more
                            && matches!(
                                kind,
                                agent::fallback::FailKind::Limit | agent::fallback::FailKind::Auth
                            )
                        {
                            let dur = match kind {
                                agent::fallback::FailKind::Limit => Duration::from_secs(3600),
                                agent::fallback::FailKind::Auth => Duration::from_secs(900),
                                agent::fallback::FailKind::Other => Duration::from_secs(0),
                            };
                            agent::fallback::pause_provider(&active_step.provider, dur);
                            let next = &steps[idx + 1];
                            self.push_log(
                                job,
                                "info",
                                &format!(
                                    "Provider {} hit {}; handing over to {} ({})",
                                    active_step.provider,
                                    match kind {
                                        agent::fallback::FailKind::Limit => "a usage limit",
                                        _ => "an auth error",
                                    },
                                    next.provider,
                                    next.model
                                ),
                            );
                            last_error = err;
                            break;
                        }
                        add_usage(&mut total_usage, JobUsage::default());
                        let _ = (&mut by_provider, &mut by_model);
                        return Err(err);
                    }
                }
            }
        }
        Err(if last_error.is_empty() {
            "all fallback providers failed".to_owned()
        } else {
            last_error
        })
    }

    fn flush_live_logs_into(&self, job: &mut Job) {
        let extra = self.store.drain_live_logs(&job.id);
        if !extra.is_empty() {
            let log = job.log.get_or_insert_with(Vec::new);
            log.extend(extra);
            if log.len() > MAX_LOG_ENTRIES {
                log.drain(..log.len() - MAX_LOG_ENTRIES);
            }
        }
    }

    fn save(&self, job: &mut Job) {
        self.flush_live_logs_into(job);
        let snapshot = job.clone();
        if self
            .store
            .update(&job.id, |stored| {
                let was_cancelled = stored.status == "cancelled";
                *stored = snapshot;
                if was_cancelled {
                    stored.status = "cancelled".to_owned();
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
                if stored.status == "cancelled" {
                    let mut finished = final_job.clone();
                    finished.status = "cancelled".to_owned();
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

    fn push_log(&self, job: &mut Job, kind: &str, text: &str) {
        let entry = JobLogEntry {
            t: now_iso(),
            kind: kind.to_owned(),
            text: clip(text, MAX_LOG_TEXT_CHARS),
        };
        self.store.append_live_log(&job.id, entry.clone());
        self.events
            .publish(json!({ "type": "job.log", "id": job.id, "entry": entry }));
    }

    /// Go's continuation failure path in `runTutor`: drop the stale session
    /// and call the provider again with the original tutor prompt (respecting
    /// pause/failover and cancellation).
    fn restart_tutor(
        &self,
        job: &mut Job,
        provider: &str,
        tier: &str,
        prompt: &str,
        why: &str,
    ) -> Result<(ProviderReply, model::RunStep), String> {
        self.push_log(
            job,
            "info",
            &format!("Could not continue the tutor session ({why}); starting a new one"),
        );
        let lesson = param_str(&job.params, "lesson");
        if let Err(error) = crate::api::content_routes::interactions::drop_tutor_session(
            &self.state,
            &job.course,
            lesson,
        ) {
            tracing::warn!(job_id = %job.id, error = ?error, "could not clear tutor session");
        }
        let initial_step = model::RunStep {
            provider: provider.to_owned(),
            model: job.model.clone(),
            effort: job.effort.clone().unwrap_or_default(),
        };
        self.run_with_failover(job, initial_step, tier, |job_ref, step, _attempt| {
            let mut req =
                self.provider_request(job_ref, &step.provider, prompt.to_owned(), "", false);
            req.model = step.model.clone();
            req.effort = (!step.effort.is_empty()).then(|| step.effort.clone());
            Ok(req)
        })
    }

    /// Returns whether the exam bank was written, so `enqueue` can publish the
    /// extra `changed(exam)` part alongside the thread change.
    fn run(&self, job: &mut Job) -> Result<bool, String> {
        if matches!(
            job.kind.as_str(),
            "tools.d2" | "tools.pdf" | "tools.opencode"
        ) && let Some(installer) = &self.tool_installer
        {
            let log = |msg: &str| {
                let entry = JobLogEntry {
                    t: now_iso(),
                    kind: "info".to_owned(),
                    text: clip(msg, MAX_LOG_TEXT_CHARS),
                };
                self.store.append_live_log(&job.id, entry.clone());
                self.events
                    .publish(json!({ "type": "job.log", "id": job.id, "entry": entry }));
            };
            let outcome = match job.kind.as_str() {
                "tools.d2" => installer.install_d2(&log),
                "tools.pdf" => installer.install_pdf(&log),
                "tools.opencode" => installer.install_opencode(&log),
                _ => unreachable!(),
            };
            let summary = outcome?;
            job.result = Some(JobResult {
                summary,
                changed: Vec::new(),
            });
            return Ok(false);
        }
        if matches!(job.kind.as_str(), "icon.generate" | "text.polish") {
            return self.run_single_prompt_job(job);
        }

        if job.kind == "materials.digest" {
            return self.run_materials_digest(job);
        }

        if prompt_for(&job.kind).is_none() {
            return Err(format!("unsupported job type \"{}\"", job.kind));
        }
        let course = self
            .state
            .library()
            .course(&job.course)
            .map_err(|error| format!("course lookup failed: {error}"))?
            .ok_or_else(|| "unknown course".to_owned())?;
        if course.restricted {
            return Err("restricted courses cannot run AI jobs".to_owned());
        }
        let course_dir = self
            .state
            .library()
            .course_dir(&job.course)
            .map_err(|error| format!("course lookup failed: {error}"))?
            .ok_or_else(|| "unknown course".to_owned())?;
        let study_dir = course_dir.join("study");
        let provider = self.selected_provider(job);
        let tier = job
            .tier
            .clone()
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| model::default_tier_for(&job.kind).to_owned());
        let initial_model = if job.model.is_empty() {
            Config::load()
                .settings
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned()
        } else {
            job.model.clone()
        };
        let initial_effort = job.effort.clone().unwrap_or_default();

        let (mut session, mut resume) = (String::new(), false);
        let mut context = BTreeMap::new();
        let mut single_no_tools = false;
        let mut grade_attempt_id = String::new();
        let mut grade_pending: Option<exam::PendingAttempt> = None;

        match job.kind.as_str() {
            "thread.answer" => {
                let lesson = param_str(&job.params, "lesson");
                if let Ok(Some(thread)) = crate::api::content_routes::interactions::thread_context(
                    &self.state,
                    &job.course,
                    lesson,
                    param_str(&job.params, "thread"),
                ) {
                    context.insert("thread".to_owned(), thread);
                }
                if let Ok((id, fresh)) = crate::api::content_routes::interactions::tutor_session(
                    &self.state,
                    &job.course,
                    lesson,
                    &provider,
                ) {
                    session = id;
                    resume = fresh;
                }
            }
            "materials.classify" => {
                single_no_tools = true;
            }
            "exam.grade" => {
                grade_attempt_id = param_str(&job.params, "attempt").to_owned();
                if !grade_attempt_id.is_empty()
                    && let Ok(store) = self.exam_store(&job.course)
                {
                    if !self.provider.is_offline()
                        && let Ok(attempt) = store.load_attempt(&grade_attempt_id)
                        && attempt.mode != "paper"
                        && let Ok((updated, graded)) = store.grade_locally(&grade_attempt_id)
                        && !exam::grading::has_pending(&updated)
                    {
                        job.result = Some(JobResult {
                            summary: if graded > 0 {
                                format!("Graded {graded} item(s) locally")
                            } else {
                                "Already graded".to_owned()
                            },
                            changed: Vec::new(),
                        });
                        return Ok(graded > 0);
                    }
                    if let Ok(Some(pa)) = store.pending_for(&grade_attempt_id) {
                        single_no_tools = grade_is_single(&pa);
                        grade_pending = Some(pa);
                    }
                }
            }
            _ => {}
        }

        let mut base_vars = self.build_prompt_vars(job, &course, &course_dir, &study_dir);
        if job.kind == "materials.classify" {
            base_vars.context = classify_context_value(&course_dir, course.restricted);
        } else if job.kind == "course.plan" {
            if job.params.get("update") == Some(&Value::Bool(true)) {
                let items = materials::load(&course_dir)
                    .map(|st| materials::unplanned(&st.items()))
                    .unwrap_or_default();
                base_vars.context = json!({ "new_files": items });
            }
        } else if job.kind == "exam.grade" {
            if let Some(pa) = &grade_pending {
                base_vars.context = serde_json::to_value(pa).unwrap_or(Value::Null);
                if single_no_tools && let Some(src_doc) = grade_sources(&course_dir, pa) {
                    base_vars.docs.push(src_doc);
                }
            }
        } else if job.kind == "thread.answer" && !context.is_empty() {
            base_vars.context = serde_json::to_value(&context).unwrap_or(Value::Null);
        }

        let assemble_fresh_prompt = |job_ref: &Job,
                                     step_provider: &str,
                                     attempt_idx: usize|
         -> Result<(String, String), String> {
            let mut vars = base_vars.clone();
            let mut schema = agent::prompt::schema_for(&job_ref.kind).unwrap_or_default();
            if job_ref.kind == "exam.grade" && step_provider == "codex" {
                schema = exam::CODEX_GRADE_SCHEMA.to_owned();
                vars.extra = CODEX_GRADE_NOTE.to_owned();
            }
            let mut prompt = agent::prompt::assemble(&job_ref.kind, &vars)?;
            if job_ref.kind == "thread.answer" && !context.is_empty() {
                let block = tutor::input_context(&context);
                if !prompt.contains(&block) {
                    prompt.push_str(&block);
                }
            }
            if job_ref.params.get("repair") == Some(&Value::Bool(true)) {
                prompt.push_str(REPAIR_NOTE);
            }
            let resume_of = param_str(&job_ref.params, "resume_of");
            if !resume_of.is_empty()
                && let Some(previous) = self.store.get(resume_of)
            {
                prompt.push_str(&handoff_note(&previous));
            }
            if attempt_idx > 0 {
                prompt.push_str(PARTIAL_NOTE);
            }
            if single_no_tools {
                prompt.push_str(SINGLE_CALL_NOTE);
            }
            Ok((prompt, schema))
        };

        let fresh_prompt = assemble_fresh_prompt(job, &provider, 0)?.0;
        let initial_step = model::RunStep {
            provider: provider.clone(),
            model: initial_model,
            effort: initial_effort,
        };

        let run_result =
            self.run_with_failover(job, initial_step, &tier, |job_ref, step, attempt_idx| {
                let (mut prompt, schema) =
                    assemble_fresh_prompt(job_ref, &step.provider, attempt_idx)?;
                let use_resume = attempt_idx == 0 && resume && !session.is_empty();
                if job_ref.kind == "thread.answer" && use_resume {
                    let vars = tutor::TutorVars {
                        docs: Vec::new(),
                        context: context.clone(),
                    };
                    prompt = tutor::followup_prompt(&tutor::followup_context(&vars));
                    if job_ref.params.get("repair") == Some(&Value::Bool(true)) {
                        prompt.push_str(REPAIR_NOTE);
                    }
                }
                let mut req = self.provider_request(
                    job_ref,
                    &step.provider,
                    prompt,
                    if use_resume { &session } else { "" },
                    use_resume,
                );
                if !step.model.is_empty() {
                    req.model = step.model.clone();
                }
                if !step.effort.is_empty() {
                    req.effort = Some(step.effort.clone());
                }
                req.schema = schema;
                req.no_tools = single_no_tools;
                Ok(req)
            });

        let (mut reply, used_step) = match run_result {
            Ok(pair) => pair,
            // Go defers publishChanged once the provider returns, even on error.
            Err(error) => {
                if error == "cancelled" || self.store.is_cancelled(&job.id) {
                    let finish =
                        self.finish_thread(job, Err("cancelled"), &session, resume, &provider);
                    self.publish_changed(job, &[], false);
                    finish?;
                    return Err("cancelled".to_owned());
                }
                if job.kind == "thread.answer" && resume {
                    match self.restart_tutor(job, &provider, &tier, &fresh_prompt, &error) {
                        Ok((fresh, step)) => {
                            session.clear();
                            resume = false;
                            (fresh, step)
                        }
                        Err(error) => {
                            let finish =
                                self.finish_thread(job, Err(error.as_str()), "", false, &provider);
                            self.publish_changed(job, &[], false);
                            finish?;
                            return Err(error);
                        }
                    }
                } else {
                    if job.kind == "exam.grade"
                        && !grade_attempt_id.is_empty()
                        && let Ok(store) = self.exam_store(&job.course)
                    {
                        let _ = store.mark_grading_error(
                            &grade_attempt_id,
                            &format!("grading job failed: {error}"),
                        );
                    }
                    let finish =
                        self.finish_thread(job, Err(error.as_str()), &session, resume, &provider);
                    self.publish_changed(job, &[], false);
                    finish?;
                    return Err(error);
                }
            }
        };

        let active_provider = used_step.provider.as_str();

        if job.kind == "thread.answer" && resume && reply.text.trim().is_empty() {
            let spent = std::mem::take(&mut reply);
            reply = match self.restart_tutor(
                job,
                active_provider,
                &tier,
                &fresh_prompt,
                "empty answer",
            ) {
                Ok((fresh, _)) => fresh,
                Err(error) => {
                    let finish =
                        self.finish_thread(job, Err(error.as_str()), "", false, active_provider);
                    self.publish_changed(job, &[], false);
                    finish?;
                    return Err(error);
                }
            };
            session.clear();
            resume = false;
            add_usage(&mut reply.usage, spent.usage);
            add_usage_maps(&mut reply.usage_by_provider, spent.usage_by_provider);
            add_usage_maps(&mut reply.usage_by_model, spent.usage_by_model);
        }
        apply_reply(job, &reply, &mut session, &mut resume);

        let mut exam_written = false;
        if job.kind == "thread.answer" {
            if let Some(topic) = need_request(&reply.text).map(str::to_owned) {
                self.push_log(
                    job,
                    "info",
                    &format!("The tutor asked for course pages about: {topic}"),
                );
                let mut retry_prompt = match self.state.library().course_dir(&job.course) {
                    Ok(Some(dir)) => crate::search::need_prompt(&dir, &topic),
                    _ => crate::search::no_pages_prompt(&topic),
                };
                // Go's `more`: a session continues with the short prompt; a
                // fresh run needs the original question in front of it.
                let continuing = resume && !session.is_empty();
                if !continuing {
                    retry_prompt = format!("{fresh_prompt}\n\n{retry_prompt}");
                }
                let retry = match self.provider.run_streaming(
                    self.provider_request(job, active_provider, retry_prompt, &session, continuing),
                    &mut |entry| self.push_log(job, &entry.kind, &entry.text),
                ) {
                    Ok(retry) => retry,
                    Err(error) => {
                        let finish = self.finish_thread(
                            job,
                            Err(error.as_str()),
                            &session,
                            resume,
                            active_provider,
                        );
                        self.publish_changed(job, &[], false);
                        finish?;
                        return Err(error);
                    }
                };
                let retry_text = retry.text.clone();
                add_usage(&mut reply.usage, retry.usage);
                add_usage_maps(&mut reply.usage_by_provider, retry.usage_by_provider);
                add_usage_maps(&mut reply.usage_by_model, retry.usage_by_model);
                if !retry.provider.is_empty() {
                    reply.provider = retry.provider;
                }
                if !retry.model.is_empty() {
                    reply.model = retry.model;
                }
                if retry.effort.is_some() {
                    reply.effort = retry.effort;
                }
                if !retry.session.is_empty() {
                    reply.session = retry.session;
                }
                reply.resumed |= retry.resumed;
                reply.changed.extend(retry.changed);
                if need_again(&retry_text) {
                    let error =
                        "the tutor asked for more pages twice instead of answering".to_owned();
                    apply_reply(job, &reply, &mut session, &mut resume);
                    let finish = self.finish_thread(
                        job,
                        Err(error.as_str()),
                        &session,
                        resume,
                        active_provider,
                    );
                    self.publish_changed(job, &[], false);
                    finish?;
                    return Err(error);
                }
                reply.text = retry_text;
            }

            let (text, misconceptions) = take_misconceptions(&reply.text);
            if !misconceptions.is_empty() {
                let recorded = self.exam_store(&job.course).and_then(|store| {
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
            if !self.provider.is_offline() {
                let render_lang = match course.primary_language.as_str() {
                    "en" | "fr" => Some(course.primary_language.as_str()),
                    _ => None,
                };
                let ctx = TutorReplyCtx {
                    study_dir: &study_dir,
                    lang: render_lang,
                    provider: active_provider,
                    fresh_prompt: &fresh_prompt,
                    session: &session,
                    resume,
                };
                self.process_tutor_diagrams(job, &ctx, &mut reply)?;
            }
        }

        let mut changed = std::mem::take(&mut reply.changed);
        let mut answer = reply.text.clone();
        let mut summary = if answer.trim().is_empty() {
            reply
                .structured
                .as_ref()
                .map(|value| value.to_string())
                .unwrap_or_default()
        } else {
            answer.clone()
        };

        if !self.provider.is_offline() {
            match job.kind.as_str() {
                "materials.classify" => {
                    if let Some(structured) = &reply.structured {
                        summary = self.apply_classify(&course_dir, &job.course, structured)?;
                        if !changed.iter().any(|p| p == "materials.json") {
                            changed.push("materials.json".to_owned());
                        }
                    } else if answer.trim().is_empty() {
                        return Err("the sorter returned no rules".to_owned());
                    }
                }
                "course.plan" => {
                    let _ = materials::mark_planned(&course_dir, None);
                    self.events.publish(json!({
                        "type": "changed",
                        "course": job.course,
                        "what": "materials",
                    }));
                }
                "exam.grade" if !grade_attempt_id.is_empty() => {
                    let store = self.exam_store(&job.course)?;
                    let fail_grade = |msg: &str| -> Result<(String, bool), String> {
                        let _ = store.mark_grading_error(&grade_attempt_id, msg);
                        self.publish_changed(job, &[], true);
                        Err(msg.to_owned())
                    };
                    let Some(raw) = &reply.structured else {
                        return fail_grade("the grader returned no structured output")
                            .map(|_| false);
                    };
                    let has_items = raw
                        .as_object()
                        .and_then(|m| m.get("items"))
                        .is_some_and(|v| !v.is_null());
                    if !has_items {
                        return fail_grade("invalid grading output: no items").map(|_| false);
                    }
                    let grade_output = match exam::from_codex_grade(raw) {
                        Ok(out) => out,
                        Err(e) => {
                            return fail_grade(&format!("invalid grading output: {e}"))
                                .map(|_| false);
                        }
                    };
                    let res = match exam::apply_grades(&store, &grade_attempt_id, &grade_output) {
                        Ok(res) => res,
                        Err(e) => {
                            return fail_grade(&format!("invalid grading output: {e}"))
                                .map(|_| false);
                        }
                    };
                    exam_written = true;
                    if !res.missing.is_empty() {
                        self.publish_changed(job, &[], true);
                        return Err(format!("the grader skipped items {:?}", res.missing));
                    }
                    if !grade_output.summary.is_empty() {
                        summary = grade_output.summary;
                        answer = summary.clone();
                    }
                }
                _ => {}
            }
        }

        if job.kind == "thread.answer" && summary.chars().count() > 300 {
            let truncated: String = summary.chars().take(300).collect();
            summary = format!("{truncated}…");
        }

        apply_reply(job, &reply, &mut session, &mut resume);
        self.finish_thread(job, Ok(answer.as_str()), &session, resume, active_provider)?;
        job.result = Some(JobResult {
            summary: clip(&summary, MAX_OUTPUT_CHARS),
            changed,
        });
        Ok(exam_written)
    }

    fn run_single_prompt_job(&self, job: &mut Job) -> Result<bool, String> {
        let mut course_title = String::new();
        let mut mission = String::new();
        if !job.course.is_empty() {
            if let Ok(Some(c)) = self.state.library().course(&job.course) {
                if c.restricted {
                    return Err("restricted courses cannot run AI jobs".to_owned());
                }
                course_title = c.title;
            }
            if let Ok(Some(dir)) = self.state.library().course_dir(&job.course)
                && let Ok(text) = std::fs::read_to_string(dir.join("study/mission.md"))
            {
                mission = text;
            }
        }

        let (sys_prompt, user_prompt) = match job.kind.as_str() {
            "icon.generate" => {
                let title = param_str(&job.params, "title");
                let subject_title = if title.is_empty() {
                    course_title.as_str()
                } else {
                    title
                };
                agent::prompt::build_icon_prompt(
                    subject_title,
                    param_str(&job.params, "short"),
                    param_str(&job.params, "prompt"),
                    &mission,
                )
            }
            "text.polish" => agent::prompt::build_polish_prompt(
                param_str(&job.params, "text"),
                param_str(&job.params, "kind"),
                param_str(&job.params, "lang"),
                &course_title,
            ),
            _ => unreachable!(),
        };

        let provider = self.selected_provider(job);
        let tier = job
            .tier
            .clone()
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| model::TIER_FAST.to_owned());
        let initial_step = model::RunStep {
            provider: provider.clone(),
            model: job.model.clone(),
            effort: job.effort.clone().unwrap_or_default(),
        };

        let (mut reply, _) =
            self.run_with_failover(job, initial_step, &tier, |job_ref, step, _attempt| {
                let mut req =
                    self.provider_request(job_ref, &step.provider, user_prompt.clone(), "", false);
                if !step.model.is_empty() {
                    req.model = step.model.clone();
                }
                if !step.effort.is_empty() {
                    req.effort = Some(step.effort.clone());
                }
                req.no_tools = true;
                req.system_prompt = sys_prompt.clone();
                Ok(req)
            })?;

        let mut session = String::new();
        let mut resume = false;
        apply_reply(job, &reply, &mut session, &mut resume);

        let summary = if self.provider.is_offline() {
            reply.text.clone()
        } else if job.kind == "icon.generate" {
            icons::sanitize_course_svg(&reply.text)?
        } else {
            agent::prompt::clean_polished_text(&reply.text)
        };
        let changed = std::mem::take(&mut reply.changed);
        job.result = Some(JobResult {
            summary: clip(&summary, MAX_OUTPUT_CHARS),
            changed,
        });
        Ok(false)
    }

    fn run_materials_digest(&self, job: &mut Job) -> Result<bool, String> {
        let course = self
            .state
            .library()
            .course(&job.course)
            .map_err(|error| format!("course lookup failed: {error}"))?
            .ok_or_else(|| "unknown course".to_owned())?;
        if course.restricted {
            return Err("restricted courses are not digested".to_owned());
        }
        let course_dir = self
            .state
            .library()
            .course_dir(&job.course)
            .map_err(|error| format!("course lookup failed: {error}"))?
            .ok_or_else(|| "unknown course".to_owned())?;
        let study_dir = course_dir.join("study");
        let rel = param_str(&job.params, "file").to_owned();
        if rel.is_empty() {
            return Err("file is required".to_owned());
        }
        let pdf_path = fsutil::safe_join(&course_dir, &rel).map_err(|error| error.to_string())?;
        if !pdf_path.is_file() {
            return Err(format!("PDF not found: {rel}"));
        }

        let engine: Arc<dyn pdf::PdfEngine> = match &self.pdf_factory {
            Some(factory) => factory(&course_dir),
            None => pdf::production_engine(&course_dir),
        };

        let index = digest::load(&study_dir);
        let mut pending: Vec<i32> = Vec::new();
        let mut no_text_set: HashSet<i32> = HashSet::new();
        let mut prior_model = "local".to_owned();

        let text_layer_fresh = index.files.get(&rel).is_some_and(|entry| {
            let md_ok = fsutil::safe_join(&study_dir, &digest::markdown_path(&rel))
                .is_ok_and(|p| p.is_file());
            let size_ok = pdf_path
                .metadata()
                .is_ok_and(|m| m.len() as i64 == entry.size);
            size_ok
                && md_ok
                && fsutil::sha256_file(&pdf_path).is_ok_and(|(hash, _)| hash == entry.sha256)
        });

        if let Some(entry) = index.files.get(&rel)
            && text_layer_fresh
        {
            pending = entry.figures_pending.clone();
            if let Some(m) = &entry.model {
                prior_model = m.clone();
            }
            for &n in &pending {
                let page_text = digest::pages(&study_dir, &rel, n, n);
                if page_text.trim() == format!("## p. {n}\n\n{}", digest::NO_TEXT_MARK) {
                    no_text_set.insert(n);
                }
            }
        } else {
            self.push_log(job, "info", &format!("Reading the text of {rel}"));
            let mut pages = engine
                .pages(&rel)
                .map_err(|error| format!("reading {rel}: {error}"))?;
            pdf::strip_repeated(&mut pages);
            digest::write_local(&course_dir, &rel, &pages).map_err(|e| e.to_string())?;
            for verdict in pdf::analyze(&pages) {
                if verdict.needs_vision() {
                    pending.push(verdict.n);
                    if verdict.no_text {
                        no_text_set.insert(verdict.n);
                    }
                }
            }
            digest::record_pending(&course_dir, &rel, &prior_model, &pending)
                .map_err(|e| e.to_string())?;
            self.push_log(
                job,
                "info",
                &format!(
                    "{} pages transcribed from the text layer; {} with figures or no text",
                    pages.len(),
                    pending.len()
                ),
            );
        }

        if pending.is_empty() || self.provider.is_offline() {
            self.events.publish(json!({
                "type": "changed",
                "course": job.course,
                "what": "materials",
            }));
            job.result = Some(JobResult {
                summary: format!("{rel}: transcribed without AI"),
                changed: vec![digest::markdown_path(&rel), "digest/index.json".to_owned()],
            });
            return Ok(false);
        }

        let split_at = pending.len().min(FIGURE_BATCH);
        let batch = pending[..split_at].to_vec();
        let rest_tail = pending[split_at..].to_vec();
        let pngs = engine
            .render_png(&rel, &batch, FIGURE_DPI)
            .map_err(|e| e.to_string())?;

        let figs_dir = study_dir.join("digest").join(".figures").join(&job.id);
        std::fs::create_dir_all(&figs_dir).map_err(|e| e.to_string())?;
        let _figs_guard = FiguresGuard(figs_dir.clone());

        let mut images = Vec::new();
        for &n in &batch {
            let Some(bytes) = pngs.get(&n) else {
                continue;
            };
            let img_path = figs_dir.join(format!("p-{n}.png"));
            fsutil::write_atomic(&img_path, bytes).map_err(|e| e.to_string())?;
            let needs = if no_text_set.contains(&n) {
                "text and figures"
            } else {
                "figures"
            };
            images.push(json!({
                "page": n,
                "image": img_path.to_string_lossy().replace('\\', "/"),
                "needs": needs,
            }));
        }

        self.push_log(
            job,
            "info",
            &format!("Describing the figures of {} pages", images.len()),
        );

        let mut vars = self.build_prompt_vars(job, &course, &course_dir, &study_dir);
        vars.context = json!({ "pdf": rel, "pages": images });
        let prompt = agent::prompt::assemble("materials.digest", &vars)?;
        let schema = agent::prompt::schema_for("materials.digest").unwrap_or_default();
        let provider = self.selected_provider(job);
        let tier = job
            .tier
            .clone()
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| model::TIER_FAST.to_owned());
        let initial_step = model::RunStep {
            provider,
            model: job.model.clone(),
            effort: job.effort.clone().unwrap_or_default(),
        };

        let (mut reply, used_step) =
            self.run_with_failover(job, initial_step, &tier, |job_ref, step, _attempt| {
                let mut req =
                    self.provider_request(job_ref, &step.provider, prompt.clone(), "", false);
                if !step.model.is_empty() {
                    req.model = step.model.clone();
                }
                if !step.effort.is_empty() {
                    req.effort = Some(step.effort.clone());
                }
                req.schema = schema.clone();
                Ok(req)
            })?;

        let mut session = String::new();
        let mut resume = false;
        apply_reply(job, &reply, &mut session, &mut resume);

        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct DigestPageOut {
            page: i32,
            figures: Vec<String>,
            text: String,
        }
        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct DigestVisionOut {
            pages: Vec<DigestPageOut>,
        }

        let raw = reply.structured.clone().ok_or_else(|| {
            "the figure descriptions are not valid JSON: missing output".to_owned()
        })?;
        let out: DigestVisionOut = serde_json::from_value(raw)
            .map_err(|e| format!("the figure descriptions are not valid JSON: {e}"))?;
        let want: HashSet<i32> = batch.iter().copied().collect();
        let mut adds = BTreeMap::new();
        let mut figs = 0usize;
        for pg in out.pages {
            if !want.contains(&pg.page) {
                continue;
            }
            let addition = digest::Addition {
                figures: pg.figures,
                text: if no_text_set.contains(&pg.page) {
                    pg.text
                } else {
                    String::new()
                },
            };
            figs += addition.figures.len();
            adds.insert(pg.page, addition);
        }

        digest::add_to_pages(&course_dir, &rel, &adds).map_err(|e| e.to_string())?;
        let mut rest = rest_tail.clone();
        for n in &batch {
            if !adds.contains_key(n) {
                rest.push(*n);
            }
        }
        rest.sort_unstable();
        rest.dedup();

        let used_model = if !reply.model.is_empty() {
            reply.model.clone()
        } else if !used_step.model.is_empty() {
            used_step.model.clone()
        } else {
            used_step.provider.clone()
        };
        let model_label = if !used_model.is_empty() && !prior_model.contains(&used_model) {
            format!("{prior_model} + {used_model}")
        } else {
            prior_model
        };
        digest::record_pending(&course_dir, &rel, &model_label, &rest)
            .map_err(|e| e.to_string())?;
        self.events.publish(json!({
            "type": "changed",
            "course": job.course,
            "what": "materials",
        }));

        let mut summary = format!(
            "{rel}: text transcribed locally, {figs} figures described on {} pages",
            adds.len()
        );
        if !rest_tail.is_empty() && !adds.is_empty() {
            let mut next_params = Map::new();
            next_params.insert("file".to_owned(), Value::String(rel.clone()));
            let next_job = self.enqueue_followup(Job::new(
                "materials.digest",
                &job.course,
                format!("Preparing course file: {rel}"),
                next_params,
            ));
            summary.push_str(&format!(
                "; {} pages left (task {})",
                rest.len(),
                next_job.id
            ));
        }

        let mut changed = std::mem::take(&mut reply.changed);
        for req_path in [digest::markdown_path(&rel), "digest/index.json".to_owned()] {
            if !changed.contains(&req_path) {
                changed.push(req_path);
            }
        }
        job.result = Some(JobResult {
            summary: clip(&summary, MAX_OUTPUT_CHARS),
            changed,
        });
        Ok(false)
    }

    fn apply_classify(
        &self,
        course_dir: &Path,
        course_id: &str,
        structured: &Value,
    ) -> Result<String, String> {
        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct ClassifyRuleOut {
            path: String,
            role: String,
            why: String,
        }
        #[derive(serde::Deserialize, Default)]
        #[serde(default)]
        struct ClassifyOut {
            rules: Vec<ClassifyRuleOut>,
            summary: String,
        }
        let out: ClassifyOut = serde_json::from_value(structured.clone())
            .map_err(|_| "the sorter returned no rules".to_owned())?;
        let rules: Vec<materials::Rule> = out
            .rules
            .into_iter()
            .map(|r| materials::Rule {
                path: r.path,
                role: r.role,
                by: "ai".to_owned(),
                why: (!r.why.trim().is_empty()).then(|| r.why.trim().to_owned()),
                at: None,
            })
            .collect();
        let skipped = materials::apply_ai(course_dir, &rules).map_err(|e| e.to_string())?;
        self.events.publish(json!({
            "type": "changed",
            "course": course_id,
            "what": "materials",
        }));
        let mut summary = out.summary;
        if !skipped.is_empty() {
            summary.push_str(&format!(
                " ({} rules named unknown paths and were skipped)",
                skipped.len()
            ));
        }
        Ok(summary)
    }

    fn build_prompt_vars(
        &self,
        job: &Job,
        course: &model::Course,
        course_dir: &Path,
        study_dir: &Path,
    ) -> agent::prompt::PromptVars {
        let course_json =
            std::fs::read_to_string(study_dir.join("course.json")).unwrap_or_default();
        let ui_lang = Config::load()
            .settings
            .get("ui_lang")
            .and_then(Value::as_str)
            .unwrap_or("en")
            .to_owned();
        let materials_text = if course.restricted {
            "Restricted course: the files are not listed. Read only the files the learner attached to this request."
                .to_owned()
        } else {
            materials::load(course_dir)
                .map(|st| materials::prompt_listing(&st.items()))
                .unwrap_or_else(|_| "No course files.".to_owned())
        };
        let attach = job
            .params
            .get("attach")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned))
            .collect();
        let docs = agent::prompt::collect_job_docs(
            course_dir,
            &course.primary_language,
            &job.kind,
            &job.params,
        );
        let today = timeutil::now_iso().chars().take(10).collect();
        let carrel = std::env::current_exe()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| "carrel".to_owned());

        agent::prompt::PromptVars {
            carrel,
            library_dir: self.state.library_root_display(),
            course_dir: course_dir.to_string_lossy().into_owned(),
            study_dir: study_dir.to_string_lossy().into_owned(),
            course_json,
            languages: course.languages.clone(),
            primary_language: course.primary_language.clone(),
            mode: course.mode.clone(),
            restricted: course.restricted,
            formats_doc: agent::prompt::formats_for_job(&job.kind),
            params: job.params.clone(),
            today,
            ui_lang,
            context: Value::Null,
            materials: materials_text,
            attach,
            docs,
            parts: Vec::new(),
            extra: String::new(),
        }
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

struct FiguresGuard(PathBuf);

impl Drop for FiguresGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn grade_is_single(pa: &exam::PendingAttempt) -> bool {
    !pa.needs_transcription && pa.items.iter().all(|it| it.contest.is_none())
}

fn grade_sources(course_dir: &Path, pa: &exam::PendingAttempt) -> Option<agent::prompt::Doc> {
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

fn classify_context_value(course_dir: &Path, restricted: bool) -> Value {
    let items = materials::load(course_dir)
        .map(|st| st.items())
        .unwrap_or_default();
    let mut pending_items = Vec::new();
    let mut decided_items = Vec::new();
    for it in items {
        if it.by == "auto" {
            pending_items.push(it);
        } else {
            decided_items.push(it);
        }
    }
    let format_lines = |its: &[materials::MaterialItem], limit: usize| -> Vec<String> {
        let mut out = Vec::new();
        for role in materials::ROLES {
            let subset: Vec<_> = its.iter().filter(|it| it.role == *role).cloned().collect();
            for line in materials::compact(&subset, 8) {
                out.push(format!("{line}  -> {role}"));
            }
        }
        if out.len() > limit {
            let rem = out.len() - limit;
            out.truncate(limit);
            out.push(format!("... and {rem} more"));
        }
        out
    };

    let mut peek = Map::new();
    if !restricted {
        let mut sorted = pending_items.clone();
        sorted.sort_by_key(|it| {
            let lower = it.path.to_ascii_lowercase();
            !(lower.ends_with(".pdf") || lower.ends_with(".md"))
        });
        for it in sorted {
            if peek.len() >= MAX_PEEK_FILES {
                break;
            }
            let lower = it.path.to_ascii_lowercase();
            let is_text = [
                ".md", ".txt", ".tex", ".py", ".java", ".c", ".h", ".go", ".js", ".ts", ".ex",
                ".exs", ".sql", ".rs",
            ]
            .iter()
            .any(|ext| lower.ends_with(ext));
            if !is_text {
                continue;
            }
            if let Ok(full) = fsutil::safe_join(course_dir, &it.path)
                && let Ok(mut f) = std::fs::File::open(full)
            {
                let mut buf = vec![0u8; PEEK_BYTES];
                if let Ok(n) = f.read(&mut buf) {
                    let s = String::from_utf8_lossy(&buf[..n]).trim().to_owned();
                    if !s.is_empty() {
                        peek.insert(
                            it.path.clone(),
                            Value::String(fsutil::clip_text(&s, PEEK_BYTES)),
                        );
                    }
                }
            }
        }
    }
    let mut ctx = json!({
        "course_folder": course_dir.to_string_lossy(),
        "pending": format_lines(&pending_items, 400),
        "decided": format_lines(&decided_items, 80),
    });
    if !peek.is_empty() {
        ctx["peek"] = Value::Object(peek);
    }
    ctx
}

fn clip(text: &str, max: usize) -> String {
    crate::fsutil::clip_text(text, max)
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

/// Go's second check uses the same anchored `needRe`: a NEED line inside an
/// answer is not a fresh request.
fn need_again(text: &str) -> bool {
    need_request(text).is_some()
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
        .trim_start_matches([' ', '\t'])
        .strip_prefix("MISCONCEPTION")?;
    if !rest
        .as_bytes()
        .first()
        .is_some_and(|byte| *byte == b' ' || *byte == b'\t')
    {
        return None;
    }
    let rest = rest.trim_start_matches([' ', '\t']);
    let colon = rest.find(':')?;
    let concept = &rest[..colon];
    if concept.is_empty()
        || !concept
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
    {
        return None;
    }
    let detail = rest[colon + 1..].trim_matches([' ', '\t']);
    if detail.is_empty() {
        return None;
    }
    Some((concept, detail))
}

fn add_usage_maps(
    dst: &mut Option<BTreeMap<String, JobUsage>>,
    src: Option<BTreeMap<String, JobUsage>>,
) {
    let Some(src) = src else {
        return;
    };
    let map = dst.get_or_insert_with(BTreeMap::new);
    for (key, usage) in src {
        map.entry(key)
            .and_modify(|stored| add_usage(stored, usage.clone()))
            .or_insert(usage);
    }
}

fn apply_reply(job: &mut Job, reply: &ProviderReply, session: &mut String, resume: &mut bool) {
    if !reply.provider.is_empty() {
        job.provider = reply.provider.clone();
    }
    if !reply.model.is_empty() {
        job.model = reply.model.clone();
    }
    if reply.effort.is_some() {
        job.effort = reply.effort.clone();
    }
    if !reply.session.is_empty() {
        *session = reply.session.clone();
        *resume = true;
    } else if reply.resumed {
        *resume = true;
    }
    job.usage = Some(reply.usage.clone());
    job.usage_by_provider = reply.usage_by_provider.clone();
    job.usage_by_model = reply.usage_by_model.clone();
}

fn add_usage(dst: &mut JobUsage, src: JobUsage) {
    dst.add_from(&src);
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
        assert!(!need_again("Answer.\nNEED: more"));
        assert!(need_again("  NEED: more \n"));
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

    #[test]
    fn tool_installer_runs_tools_jobs_without_provider_or_course() {
        use crate::api::jobs::JobExecutor as _;
        use std::sync::{Arc, Mutex};

        struct FakeInstaller(Mutex<Vec<String>>);
        impl super::ToolInstaller for FakeInstaller {
            fn install_d2(&self, log: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String> {
                log("Downloading D2");
                self.0.lock().unwrap().push("d2".to_owned());
                Ok("Installed D2".to_owned())
            }
            fn install_pdf(&self, log: &(dyn Fn(&str) + Send + Sync)) -> Result<String, String> {
                log("Downloading Poppler");
                self.0.lock().unwrap().push("pdf".to_owned());
                Ok("Installed Poppler".to_owned())
            }
            fn install_opencode(
                &self,
                log: &(dyn Fn(&str) + Send + Sync),
            ) -> Result<String, String> {
                log("Downloading OpenCode");
                self.0.lock().unwrap().push("opencode".to_owned());
                Ok("Free AI models are ready".to_owned())
            }
        }

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("carrel.json"), "{}").unwrap();
        let state = crate::app::AppState::new(dir.path(), "test").unwrap();
        let store = super::JobStore::default();
        let events = Arc::new(super::EventHub::default());
        let installer = Arc::new(FakeInstaller(Mutex::new(Vec::new())));
        let runtime =
            super::JobRuntime::new(state, store, events, Arc::new(super::OfflineProvider))
                .with_tool_installer(installer.clone());

        for kind in ["tools.d2", "tools.pdf", "tools.opencode"] {
            let job = super::Job::new(kind, "", "Install", serde_json::Map::new());
            let done = runtime.enqueue(job);
            assert_eq!(done.status, "done", "kind={kind} err={:?}", done.error);
            assert!(!done.log.unwrap_or_default().is_empty());
        }
        assert_eq!(*installer.0.lock().unwrap(), vec!["d2", "pdf", "opencode"]);
    }

    #[test]
    fn local_materials_digest_writes_markdown_and_index() {
        use crate::api::jobs::JobExecutor as _;
        use std::sync::Arc;

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("carrel.json"), "{}").unwrap();
        let course = dir.path().join("C");
        std::fs::create_dir_all(course.join("study")).unwrap();
        std::fs::write(
            course.join("study").join("course.json"),
            r#"{"id":"C","title":"C","primary_language":"en"}"#,
        )
        .unwrap();
        std::fs::write(course.join("slides.pdf"), b"%PDF-1.4\nfake").unwrap();
        let state = crate::app::AppState::new(dir.path(), "test").unwrap();
        let store = super::JobStore::default();
        let events = Arc::new(super::EventHub::default());
        let runtime =
            super::JobRuntime::new(state, store, events, Arc::new(super::OfflineProvider))
                .with_pdf_factory(Arc::new(|_| {
                    Arc::new(crate::pdf::ScriptedPdfEngine::new().with_pages(
                        "slides.pdf",
                        vec![crate::pdf::Page {
                            n: 1,
                            text: "Distributed Systems Intro".to_owned(),
                            ..crate::pdf::Page::default()
                        }],
                    ))
                }));

        let mut params = serde_json::Map::new();
        params.insert("file".to_owned(), serde_json::json!("slides.pdf"));
        let job = super::Job::new("materials.digest", "C", "Preparing slides.pdf", params);
        let done = runtime.enqueue(job);
        assert_eq!(done.status, "done", "err={:?}", done.error);
        assert!(course.join("study/digest/slides.pdf.md").is_file());
        assert!(course.join("study/digest/index.json").is_file());
    }
}
