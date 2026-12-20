//! Job -> analytics bridge.
//!
//! Lives in `jobs` (not `analytics`) so the dependency points one way:
//! `jobs` knows about jobs and the analytics log, while `analytics` stays a
//! pure event-log/pricing module with no knowledge of job types.

use crate::analytics::{AnalyticsEvent, AnalyticsStore, estimate_cost, record};
use crate::jobs::store::Job;
use crate::model::JobUsage;
use serde_json::Value;
use std::io;

fn task_category(task: &str) -> &'static str {
    match task {
        "thread.answer" => "question",
        "lesson.create" | "lesson.translate" | "diagram.redraw" | "reference.create"
        | "resources.find" => "lesson",
        "course.plan" => "course",
        "bank.build" | "bank.extend" | "exam.grade" => "exam",
        "materials.digest" | "materials.classify" => "digest",
        _ => "other",
    }
}

fn duration_between(started: Option<&str>, finished: Option<&str>) -> i64 {
    let (Some(started), Some(finished)) = (started, finished) else {
        return 0;
    };
    let (Some(start), Some(end)) = (
        crate::timeutil::parse_rfc3339_ms(started),
        crate::timeutil::parse_rfc3339_ms(finished),
    ) else {
        return 0;
    };
    (end - start).max(0)
}

fn usage_number(usage: Option<&JobUsage>, get: impl FnOnce(&JobUsage) -> Option<i64>) -> i64 {
    usage.and_then(get).unwrap_or(0)
}

/// Go's `eventFromJob`: one event per finished job, including failed ones.
pub fn event_from_job(job: &Job) -> AnalyticsEvent {
    let usage = job.usage.as_ref();
    let turns = usage_number(usage, |u| u.turns);
    let trips = usage_number(usage, |u| u.llm_trips);
    let duration = duration_between(job.started.as_deref(), job.finished.as_deref());
    let empty_usage = JobUsage::default();
    let cost_usage = usage.unwrap_or(&empty_usage);
    let provider_cost = cost_usage.cost_usd.unwrap_or(0.0);
    let mut cost_estimated = cost_usage.cost_estimated.unwrap_or(false);
    let cost_usd = if provider_cost == 0.0 {
        match estimate_cost(&job.provider, &job.model, cost_usage) {
            Some(usd) => {
                cost_estimated = true;
                usd
            }
            None => provider_cost,
        }
    } else {
        provider_cost
    };
    let id = job.id.strip_prefix("j-").unwrap_or(&job.id);
    AnalyticsEvent {
        id: format!("an-{id}"),
        job_id: job.id.clone(),
        timestamp: job.finished.clone().unwrap_or_default(),
        started: job.started.clone().unwrap_or_default(),
        finished: job.finished.clone().unwrap_or_default(),
        task: job.kind.clone(),
        category: task_category(&job.kind).to_owned(),
        status: job.status.as_str().to_owned(),
        course: job.course.clone(),
        lesson: job
            .params
            .get("lesson")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        provider: job.provider.clone(),
        model: job.model.clone(),
        tier: job.tier.clone().unwrap_or_default(),
        duration_ms: if duration != 0 {
            duration
        } else {
            usage_number(usage, |u| u.duration_ms)
        },
        llm_trips: if trips > 0 { trips } else { turns },
        turns,
        tool_calls: usage_number(usage, |u| u.tool_calls),
        input: usage.map_or(0, |u| u.input_tokens),
        output: usage.map_or(0, |u| u.output_tokens),
        cache_read: usage_number(usage, |u| u.cache_read_tokens),
        cache_write: usage_number(usage, |u| u.cache_write_tokens),
        cached_output: usage_number(usage, |u| u.cached_output),
        // Excludes `cache_write` so legacy totals do not double-count cache writes.
        // `cache_write` is recorded explicitly for prompt-cache metrics.
        total_tokens: usage.map_or(0, |u| {
            u.input_tokens
                + u.output_tokens
                + u.cache_read_tokens.unwrap_or(0)
                + u.cached_output.unwrap_or(0)
        }),
        cost_usd,
        cost_estimated,
        diagrams_rendered: usage_number(usage, |u| u.diagrams_rendered),
        diagrams_redrawn: usage_number(usage, |u| u.diagrams_redrawn),
        lessons_in_syllabus: usage_number(usage, |u| u.lessons_in_syllabus),
        usage_by_provider: job.usage_by_provider.clone().filter(|m| !m.is_empty()),
        usage_by_model: job.usage_by_model.clone().filter(|m| !m.is_empty()),
    }
}

/// Best-effort final-state recording, called by the job runtime after `finished`.
pub fn record_job_event(job: &Job) {
    record(event_from_job(job));
}

/// Injected startup hook: callers pass whatever job snapshot they loaded. No
/// persisted job files are read here, so tests can supply jobs directly.
pub fn startup_backfill(store: &AnalyticsStore, jobs: &[Job]) -> io::Result<()> {
    let events: Vec<AnalyticsEvent> = jobs
        .iter()
        .filter(|job| job.finished.is_some() || job.usage.is_some())
        .map(event_from_job)
        .collect();
    store.backfill(&events)
}
