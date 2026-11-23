//! `GET /api/analytics` — persistent usage/cost report.

use super::jobs::now_iso;
use axum::Json;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Default, Serialize)]
pub struct AnalyticsTotals {
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write: i64,
    pub cached_output: i64,
    pub turns: i64,
    pub llm_trips: i64,
    pub tool_calls: i64,
    pub duration_ms: i64,
    pub cost_usd: f64,
    #[serde(skip_serializing_if = "is_false")]
    pub cost_estimated: bool,
    pub diagrams_rendered: i64,
    pub diagrams_redrawn: i64,
    pub lessons_in_syllabus: i64,
    pub jobs: i64,
    pub total_tokens: i64,
    pub duration_min: f64,
    pub avg_duration_ms: f64,
    pub avg_cost_usd: f64,
    pub avg_tokens: f64,
    pub cache_hit_ratio: f64,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Serialize)]
pub struct AnalyticsBucket {
    pub bucket: String,
    pub timestamp: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub category: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub task: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub model: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub provider: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub course: String,
    pub runs: i64,
    pub duration_ms: i64,
    pub duration_min: f64,
    pub cost_usd: f64,
    pub total_tokens: i64,
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write: i64,
    pub cached_output: i64,
    pub llm_trips: i64,
    pub tool_calls: i64,
    pub diagrams_rendered: i64,
    pub diagrams_redrawn: i64,
    pub lessons_in_syllabus: i64,
}

#[derive(Debug, Serialize)]
pub struct AnalyticsEvent {
    pub id: String,
    pub job_id: String,
    pub timestamp: String,
    pub started: String,
    pub finished: String,
    pub task: String,
    pub category: String,
    pub status: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub course: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub lesson: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub provider: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub model: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tier: String,
    pub duration_ms: i64,
    pub llm_trips: i64,
    pub turns: i64,
    pub tool_calls: i64,
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write: i64,
    pub cached_output: i64,
    pub total_tokens: i64,
    pub cost_usd: f64,
    #[serde(skip_serializing_if = "is_false")]
    pub cost_estimated: bool,
    pub diagrams_rendered: i64,
    pub diagrams_redrawn: i64,
    pub lessons_in_syllabus: i64,
}

#[derive(Debug, Default, Serialize)]
pub struct AnalyticsFacet {
    pub courses: Vec<String>,
    pub tasks: Vec<String>,
    pub categories: Vec<String>,
    pub providers: Vec<String>,
    pub models: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct AnalyticsReport {
    pub generated_at: String,
    pub totals: AnalyticsTotals,
    pub by_category: BTreeMap<String, AnalyticsTotals>,
    pub by_task: BTreeMap<String, AnalyticsTotals>,
    pub by_model: BTreeMap<String, AnalyticsTotals>,
    pub by_provider: BTreeMap<String, AnalyticsTotals>,
    pub by_course: BTreeMap<String, AnalyticsTotals>,
    pub series: Vec<AnalyticsBucket>,
    pub events: Vec<AnalyticsEvent>,
    pub facets: AnalyticsFacet,
}

pub async fn report() -> Json<AnalyticsReport> {
    // shortcut: no persisted run log in this port yet, so every report is empty;
    // upgrade when RecordEvent has a Rust equivalent.
    Json(AnalyticsReport {
        generated_at: now_iso(),
        totals: AnalyticsTotals::default(),
        by_category: BTreeMap::new(),
        by_task: BTreeMap::new(),
        by_model: BTreeMap::new(),
        by_provider: BTreeMap::new(),
        by_course: BTreeMap::new(),
        series: Vec::new(),
        events: Vec::new(),
        facets: AnalyticsFacet::default(),
    })
}
