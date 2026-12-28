//! Provider CLI seam, offline test stub, and real subprocess adapter.

use crate::agent;
use crate::agent::stream::ActivityDetail;
use crate::jobs::store::JobUsage;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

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
    /// Any shell command is allowed (`settings.agent_commands` = `all`).
    pub allow_commands: bool,
    pub system_prompt: String,
    pub cancel: Option<crate::procutil::CancelToken>,
}

#[derive(Clone, Debug, Default)]
pub struct ProviderLog {
    pub kind: String,
    pub text: String,
    pub detail: Option<ActivityDetail>,
}

impl ProviderLog {
    pub fn new(kind: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            text: text.into(),
            detail: None,
        }
    }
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

/// Live usage sink called when a provider emits incremental token counts.
pub type UsageSink<'a> = dyn FnMut(JobUsage) + 'a;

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

    fn run_streaming_with_usage(
        &self,
        request: ProviderRequest,
        on_log: &mut LogSink<'_>,
        _on_usage: &mut UsageSink<'_>,
    ) -> Result<ProviderReply, String> {
        self.run_streaming(request, on_log)
    }

    fn is_offline(&self) -> bool {
        false
    }

    /// Whether a backup failover step is available through this provider's
    /// detector. Scripted test doubles default to `true`.
    fn is_step_available(&self, _provider: &str) -> bool {
        true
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
            logs: vec![ProviderLog::new("info", OFFLINE_SUMMARY)],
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
    fn is_step_available(&self, provider: &str) -> bool {
        if provider == "http" {
            return agent::http::active_config().is_configured();
        }
        let Some(bin) = self.probe.find(provider) else {
            return false;
        };
        !(agent::detect::uses_env_node(&bin) && agent::detect::find_node_dir().is_none())
    }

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
        self.run_streaming_with_usage(request, on_log, &mut |_| {})
    }

    fn run_streaming_with_usage(
        &self,
        request: ProviderRequest,
        on_log: &mut LogSink<'_>,
        on_usage: &mut UsageSink<'_>,
    ) -> Result<ProviderReply, String> {
        use agent::fallback::{
            FailKind, classify, clear_pause, is_free_model_limit, mark_model_exhausted,
            pause_provider,
        };

        let provider = request.provider.as_str();
        if !agent::detect::valid_provider(provider) {
            return Err(format!("unknown provider {provider}"));
        }
        let bin = if provider == "http" {
            if !request.no_tools {
                return Err("HTTP provider only supports single-shot no_tools jobs".to_owned());
            }
            PathBuf::new()
        } else {
            let Some(bin) = self.probe.find(provider) else {
                return Err(format!(
                    "{} CLI not found",
                    agent::detect::provider_name(provider)
                ));
            };
            bin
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
            carrel: std::env::current_exe().unwrap_or_default(),
            allow_commands: request.allow_commands,
            system_prompt: request.system_prompt.clone(),
            timeout: Some(timeout),
            cancel: request.cancel.clone(),
            ..agent::run::Spec::default()
        };
        let mut changed: Vec<String> = Vec::new();
        let outcome = self.runner.run_with_usage(
            spec,
            &mut |log| {
                if let Some(ActivityDetail::FileChanged { path, .. }) = &log.detail
                    && !changed.contains(path)
                {
                    changed.push(path.clone());
                }
                on_log(ProviderLog {
                    kind: log.kind,
                    text: log.text,
                    detail: log.detail,
                });
            },
            &mut |usage| on_usage(job_usage(Some(usage))),
        );
        match outcome {
            Ok(result) => {
                clear_pause(provider);
                let session = if result.session.is_empty() {
                    request.session.clone()
                } else {
                    result.session
                };
                // Tool calls also name refused writes and files elsewhere.
                changed.retain(|path| {
                    Path::new(path).is_relative() && request.study_dir.join(path).is_file()
                });
                Ok(ProviderReply {
                    text: result.text,
                    structured: result.structured,
                    changed,
                    logs: Vec::new(),
                    usage: job_usage(result.usage),
                    provider: provider.to_owned(),
                    model: result.model,
                    effort: request.effort.clone(),
                    session: session.clone(),
                    resumed: !session.is_empty(),
                    usage_by_provider: None,
                    usage_by_model: usage_map(result.usage_by_model),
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
