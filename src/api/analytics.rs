//! `GET /api/analytics` — persistent usage/cost report.
//! Event persistence and cost estimation live in [`crate::analytics`]; the
//! `Job` conversion lives in [`crate::jobs::analytics`].

pub use crate::analytics::AnalyticsEvent;
pub use crate::jobs::analytics::{event_from_job, record_job_event};

use crate::timeutil::{format_date, monday_of_week, now_iso, parse_date, parse_rfc3339_ms};
use axum::{Json, extract::Query};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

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

impl AnalyticsTotals {
    fn add_event(&mut self, ev: &AnalyticsEvent) {
        self.input += ev.input;
        self.output += ev.output;
        self.cache_read += ev.cache_read;
        self.cache_write += ev.cache_write;
        self.cached_output += ev.cached_output;
        self.turns += ev.turns;
        self.llm_trips += ev.llm_trips;
        self.tool_calls += ev.tool_calls;
        self.duration_ms += ev.duration_ms;
        self.cost_usd += ev.cost_usd;
        self.diagrams_rendered += ev.diagrams_rendered;
        self.diagrams_redrawn += ev.diagrams_redrawn;
        self.lessons_in_syllabus += ev.lessons_in_syllabus;
        self.jobs += 1;
        self.cost_estimated |= ev.cost_estimated;
    }

