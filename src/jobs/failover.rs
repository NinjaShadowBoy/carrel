//! Provider routing, pause/fallback chains, tutor session restart, and usage merging.

use super::provider::{ProviderReply, ProviderRequest};
use super::queue::JobRuntime;
use super::store::{ActivityDetail, Job, JobUsage, param_str};
use crate::agent;
use crate::config::Config;
use crate::{model, tutor};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Always keeps the primary step (`idx == 0`) so a misconfigured chosen
/// provider reports its real actionable error; drops unavailable backups.
pub(super) fn filter_available_steps<F>(
    steps: Vec<model::RunStep>,
    mut is_available: F,
) -> Vec<model::RunStep>
where
    F: FnMut(&model::RunStep) -> bool,
{
    steps
        .into_iter()
        .enumerate()
        .filter(|(idx, step)| *idx == 0 || is_available(step))
        .map(|(_, step)| step)
        .collect()
}

impl JobRuntime {
    pub(super) fn selected_provider(&self, job: &Job) -> String {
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

    pub(super) fn provider_request(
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
        // The prompt already holds the lesson and its pages: with tools the tutor
        // would wander through the course folder instead of answering.
        let tutor = job.kind == "thread.answer";
        ProviderRequest {
            kind: job.kind.clone(),
            no_tools: tutor,
            system_prompt: if tutor {
                super::handlers::TUTOR_SYSTEM_PROMPT.to_owned()
            } else {
                String::new()
            },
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
            allow_commands: setting("agent_commands") == "all",
            cancel: Some(self.store.register_cancel(&job.id)),
            ..ProviderRequest::default()
        }
    }

    pub(super) fn run_with_failover<F>(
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
            let job_id = job.id.clone();
            let reply = self.provider.run_streaming_with_usage(
                req,
                &mut |entry| self.push_log_entry(job, &entry.kind, &entry.text, entry.detail),
                &mut |u| self.push_usage_id(&job_id, &u, u.duration_ms.unwrap_or(0).max(0) as u64),
            )?;
            self.flush_live_logs_sse(job);
            return Ok((reply, initial_step));
        }
        let settings = Config::load().settings;
        let raw_steps =
            model::fallback_chain_for_job(&settings, initial_step.clone(), tier, &job.kind);
        let steps = filter_available_steps(raw_steps, |step| {
            self.provider.is_step_available(&step.provider)
        });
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
                && let Some(bin) = agent::detect::find_binary("opencode")
            {
                let live = agent::opencode::live_models("opencode", &bin);
                let missing_live =
                    !live.is_empty() && !live.iter().any(|m| m == &active_step.model);
                let exhausted = agent::fallback::model_exhausted("opencode", &active_step.model);
                if missing_live || exhausted {
                    tried_oc_free.insert(active_step.model.clone());
                    if let Some(alt) = agent::opencode::next_free(&bin, tier, &tried_oc_free) {
                        if missing_live {
                            self.push_log(
                                job,
                                "info",
                                &format!(
                                    "OpenCode model {} is no longer listed; switching to {alt}",
                                    active_step.model
                                ),
                            );
                        }
                        active_step.model = alt;
                    } else if has_more {
                        continue;
                    }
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
                let job_id = job.id.clone();
                let started_at = Instant::now();
                let run_res = self.provider.run_streaming_with_usage(
                    req,
                    &mut |entry| self.push_log_entry(job, &entry.kind, &entry.text, entry.detail),
                    &mut |u| {
                        let elapsed = u
                            .duration_ms
                            .filter(|&d| d >= 0)
                            .map_or_else(|| started_at.elapsed().as_millis() as u64, |d| d as u64);
                        self.push_usage_id(&job_id, &u, elapsed);
                    },
                );
                self.flush_live_logs_sse(job);
                match run_res {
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
                        let err_lower = err.to_lowercase();
                        let oc_model_err = err_lower.contains("unexpected server error")
                            || err_lower.contains("model not found")
                            || err_lower.contains("unknown model")
                            || err_lower.contains("not available");
                        if active_step.provider == "opencode"
                            && (agent::fallback::is_free_model_limit(&err) || oc_model_err)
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
                                let from_provider = active_step.provider.clone();
                                let reason = if oc_model_err {
                                    "model unavailable"
                                } else {
                                    "usage limit"
                                };
                                self.push_log_entry(
                                    job,
                                    "info",
                                    &format!(
                                        "OpenCode free model {} failed ({reason}); switching to {next_model}",
                                        active_step.model
                                    ),
                                    Some(ActivityDetail::Failover {
                                        from_provider: from_provider.clone(),
                                        to_provider: from_provider,
                                        to_model: next_model.clone(),
                                        reason: reason.to_owned(),
                                    }),
                                );
                                active_step.model = next_model.clone();
                                job.model = next_model;
                                self.save(job);
                                self.publish_job(job);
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
                            let reason = match kind {
                                agent::fallback::FailKind::Limit => "a usage limit",
                                _ => "an auth error",
                            };
                            self.push_log_entry(
                                job,
                                "info",
                                &format!(
                                    "Provider {} hit {reason}; handing over to {} ({})",
                                    active_step.provider, next.provider, next.model
                                ),
                                Some(ActivityDetail::Failover {
                                    from_provider: active_step.provider.clone(),
                                    to_provider: next.provider.clone(),
                                    to_model: next.model.clone(),
                                    reason: reason.to_owned(),
                                }),
                            );
                            job.provider = next.provider.clone();
                            job.model = next.model.clone();
                            job.effort = (!next.effort.is_empty()).then(|| next.effort.clone());
                            self.save(job);
                            self.publish_job(job);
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

    /// pause/failover and cancellation).
    pub(super) fn restart_tutor(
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
        let root = self.state.library_root_display();
        if let Err(error) = tutor::drop_tutor_session(Path::new(&root), &job.course, lesson) {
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
}

pub(super) fn clip(text: &str, max: usize) -> String {
    crate::fsutil::clip_text(text, max)
}

pub(super) fn add_usage_maps(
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

pub(super) fn apply_reply(
    job: &mut Job,
    reply: &ProviderReply,
    session: &mut String,
    resume: &mut bool,
) {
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

pub(super) fn add_usage(dst: &mut JobUsage, src: JobUsage) {
    dst.add_from(&src);
}

#[cfg(test)]
mod tests {
    use super::filter_available_steps;
    use crate::model::RunStep;

    fn step(provider: &str) -> RunStep {
        RunStep {
            provider: provider.to_owned(),
            model: String::new(),
            effort: String::new(),
        }
    }

    #[test]
    fn filter_available_steps_keeps_primary_and_drops_unavailable_backups() {
        let raw = vec![
            step("opencode"),
            step("claude"),
            step("codex"),
            step("kilo"),
        ];
        let filtered = filter_available_steps(raw, |s| s.provider == "kilo");
        let ids: Vec<&str> = filtered.iter().map(|s| s.provider.as_str()).collect();
        assert_eq!(ids, vec!["opencode", "kilo"]);
    }
}
