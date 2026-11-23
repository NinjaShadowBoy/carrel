//! `GET /api/usage` — token/cost sums.

use super::jobs::{JobStore, JobUsage};
use axum::{Json, extract::Query};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Serialize)]
pub struct UsageSummary {
    pub total: JobUsage,
    pub by_course: BTreeMap<String, JobUsage>,
    pub by_provider: BTreeMap<String, JobUsage>,
    pub by_type: BTreeMap<String, JobUsage>,
}

#[derive(Debug, Deserialize)]
pub struct UsageQuery {
    #[serde(default)]
    pub course: String,
}

fn sum_i64(a: Option<i64>, b: Option<i64>) -> Option<i64> {
    let total = a.unwrap_or(0) + b.unwrap_or(0);
    (total != 0).then_some(total)
}

fn sum_f64(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    let total = a.unwrap_or(0.0) + b.unwrap_or(0.0);
    (total != 0.0).then_some(total)
}

fn or_bool(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    let value = a.unwrap_or(false) || b.unwrap_or(false);
    value.then_some(value)
}

/// Go's `JobUsage.Add`: zero totals collapse back to `None` so serde keeps
/// the `omitempty` shape of the Go wire type.
fn add_usage(dst: &mut JobUsage, src: &JobUsage) {
    dst.input_tokens += src.input_tokens;
    dst.output_tokens += src.output_tokens;
    dst.cache_read_tokens = sum_i64(dst.cache_read_tokens, src.cache_read_tokens);
    dst.cache_write_tokens = sum_i64(dst.cache_write_tokens, src.cache_write_tokens);
    dst.cached_output = sum_i64(dst.cached_output, src.cached_output);
    dst.turns = sum_i64(dst.turns, src.turns);
    dst.llm_trips = sum_i64(dst.llm_trips, src.llm_trips);
    dst.tool_calls = sum_i64(dst.tool_calls, src.tool_calls);
    dst.duration_ms = sum_i64(dst.duration_ms, src.duration_ms);
    dst.cost_usd = sum_f64(dst.cost_usd, src.cost_usd);
    dst.cost_estimated = or_bool(dst.cost_estimated, src.cost_estimated);
    dst.diagrams_rendered = sum_i64(dst.diagrams_rendered, src.diagrams_rendered);
    dst.diagrams_redrawn = sum_i64(dst.diagrams_redrawn, src.diagrams_redrawn);
    dst.lessons_in_syllabus = sum_i64(dst.lessons_in_syllabus, src.lessons_in_syllabus);
    dst.jobs = sum_i64(dst.jobs, src.jobs);
}

fn bump_jobs(usage: &mut JobUsage) {
    usage.jobs = Some(usage.jobs.unwrap_or(0) + 1);
}

fn add_group(map: &mut BTreeMap<String, JobUsage>, key: &str, usage: &JobUsage) {
    let entry = map.entry(key.to_owned()).or_default();
    add_usage(entry, usage);
    bump_jobs(entry);
}

fn provider_key(name: &str) -> &str {
    if name.is_empty() { "unknown" } else { name }
}

pub async fn summary(
    axum::extract::Extension(store): axum::extract::Extension<JobStore>,
    Query(query): Query<UsageQuery>,
) -> Json<UsageSummary> {
    let mut total = JobUsage::default();
    let mut by_course = BTreeMap::new();
    let mut by_provider = BTreeMap::new();
    let mut by_type = BTreeMap::new();

    for job in store.with_usage() {
        if !query.course.is_empty() && job.course != query.course {
            continue;
        }
        let Some(usage) = job.usage.as_ref() else {
            continue;
        };
        add_usage(&mut total, usage);
        bump_jobs(&mut total);
        add_group(&mut by_course, &job.course, usage);
        add_group(&mut by_type, &job.kind, usage);
        match job
            .usage_by_provider
            .as_ref()
            .filter(|split| !split.is_empty())
        {
            Some(split) => {
                for (provider, part) in split {
                    add_group(&mut by_provider, provider_key(provider), part);
                }
            }
            None => add_group(&mut by_provider, provider_key(&job.provider), usage),
        }
    }

    Json(UsageSummary {
        total,
        by_course,
        by_provider,
        by_type,
    })
}