    fn finalize(&mut self) {
        let n = self.jobs.max(1);
        self.total_tokens = self.input + self.output + self.cache_read + self.cached_output;
        self.duration_min = self.duration_ms as f64 / 60_000.0;
        self.avg_duration_ms = self.duration_ms as f64 / n as f64;
        self.avg_cost_usd = self.cost_usd / n as f64;
        self.avg_tokens = self.total_tokens as f64 / n as f64;
        if self.total_tokens > 0 {
            self.cache_hit_ratio =
                (self.cache_read + self.cached_output) as f64 / self.total_tokens as f64;
        }
    }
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

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AnalyticsQuery {
    course: String,
    category: String,
    task: String,
    provider: String,
    model: String,
    from: String,
    to: String,
    bucket: String,
}

fn add_totals(dst: &mut BTreeMap<String, AnalyticsTotals>, key: &str, ev: &AnalyticsEvent) {
    let key = if key.is_empty() { "other" } else { key };
    dst.entry(key.to_owned()).or_default().add_event(ev);
}

fn filter_events(events: Vec<AnalyticsEvent>, query: &AnalyticsQuery) -> Vec<AnalyticsEvent> {
    events
        .into_iter()
        .filter(|ev| {
            let day = ev.timestamp.get(..10).unwrap_or(&ev.timestamp);
            (query.course.is_empty() || ev.course == query.course)
                && (query.category.is_empty() || ev.category == query.category)
                && (query.task.is_empty() || ev.task == query.task)
                && (query.provider.is_empty() || ev.provider == query.provider)
                && (query.model.is_empty() || ev.model == query.model)
                && (query.from.is_empty() || day >= query.from.as_str())
                && (query.to.is_empty() || day <= query.to.as_str())
        })
        .collect()
}

fn event_facets(events: &[AnalyticsEvent]) -> AnalyticsFacet {
    let (mut courses, mut tasks, mut categories, mut providers, mut models) = (
        BTreeSet::new(),
        BTreeSet::new(),
        BTreeSet::new(),
        BTreeSet::new(),
        BTreeSet::new(),
    );
    for ev in events {
        if !ev.course.is_empty() {
            courses.insert(&ev.course);
        }
        if !ev.task.is_empty() {
            tasks.insert(&ev.task);
        }
        if !ev.category.is_empty() {
            categories.insert(&ev.category);
        }
        if !ev.provider.is_empty() {
            providers.insert(&ev.provider);
        }
        if !ev.model.is_empty() {
            models.insert(&ev.model);
        }
    }
    AnalyticsFacet {
        courses: courses.into_iter().cloned().collect(),
        tasks: tasks.into_iter().cloned().collect(),
        categories: categories.into_iter().cloned().collect(),
        providers: providers.into_iter().cloned().collect(),
        models: models.into_iter().cloned().collect(),
    }
}

/// Invalid buckets fall back to day; `run` keys by full timestamp and omits the
/// category so chart overlays stay per-run.
fn bucket_key(timestamp: &str, bucket: &str) -> String {
    if bucket == "run" {
        return timestamp.to_owned();
    }
    let day = timestamp.get(..10).unwrap_or(timestamp);
    if bucket != "week" {
        return day.to_owned();
    }
    week_start(timestamp, day).unwrap_or_else(|| day.to_owned())
}

/// Monday date for a full RFC3339 timestamp, keyed by its own calendar date as
/// Go does (the parsed offset does not shift the wall-clock day).
fn week_start(timestamp: &str, day: &str) -> Option<String> {
    parse_rfc3339_ms(timestamp)?;
    let date = parse_date(day)?;
    Some(format_date(monday_of_week(date)))
}

fn build_series(events: &[AnalyticsEvent], bucket: &str) -> Vec<AnalyticsBucket> {
    let bucket = if matches!(bucket, "run" | "day" | "week") {
        bucket
    } else {
        "day"
    };
    let mut groups: BTreeMap<String, Vec<&AnalyticsEvent>> = BTreeMap::new();
    for ev in events {
        let category = if bucket == "run" {
            ""
        } else {
            ev.category.as_str()
        };
        let key = format!("{}\0{category}", bucket_key(&ev.timestamp, bucket));
        groups.entry(key).or_default().push(ev);
    }
    groups
        .into_iter()
        .map(|(key, list)| {
            let (at, category) = key.split_once('\0').unwrap_or((key.as_str(), ""));
            let mut totals = AnalyticsTotals::default();
            for ev in &list {
                totals.add_event(ev);
            }
            totals.finalize();
            let first = list[0];
            AnalyticsBucket {
                bucket: at.to_owned(),
                timestamp: if at.len() == 10 {
                    format!("{at}T00:00:00Z")
                } else {
                    at.to_owned()
                },
                category: category.to_owned(),
                task: if bucket == "run" {
                    first.task.clone()
                } else {
                    String::new()
                },
                model: first.model.clone(),
                provider: first.provider.clone(),
                course: first.course.clone(),
                runs: list.len() as i64,
                duration_ms: totals.duration_ms,
                duration_min: totals.duration_min,
                cost_usd: totals.cost_usd,
                total_tokens: totals.total_tokens,
                input: totals.input,
                output: totals.output,
                cache_read: totals.cache_read,
                cache_write: totals.cache_write,
                cached_output: totals.cached_output,
                llm_trips: totals.llm_trips,
                tool_calls: totals.tool_calls,
                diagrams_rendered: totals.diagrams_rendered,
                diagrams_redrawn: totals.diagrams_redrawn,
                lessons_in_syllabus: totals.lessons_in_syllabus,
            }
        })
        .collect()
}

pub async fn report(Query(query): Query<AnalyticsQuery>) -> Json<AnalyticsReport> {
    let all = crate::analytics::events();
    let facets = event_facets(&all);
    let events = filter_events(all, &query);

    let mut totals = AnalyticsTotals::default();
    let mut by_category = BTreeMap::new();
    let mut by_task = BTreeMap::new();
    let mut by_model = BTreeMap::new();
    let mut by_provider = BTreeMap::new();
    let mut by_course = BTreeMap::new();
    let mut course_lessons: BTreeMap<String, i64> = BTreeMap::new();

    for ev in &events {
        totals.add_event(ev);
        add_totals(&mut by_category, &ev.category, ev);
        add_totals(&mut by_task, &ev.task, ev);
        add_totals(&mut by_model, &ev.model, ev);
        add_totals(&mut by_provider, &ev.provider, ev);
        add_totals(&mut by_course, &ev.course, ev);
        if ev.lessons_in_syllabus > 0 {
            let key = if ev.course.is_empty() {
                "other"
            } else {
                &ev.course
            };
            course_lessons.insert(key.to_owned(), ev.lessons_in_syllabus);
        }
    }

    let mut total_lessons = 0;
    for (name, value) in &mut by_course {
        value.lessons_in_syllabus = course_lessons.get(name).copied().unwrap_or(0);
        total_lessons += value.lessons_in_syllabus;
    }
    totals.lessons_in_syllabus = total_lessons;
    totals.finalize();
    for group in [
        &mut by_category,
        &mut by_task,
        &mut by_model,
        &mut by_provider,
        &mut by_course,
    ] {
        for value in group.values_mut() {
            value.finalize();
        }
    }

    let series = build_series(&events, &query.bucket);
    let skip = events.len().saturating_sub(500);
    let recent = events.into_iter().skip(skip).collect();
    Json(AnalyticsReport {
        generated_at: now_iso(),
        totals,
        by_category,
        by_task,
        by_model,
        by_provider,
        by_course,
        series,
        events: recent,
        facets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn week_buckets_snap_to_monday() {
        for (timestamp, expected) in [
            ("2026-11-22T12:34:56Z", "2026-11-16"),
            ("2026-11-23T00:00:00Z", "2026-11-23"),
            ("2026-01-01T10:00:00Z", "2025-12-29"),
        ] {
            assert_eq!(
                bucket_key(timestamp, "week"),
                expected,
                "timestamp {timestamp}"
            );
        }
    }

    #[test]
    fn other_buckets_and_malformed_timestamps_fall_back_to_day() {
        assert_eq!(bucket_key("not-a-timestamp", "week"), "not-a-time");
        assert_eq!(bucket_key("2026-13-45T00:00:00Z", "week"), "2026-13-45");
        assert_eq!(bucket_key("2026-11-22T12:34:56Z", "day"), "2026-11-22");
        assert_eq!(bucket_key("2026-11-22T12:34:56Z", "bogus"), "2026-11-22");
        assert_eq!(
            bucket_key("2026-11-22T12:34:56Z", "run"),
            "2026-11-22T12:34:56Z"
        );
    }
}
