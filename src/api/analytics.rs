//! `GET /api/analytics` — persistent usage/cost report.
//! `GET /api/learning-analytics` — read-only cross-course FSRS & study analytics.
//!
//! Event persistence and cost estimation live in [`crate::analytics`]; the
//! `Job` conversion lives in [`crate::jobs::analytics`].

pub use crate::analytics::AnalyticsEvent;
pub use crate::jobs::analytics::{event_from_job, record_job_event};

use crate::api::ApiError;
use crate::app::AppState;
use crate::exam::summary::{
    Calibration, ConceptState, concept_retrievability, confidence_label, states as load_states,
};
use crate::exam::types::AttemptStatus;
use crate::fsutil;
use crate::timeutil::{
    date_from_days, days_from_date, format_date, monday_of_week, now_iso, parse_date,
    parse_rfc3339_ms, today_date,
};
use axum::{
    Json,
    extract::{Query, State},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::Path;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct StatusCounts {
    pub done: i64,
    pub failed: i64,
    pub cancelled: i64,
}

impl StatusCounts {
    fn add_status(&mut self, status: &str) {
        match status {
            "done" => self.done += 1,
            "failed" => self.failed += 1,
            "cancelled" | "canceled" => self.cancelled += 1,
            _ => {}
        }
    }
}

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
    /// `input + output + cache_read + cached_output` (excludes `cache_write`
    /// to remain backward-compatible with existing reports and pricing totals).
    pub total_tokens: i64,
    /// `input + cache_read + cache_write`.
    pub prompt_tokens: i64,
    pub duration_min: f64,
    pub avg_duration_ms: f64,
    pub avg_cost_usd: f64,
    pub avg_tokens: f64,
    pub cache_hit_ratio: f64,
    /// `cache_read / (input + cache_read + cache_write)` when denominator > 0, else `null`.
    pub prompt_cache_hit_ratio: Option<f64>,
    pub status_counts: StatusCounts,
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
        self.status_counts.add_status(&ev.status);
    }

    fn finalize(&mut self) {
        let n = self.jobs.max(1);
        self.total_tokens = self.input + self.output + self.cache_read + self.cached_output;
        self.prompt_tokens = self.input + self.cache_read + self.cache_write;
        self.duration_min = self.duration_ms as f64 / 60_000.0;
        self.avg_duration_ms = self.duration_ms as f64 / n as f64;
        self.avg_cost_usd = self.cost_usd / n as f64;
        self.avg_tokens = self.total_tokens as f64 / n as f64;
        if self.total_tokens > 0 {
            self.cache_hit_ratio =
                (self.cache_read + self.cached_output) as f64 / self.total_tokens as f64;
        }
        self.prompt_cache_hit_ratio =
            (self.prompt_tokens > 0).then(|| self.cache_read as f64 / self.prompt_tokens as f64);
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
    pub group: String,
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
    pub status_counts: StatusCounts,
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
pub struct DailyActivity {
    pub date: String,
    pub runs: i64,
    pub total_tokens: i64,
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write: i64,
    pub cached_output: i64,
    pub cost_usd: f64,
    pub duration_ms: i64,
    pub duration_min: f64,
    pub status_counts: StatusCounts,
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
    pub group_by: String,
    pub prompt_cache_hit_ratio: Option<f64>,
    pub totals: AnalyticsTotals,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prev_totals: Option<AnalyticsTotals>,
    pub by_category: BTreeMap<String, AnalyticsTotals>,
    pub by_task: BTreeMap<String, AnalyticsTotals>,
    pub by_model: BTreeMap<String, AnalyticsTotals>,
    pub by_provider: BTreeMap<String, AnalyticsTotals>,
    pub by_course: BTreeMap<String, AnalyticsTotals>,
    pub by_status: BTreeMap<String, AnalyticsTotals>,
    pub by_tier: BTreeMap<String, AnalyticsTotals>,
    pub daily_activity: Vec<DailyActivity>,
    pub series: Vec<AnalyticsBucket>,
    pub events: Vec<AnalyticsEvent>,
    pub facets: AnalyticsFacet,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AnalyticsQuery {
    pub course: String,
    pub category: String,
    pub task: String,
    pub provider: String,
    pub model: String,
    pub from: String,
    pub to: String,
    pub bucket: String,
    pub group_by: String,
}

fn add_totals(dst: &mut BTreeMap<String, AnalyticsTotals>, key: &str, ev: &AnalyticsEvent) {
    let key = if key.is_empty() { "other" } else { key };
    dst.entry(key.to_owned()).or_default().add_event(ev);
}

fn matches_non_date_filters(ev: &AnalyticsEvent, query: &AnalyticsQuery) -> bool {
    (query.course.is_empty() || ev.course == query.course)
        && (query.category.is_empty() || ev.category == query.category)
        && (query.task.is_empty() || ev.task == query.task)
        && (query.provider.is_empty() || ev.provider == query.provider)
        && (query.model.is_empty() || ev.model == query.model)
}

fn filter_events(events: &[AnalyticsEvent], query: &AnalyticsQuery) -> Vec<AnalyticsEvent> {
    events
        .iter()
        .filter(|ev| {
            let day = ev.timestamp.get(..10).unwrap_or(&ev.timestamp);
            matches_non_date_filters(ev, query)
                && (query.from.is_empty() || day >= query.from.as_str())
                && (query.to.is_empty() || day <= query.to.as_str())
        })
        .cloned()
        .collect()
}

fn previous_window(from: &str, to: &str) -> Option<(String, String)> {
    let start = days_from_date(parse_date(from)?);
    let end = days_from_date(parse_date(to)?);
    if end < start {
        return None;
    }
    let span = end - start + 1;
    let prev_from = format_date(date_from_days(start - span)?);
    let prev_to = format_date(date_from_days(start - 1)?);
    Some((prev_from, prev_to))
}

fn compute_prev_totals(
    events: &[AnalyticsEvent],
    query: &AnalyticsQuery,
) -> Option<AnalyticsTotals> {
    let (prev_from, prev_to) = previous_window(&query.from, &query.to)?;
    let mut totals = AnalyticsTotals::default();
    let mut course_lessons: BTreeMap<String, i64> = BTreeMap::new();
    for ev in events {
        let day = ev.timestamp.get(..10).unwrap_or(&ev.timestamp);
        if !matches_non_date_filters(ev, query)
            || day < prev_from.as_str()
            || day > prev_to.as_str()
        {
            continue;
        }
        totals.add_event(ev);
        if ev.lessons_in_syllabus > 0 {
            let key = if ev.course.is_empty() {
                "other"
            } else {
                &ev.course
            };
            course_lessons.insert(key.to_owned(), ev.lessons_in_syllabus);
        }
    }
    totals.lessons_in_syllabus = course_lessons.values().sum();
    totals.finalize();
    Some(totals)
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

fn normalize_group_by(raw: &str) -> &'static str {
    match raw {
        "provider" => "provider",
        "model" => "model",
        "course" => "course",
        "token" => "token",
        _ => "category",
    }
}

fn dim_key(value: &str) -> &str {
    if value.is_empty() { "other" } else { value }
}

fn uniform_field<'a>(
    list: &[&'a AnalyticsEvent],
    get: impl Fn(&'a AnalyticsEvent) -> &'a str,
) -> String {
    let Some(first) = list.first() else {
        return String::new();
    };
    let value = get(first);
    if !value.is_empty() && list.iter().all(|ev| get(ev) == value) {
        value.to_owned()
    } else {
        String::new()
    }
}

fn build_series(events: &[AnalyticsEvent], bucket: &str, group_by: &str) -> Vec<AnalyticsBucket> {
    let bucket = if matches!(bucket, "run" | "day" | "week") {
        bucket
    } else {
        "day"
    };
    let group_by = normalize_group_by(group_by);
    let mut groups: BTreeMap<String, Vec<&AnalyticsEvent>> = BTreeMap::new();
    for ev in events {
        let group_val = if bucket == "run" {
            ""
        } else {
            match group_by {
                "provider" => dim_key(&ev.provider),
                "model" => dim_key(&ev.model),
                "course" => dim_key(&ev.course),
                "token" => "token",
                _ => ev.category.as_str(),
            }
        };
        let key = format!("{}\0{group_val}", bucket_key(&ev.timestamp, bucket));
        groups.entry(key).or_default().push(ev);
    }
    groups
        .into_iter()
        .map(|(key, list)| {
            let (at, group_val) = key.split_once('\0').unwrap_or((key.as_str(), ""));
            let mut totals = AnalyticsTotals::default();
            for ev in &list {
                totals.add_event(ev);
            }
            totals.finalize();
            let (category, task, model, provider, course) = if bucket == "run" {
                let first = list[0];
                (
                    String::new(),
                    first.task.clone(),
                    first.model.clone(),
                    first.provider.clone(),
                    first.course.clone(),
                )
            } else {
                let category = if group_by == "category" {
                    group_val.to_owned()
                } else {
                    uniform_field(&list, |ev| ev.category.as_str())
                };
                let model = if group_by == "model" {
                    group_val.to_owned()
                } else {
                    uniform_field(&list, |ev| ev.model.as_str())
                };
                let provider = if group_by == "provider" {
                    group_val.to_owned()
                } else {
                    uniform_field(&list, |ev| ev.provider.as_str())
                };
                let course = if group_by == "course" {
                    group_val.to_owned()
                } else {
                    uniform_field(&list, |ev| ev.course.as_str())
                };
                (category, String::new(), model, provider, course)
            };
            AnalyticsBucket {
                bucket: at.to_owned(),
                timestamp: if at.len() == 10 {
                    format!("{at}T00:00:00Z")
                } else {
                    at.to_owned()
                },
                group: group_val.to_owned(),
                category,
                task,
                model,
                provider,
                course,
                runs: list.len() as i64,
                status_counts: totals.status_counts,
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

fn build_daily_activity(events: &[AnalyticsEvent]) -> Vec<DailyActivity> {
    let mut by_day: BTreeMap<String, AnalyticsTotals> = BTreeMap::new();
    for ev in events {
        let Some(day) = ev.timestamp.get(..10) else {
            continue;
        };
        if parse_date(day).is_none() {
            continue;
        }
        by_day.entry(day.to_owned()).or_default().add_event(ev);
    }
    by_day
        .into_iter()
        .map(|(date, mut totals)| {
            totals.finalize();
            DailyActivity {
                date,
                runs: totals.jobs,
                total_tokens: totals.total_tokens,
                input: totals.input,
                output: totals.output,
                cache_read: totals.cache_read,
                cache_write: totals.cache_write,
                cached_output: totals.cached_output,
                cost_usd: totals.cost_usd,
                duration_ms: totals.duration_ms,
                duration_min: totals.duration_min,
                status_counts: totals.status_counts,
            }
        })
        .collect()
}

pub fn build_report(all: Vec<AnalyticsEvent>, query: &AnalyticsQuery) -> AnalyticsReport {
    let facets = event_facets(&all);
    let prev_totals = compute_prev_totals(&all, query);
    let events = filter_events(&all, query);
    let group_by = normalize_group_by(&query.group_by).to_owned();

    let mut totals = AnalyticsTotals::default();
    let mut by_category = BTreeMap::new();
    let mut by_task = BTreeMap::new();
    let mut by_model = BTreeMap::new();
    let mut by_provider = BTreeMap::new();
    let mut by_course = BTreeMap::new();
    let mut by_status = BTreeMap::new();
    let mut by_tier = BTreeMap::new();
    let mut course_lessons: BTreeMap<String, i64> = BTreeMap::new();

    for ev in &events {
        totals.add_event(ev);
        add_totals(&mut by_category, &ev.category, ev);
        add_totals(&mut by_task, &ev.task, ev);
        add_totals(&mut by_model, &ev.model, ev);
        add_totals(&mut by_provider, &ev.provider, ev);
        add_totals(&mut by_course, &ev.course, ev);
        add_totals(&mut by_status, &ev.status, ev);
        add_totals(&mut by_tier, &ev.tier, ev);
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
        &mut by_status,
        &mut by_tier,
    ] {
        for value in group.values_mut() {
            value.finalize();
        }
    }

    let daily_activity = build_daily_activity(&events);
    let series = build_series(&events, &query.bucket, &group_by);
    let skip = events.len().saturating_sub(500);
    let recent = events.into_iter().skip(skip).collect();
    AnalyticsReport {
        generated_at: now_iso(),
        group_by,
        prompt_cache_hit_ratio: totals.prompt_cache_hit_ratio,
        totals,
        prev_totals,
        by_category,
        by_task,
        by_model,
        by_provider,
        by_course,
        by_status,
        by_tier,
        daily_activity,
        series,
        events: recent,
        facets,
    }
}

pub async fn report(Query(query): Query<AnalyticsQuery>) -> Json<AnalyticsReport> {
    Json(build_report(crate::analytics::events(), &query))
}

// ---------------------------------------------------------------------------
// `GET /api/learning-analytics?course=&days=` — cross-course FSRS & study view
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct LearningAnalyticsQuery {
    pub course: String,
    pub days: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct LearningCourseRef {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Default, Serialize)]
pub struct LearningOverview {
    pub due_today: i64,
    pub overdue: i64,
    pub new_cards: i64,
    pub mature_cards: i64,
    pub total_concepts: i64,
    pub mean_retrievability: Option<f64>,
    pub median_stability: Option<f64>,
    pub active_streak_days: i64,
    pub lessons_done: i64,
    pub lessons_total: i64,
    pub attempts_finished: i64,
    pub mean_score_on20: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct ForecastDay {
    pub date: String,
    pub due: i64,
    pub overdue: i64,
}

#[derive(Debug, Serialize)]
pub struct HistogramBin {
    pub label: String,
    pub count: i64,
}

#[derive(Debug, Serialize)]
pub struct LearningAttemptPoint {
    pub course: String,
    pub id: String,
    pub date: String,
    pub kind: String,
    pub mode: String,
    pub score_on20: f64,
    pub pts: f64,
    pub max: f64,
}

#[derive(Debug, Default, Serialize)]
pub struct LearningActivityDay {
    pub date: String,
    pub reviews: i64,
    pub lessons_opened: i64,
    pub lessons_completed: i64,
    pub quiz_answers: i64,
    pub total: i64,
}

#[derive(Debug, Serialize)]
pub struct LearningWeakConcept {
    pub course: String,
    pub concept: String,
    pub title: Value,
    pub topic: String,
    pub lapses: i64,
    pub confident_error: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retrievability: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stability: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub difficulty: Option<f64>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub due: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lesson_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct LearningAnalyticsReport {
    pub generated_at: String,
    pub days: i64,
    pub overview: LearningOverview,
    pub forecast: Vec<ForecastDay>,
    pub stability_bins: Vec<HistogramBin>,
    pub difficulty_bins: Vec<HistogramBin>,
    pub calibration: BTreeMap<String, Calibration>,
    pub attempts: Vec<LearningAttemptPoint>,
    pub activity: Vec<LearningActivityDay>,
    pub weak_concepts: Vec<LearningWeakConcept>,
    pub courses: Vec<LearningCourseRef>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct LessonQuizMeta {
    at: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct LessonProgressMeta {
    opened: Option<String>,
    completed: Option<String>,
    quiz: BTreeMap<String, LessonQuizMeta>,
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

fn date_prefix(raw: &str) -> Option<&str> {
    let day = raw.get(..10)?;
    parse_date(day)?;
    Some(day)
}

fn median(values: &mut [f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    let m = if values.len() % 2 == 1 {
        values[mid]
    } else {
        (values[mid - 1] + values[mid]) / 2.0
    };
    Some(round3(m))
}

fn mean(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    Some(round3(values.iter().sum::<f64>() / values.len() as f64))
}

fn active_streak(active_days: &BTreeSet<i64>, today_days: i64) -> i64 {
    let mut cursor = if active_days.contains(&today_days) {
        today_days
    } else if active_days.contains(&(today_days - 1)) {
        today_days - 1
    } else {
        return 0;
    };
    let mut streak = 0;
    while active_days.contains(&cursor) {
        streak += 1;
        cursor -= 1;
    }
    streak
}

#[derive(Default)]
struct BankConceptMeta {
    title: Value,
    topic: String,
    lessons: Vec<String>,
}

/// Read only non-secret concept metadata (`id`, `title`, `topic`, `lessons`) from `bank.json`.
fn read_bank_concepts(exam_dir: &Path) -> HashMap<String, BankConceptMeta> {
    let path = exam_dir.join("bank.json");
    let Ok(Some(bank)) = fsutil::read_json::<Value>(&path) else {
        return HashMap::new();
    };
    let Some(concepts) = bank.get("concepts").and_then(Value::as_array) else {
        return HashMap::new();
    };
    concepts
        .iter()
        .filter_map(|concept| {
            let id = concept.get("id").and_then(Value::as_str)?.to_owned();
            let title = concept.get("title").cloned().unwrap_or(Value::Null);
            let topic = concept
                .get("topic")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let lessons = concept
                .get("lessons")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            Some((
                id,
                BankConceptMeta {
                    title,
                    topic,
                    lessons,
                },
            ))
        })
        .collect()
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct AttemptScoreMeta {
    pts: f64,
    max: f64,
    on20: f64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct AttemptMeta {
    id: String,
    kind: String,
    mode: String,
    status: AttemptStatus,
    created: String,
    finished: Option<String>,
    score: Option<AttemptScoreMeta>,
}

fn read_attempt_points(course_id: &str, exam_dir: &Path) -> Vec<LearningAttemptPoint> {
    let attempts_dir = exam_dir.join("attempts");
    let Ok(entries) = fs::read_dir(&attempts_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() || !name.ends_with(".json") || name.starts_with('.') {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let attempt: AttemptMeta = match serde_json::from_slice(fsutil::strip_bom(&bytes)) {
            Ok(a) => a,
            Err(err) => {
                tracing::warn!(
                    path = %path.display(),
                    error = %err,
                    "skipping unreadable attempt in learning analytics"
                );
                continue;
            }
        };
        if attempt.status != AttemptStatus::Graded {
            continue;
        }
        let Some(score) = attempt.score else {
            continue;
        };
        let raw_date = attempt
            .finished
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&attempt.created);
        let date = raw_date.get(..10).unwrap_or(raw_date).to_owned();
        out.push(LearningAttemptPoint {
            course: course_id.to_owned(),
            id: attempt.id,
            date,
            kind: attempt.kind,
            mode: attempt.mode,
            score_on20: round3(score.on20),
            pts: round3(score.pts),
            max: round3(score.max),
        });
    }
    out
}

fn record_activity(
    map: &mut BTreeMap<String, LearningActivityDay>,
    active_days: &mut BTreeSet<i64>,
    raw_ts: &str,
    start_day: i64,
    today_days: i64,
    apply: impl FnOnce(&mut LearningActivityDay),
) {
    let Some(day) = date_prefix(raw_ts) else {
        return;
    };
    let Some(day_num) = parse_date(day).map(days_from_date) else {
        return;
    };
    active_days.insert(day_num);
    if day_num < start_day || day_num > today_days {
        return;
    }
    let entry = map
        .entry(day.to_owned())
        .or_insert_with(|| LearningActivityDay {
            date: day.to_owned(),
            ..Default::default()
        });
    apply(entry);
}

#[derive(Default)]
struct LearningAggInput {
    pub course_id: String,
    pub course_dir: std::path::PathBuf,
    pub syllabus: crate::model::Syllabus,
}

fn aggregate_learning(
    all_courses: Vec<LearningCourseRef>,
    inputs: Vec<LearningAggInput>,
    days: i64,
    today: &str,
) -> LearningAnalyticsReport {
    let days = days.clamp(7, 365);
    let today_days = parse_date(today).map(days_from_date).unwrap_or(0);
    let start_day = today_days - (days - 1);

    let mut overview = LearningOverview::default();
    let mut retrievabilities = Vec::new();
    let mut stabilities = Vec::new();
    let mut forecast_due: BTreeMap<i64, i64> = BTreeMap::new();
    let mut overdue_count = 0_i64;
    let mut stab_counts = [0_i64; 6];
    let mut diff_counts = [0_i64; 5];
    let mut cal_sums: BTreeMap<&'static str, (i64, f64)> = BTreeMap::new();
    let mut attempts = Vec::new();
    let mut activity_map: BTreeMap<String, LearningActivityDay> = BTreeMap::new();
    let mut active_days: BTreeSet<i64> = BTreeSet::new();
    let mut weak: Vec<LearningWeakConcept> = Vec::new();

    for input in inputs {
        let exam_dir = input.course_dir.join("study").join("exam");
        let syllabus_lessons = input.syllabus.concept_lessons_map();
        let bank_concepts = read_bank_concepts(&exam_dir);

        let progress_val = fsutil::read_json::<Value>(&exam_dir.join("progress.json"))
            .ok()
            .flatten();
        let concept_states: HashMap<String, ConceptState> = load_states(progress_val.as_ref());

        // Track lesson totals and per-lesson activity timestamps from syllabus lessons.
        for module in &input.syllabus.modules {
            for lesson in &module.lessons {
                if !lesson.skipped.unwrap_or(false) {
                    overview.lessons_total += 1;
                    if lesson.status == "done" {
                        overview.lessons_done += 1;
                    }
                }
                if !fsutil::valid_name(&lesson.id) {
                    continue;
                }
                let Ok(progress_path) = fsutil::safe_join(
                    &input.course_dir,
                    &format!("study/lessons/{}/progress.json", lesson.id),
                ) else {
                    continue;
                };
                let Ok(Some(lp)) = fsutil::read_json::<LessonProgressMeta>(&progress_path) else {
                    continue;
                };
                if let Some(opened) = lp.opened.as_deref() {
                    record_activity(
                        &mut activity_map,
                        &mut active_days,
                        opened,
                        start_day,
                        today_days,
                        |d| d.lessons_opened += 1,
                    );
                }
                if let Some(completed) = lp.completed.as_deref() {
                    record_activity(
                        &mut activity_map,
                        &mut active_days,
                        completed,
                        start_day,
                        today_days,
                        |d| d.lessons_completed += 1,
                    );
                }
                for quiz in lp.quiz.values() {
                    record_activity(
                        &mut activity_map,
                        &mut active_days,
                        &quiz.at,
                        start_day,
                        today_days,
                        |d| d.quiz_answers += 1,
                    );
                }
            }
        }

        // Concept totals: union of bank concepts and progress entries.
        let mut seen_ids: BTreeSet<&str> = BTreeSet::new();
        for cid in bank_concepts.keys() {
            seen_ids.insert(cid.as_str());
            if !concept_states.contains_key(cid) {
                overview.new_cards += 1;
            }
        }
        for cid in concept_states.keys() {
            seen_ids.insert(cid.as_str());
        }
        overview.total_concepts += seen_ids.len() as i64;

        for (cid, state) in &concept_states {
            if state.stability >= 21.0 {
                overview.mature_cards += 1;
            }
            if state.stability > 0.0 {
                stabilities.push(state.stability);
                let idx = if state.stability < 1.0 {
                    0
                } else if state.stability < 3.0 {
                    1
                } else if state.stability < 7.0 {
                    2
                } else if state.stability < 21.0 {
                    3
                } else if state.stability < 90.0 {
                    4
                } else {
                    5
                };
                stab_counts[idx] += 1;
            }
            if state.difficulty > 0.0 {
                let idx = if state.difficulty < 2.0 {
                    0
                } else if state.difficulty < 4.0 {
                    1
                } else if state.difficulty < 6.0 {
                    2
                } else if state.difficulty < 8.0 {
                    3
                } else {
                    4
                };
                diff_counts[idx] += 1;
            }

            let ret = concept_retrievability(state, today);
            if let Some(r) = ret {
                retrievabilities.push(r);
            }

            if let Some(due_day) = date_prefix(&state.due)
                && let Some(due_num) = parse_date(due_day).map(days_from_date)
            {
                if due_num < today_days {
                    overdue_count += 1;
                } else if due_num == today_days {
                    overview.due_today += 1;
                    *forecast_due.entry(0).or_insert(0) += 1;
                } else {
                    let offset = due_num - today_days;
                    if offset < 30 {
                        *forecast_due.entry(offset).or_insert(0) += 1;
                    }
                }
            }

            for entry in &state.history {
                record_activity(
                    &mut activity_map,
                    &mut active_days,
                    &entry.date,
                    start_day,
                    today_days,
                    |d| d.reviews += 1,
                );
                if let Some(label) = confidence_label(&entry.confidence) {
                    let bucket = cal_sums.entry(label).or_insert((0, 0.0));
                    bucket.0 += 1;
                    bucket.1 += entry.r;
                }
            }

            let troubled = state.confident_error
                || state.lapses > 0
                || ret.is_some_and(|r| r < 0.85)
                || (state.box_index <= 1 && state.seen > 0);
            if troubled {
                let meta = bank_concepts.get(cid);
                let lesson_id = meta
                    .and_then(|m| m.lessons.first().cloned())
                    .or_else(|| syllabus_lessons.get(cid).and_then(|ls| ls.first().cloned()));
                weak.push(LearningWeakConcept {
                    course: input.course_id.clone(),
                    concept: cid.clone(),
                    title: meta
                        .map(|m| m.title.clone())
                        .unwrap_or_else(|| Value::String(cid.clone())),
                    topic: meta.map(|m| m.topic.clone()).unwrap_or_default(),
                    lapses: state.lapses,
                    confident_error: state.confident_error,
                    retrievability: ret,
                    stability: (state.stability > 0.0).then(|| round3(state.stability)),
                    difficulty: (state.difficulty > 0.0).then(|| round3(state.difficulty)),
                    due: state.due.clone(),
                    lesson_id,
                });
            }
        }

        attempts.extend(read_attempt_points(&input.course_id, &exam_dir));
    }

    overview.overdue = overdue_count;
    overview.mean_retrievability = mean(&retrievabilities);
    overview.median_stability = median(&mut stabilities);
    overview.active_streak_days = active_streak(&active_days, today_days);

    attempts.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.id.cmp(&b.id)));
    overview.attempts_finished = attempts.len() as i64;
    let scores: Vec<f64> = attempts.iter().map(|a| a.score_on20).collect();
    overview.mean_score_on20 = mean(&scores);

    let forecast = (0..30_i64)
        .filter_map(|offset| {
            let date = format_date(date_from_days(today_days + offset)?);
            Some(ForecastDay {
                date,
                due: forecast_due.get(&offset).copied().unwrap_or(0),
                overdue: if offset == 0 { overdue_count } else { 0 },
            })
        })
        .collect();

    let stability_labels = ["<1d", "1–3d", "3–7d", "7–21d", "21–90d", "90d+"];
    let stability_bins = stability_labels
        .iter()
        .zip(stab_counts)
        .map(|(label, count)| HistogramBin {
            label: (*label).to_owned(),
            count,
        })
        .collect();

    let difficulty_labels = ["1–2", "2–4", "4–6", "6–8", "8–10"];
    let difficulty_bins = difficulty_labels
        .iter()
        .zip(diff_counts)
        .map(|(label, count)| HistogramBin {
            label: (*label).to_owned(),
            count,
        })
        .collect();

    let calibration = cal_sums
        .into_iter()
        .map(|(label, (n, sum))| {
            (
                label.to_owned(),
                Calibration {
                    n,
                    mean: round3(sum / n as f64),
                },
            )
        })
        .collect();

    let activity = (start_day..=today_days)
        .filter_map(|day_num| {
            let date = format_date(date_from_days(day_num)?);
            let mut row = activity_map
                .remove(&date)
                .unwrap_or_else(|| LearningActivityDay {
                    date,
                    ..Default::default()
                });
            row.total = row.reviews + row.lessons_opened + row.lessons_completed + row.quiz_answers;
            Some(row)
        })
        .collect();

    weak.sort_by(|a, b| {
        b.confident_error
            .cmp(&a.confident_error)
            .then_with(|| {
                let ar = a.retrievability.unwrap_or(f64::INFINITY);
                let br = b.retrievability.unwrap_or(f64::INFINITY);
                ar.total_cmp(&br)
            })
            .then_with(|| b.lapses.cmp(&a.lapses))
            .then_with(|| {
                let a_s = a.stability.unwrap_or(f64::INFINITY);
                let b_s = b.stability.unwrap_or(f64::INFINITY);
                a_s.total_cmp(&b_s)
            })
            .then_with(|| a.course.cmp(&b.course))
            .then_with(|| a.concept.cmp(&b.concept))
    });
    weak.truncate(12);

    LearningAnalyticsReport {
        generated_at: now_iso(),
        days,
        overview,
        forecast,
        stability_bins,
        difficulty_bins,
        calibration,
        attempts,
        activity,
        weak_concepts: weak,
        courses: all_courses,
    }
}

pub async fn learning_analytics(
    State(state): State<AppState>,
    Query(query): Query<LearningAnalyticsQuery>,
) -> Result<Json<LearningAnalyticsReport>, ApiError> {
    let library = state.library();
    let all_courses = library.courses()?;
    let mut course_refs = Vec::new();
    let mut selected_ids = Vec::new();

    if !query.course.is_empty() {
        if !fsutil::valid_name(&query.course) {
            return Err(ApiError::NotFound("unknown course"));
        }
        let target = library
            .course(&query.course)?
            .ok_or(ApiError::NotFound("unknown course"))?;
        if target.restricted {
            return Err(ApiError::Forbidden(
                "restricted courses are excluded from learning analytics".to_owned(),
            ));
        }
        selected_ids.push(target.id);
    }

    for course in all_courses {
        if course.restricted {
            continue;
        }
        if query.course.is_empty() {
            selected_ids.push(course.id.clone());
        }
        course_refs.push(LearningCourseRef {
            id: course.id,
            title: course.title,
        });
    }

    let root_display = state.library_root_display();
    let root = Path::new(&root_display);
    let mut inputs = Vec::new();
    for id in selected_ids {
        if !fsutil::valid_name(&id) {
            continue;
        }
        let Ok(course_dir) = fsutil::safe_join(root, &id) else {
            continue;
        };
        let syllabus = library.syllabus(&id).unwrap_or_default();
        inputs.push(LearningAggInput {
            course_id: id,
            course_dir,
            syllabus,
        });
    }

    let today = today_date();
    let days = query.days.unwrap_or(90).clamp(7, 365);
    Ok(Json(aggregate_learning(course_refs, inputs, days, &today)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Module, Syllabus, SyllabusLesson};
    use serde_json::json;

    fn sample_event(
        id: &str,
        timestamp: &str,
        category: &str,
        provider: &str,
        model: &str,
        course: &str,
        status: &str,
    ) -> AnalyticsEvent {
        AnalyticsEvent {
            id: id.to_owned(),
            job_id: format!("j-{id}"),
            timestamp: timestamp.to_owned(),
            task: "lesson.create".to_owned(),
            category: category.to_owned(),
            status: status.to_owned(),
            course: course.to_owned(),
            provider: provider.to_owned(),
            model: model.to_owned(),
            tier: "deep".to_owned(),
            input: 100,
            output: 50,
            cache_read: 300,
            cache_write: 100,
            cached_output: 10,
            cost_usd: 0.25,
            duration_ms: 60_000,
            ..Default::default()
        }
    }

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

    #[test]
    fn build_report_groups_without_list0_overwrite_and_computes_prev_window() {
        let events = vec![
            sample_event(
                "prev",
                "2026-05-01T10:00:00Z",
                "lesson",
                "claude",
                "sonnet",
                "GDGE",
                "done",
            ),
            sample_event(
                "cur-1",
                "2026-05-05T10:00:00Z",
                "lesson",
                "claude",
                "sonnet",
                "GDGE",
                "done",
            ),
            sample_event(
                "cur-2",
                "2026-05-05T11:00:00Z",
                "lesson",
                "opencode",
                "big-pickle",
                "SD",
                "failed",
            ),
            sample_event(
                "cur-3",
                "2026-05-06T12:00:00Z",
                "exam",
                "claude",
                "sonnet",
                "GDGE",
                "cancelled",
            ),
        ];

        let query = AnalyticsQuery {
            from: "2026-05-05".to_owned(),
            to: "2026-05-06".to_owned(),
            bucket: "day".to_owned(),
            group_by: "category".to_owned(),
            ..Default::default()
        };
        let report = build_report(events.clone(), &query);

        assert_eq!(report.totals.jobs, 3);
        // total_tokens excludes cache_write: 100 + 50 + 300 + 10 = 460 per event
        assert_eq!(report.totals.total_tokens, 3 * 460);
        // prompt_tokens includes cache_write: 100 + 300 + 100 = 500 per event
        assert_eq!(report.totals.prompt_tokens, 3 * 500);
        // prompt_cache_hit_ratio = 300 / 500 = 0.6
        assert_eq!(report.prompt_cache_hit_ratio, Some(0.6));
        assert_eq!(report.totals.prompt_cache_hit_ratio, Some(0.6));
        assert_eq!(report.by_status["done"].jobs, 1);
        assert_eq!(report.by_status["failed"].jobs, 1);
        assert_eq!(report.by_status["cancelled"].jobs, 1);
        assert_eq!(report.by_tier["deep"].jobs, 3);

        // Preceding equal-length window is 2026-05-03..=2026-05-04 (0 events).
        let prev = report.prev_totals.as_ref().expect("prev_totals present");
        assert_eq!(prev.jobs, 0);
        assert_eq!(prev.prompt_cache_hit_ratio, None);

        // Mixed provider/model/course in 2026-05-05 lesson bucket must NOT overwrite with list[0].
        let mixed = report
            .series
            .iter()
            .find(|b| b.bucket == "2026-05-05" && b.category == "lesson")
            .expect("lesson bucket");
        assert_eq!(mixed.runs, 2);
        assert_eq!(mixed.provider, "");
        assert_eq!(mixed.model, "");
        assert_eq!(mixed.course, "");
        assert_eq!(
            mixed.status_counts,
            StatusCounts {
                done: 1,
                failed: 1,
                cancelled: 0
            }
        );

        // Daily activity is aggregated per day regardless of bucket/group_by.
        assert_eq!(report.daily_activity.len(), 2);
        assert_eq!(report.daily_activity[0].date, "2026-05-05");
        assert_eq!(report.daily_activity[0].runs, 2);
        assert_eq!(report.daily_activity[1].date, "2026-05-06");
        assert_eq!(report.daily_activity[1].runs, 1);

        // group_by=provider splits 2026-05-05 into claude and opencode buckets.
        let by_provider = build_report(
            events.clone(),
            &AnalyticsQuery {
                from: "2026-05-05".to_owned(),
                to: "2026-05-06".to_owned(),
                bucket: "day".to_owned(),
                group_by: "provider".to_owned(),
                ..Default::default()
            },
        );
        assert_eq!(by_provider.group_by, "provider");
        assert_eq!(by_provider.series.len(), 3);
        assert!(by_provider.series.iter().any(|b| b.bucket == "2026-05-05"
            && b.provider == "opencode"
            && b.group == "opencode"));

        // group_by=token collapses each day into one row with full token split.
        let by_token = build_report(
            events,
            &AnalyticsQuery {
                from: "2026-05-05".to_owned(),
                to: "2026-05-06".to_owned(),
                bucket: "week".to_owned(),
                group_by: "token".to_owned(),
                ..Default::default()
            },
        );
        assert_eq!(by_token.group_by, "token");
        assert_eq!(by_token.series.len(), 1);
        assert_eq!(by_token.series[0].group, "token");
        assert_eq!(by_token.series[0].runs, 3);
        assert_eq!(by_token.series[0].cache_write, 300);
        assert_eq!(by_token.daily_activity.len(), 2);
    }

    #[test]
    fn aggregate_learning_computes_fsrs_distributions_streak_and_weak_concepts() {
        let dir = tempfile::tempdir().unwrap();
        let cdir = dir.path().join("GDGE");
        let exam_dir = cdir.join("study").join("exam");
        let attempts_dir = exam_dir.join("attempts");
        let lesson_dir = cdir.join("study").join("lessons").join("0001-intro");
        fs::create_dir_all(&attempts_dir).unwrap();
        fs::create_dir_all(&lesson_dir).unwrap();

        fs::write(
            exam_dir.join("bank.json"),
            serde_json::to_vec(&json!({
                "concepts": [
                    {"id": "c1", "topic": "t1", "title": {"en": "C1"}, "lessons": ["0001-intro"], "variants": [{"id": "v1", "key": "SECRET"}]},
                    {"id": "c2", "topic": "t1", "title": {"en": "C2"}},
                    {"id": "c3", "topic": "t1", "title": {"en": "C3"}}
                ]
            }))
            .unwrap(),
        )
        .unwrap();

        fs::write(
            exam_dir.join("progress.json"),
            serde_json::to_vec(&json!({
                "concepts": {
                    "c1": {
                        "box": 1, "lapses": 2, "seen": 3, "confident_error": true,
                        "due": "2026-05-09", "stability": 2.0, "difficulty": 7.5, "reps": 3,
                        "history": [
                            {"date": "2026-05-10T09:00:00Z", "r": 0.0, "confidence": 3},
                            {"date": "2026-05-11T09:00:00Z", "r": 1.0, "confidence": "guess"}
                        ]
                    },
                    "c2": {
                        "box": 4, "lapses": 0, "seen": 5, "confident_error": false,
                        "due": "2026-05-15", "stability": 30.0, "difficulty": 3.0, "reps": 5,
                        "history": [
                            {"date": "2026-05-01T09:00:00Z", "r": 1.0, "confidence": 2}
                        ]
                    }
                }
            }))
            .unwrap(),
        )
        .unwrap();

        fs::write(
            attempts_dir.join("a-1.json"),
            serde_json::to_vec(&json!({
                "id": "a-1", "course": "GDGE", "mode": "screen", "kind": "exam",
                "status": "graded", "created": "2026-05-10T10:00:00Z",
                "finished": "2026-05-10T10:30:00Z", "limit_min": 30, "bank_version": 1,
                "score": {"pts": 15.0, "max": 20.0, "on20": 15.0, "pending_items": 0},
                "items": [{"n": 1, "q": {"key": "NEVER_EXPOSE", "rubric": [{"pts": 1}]}}]
            }))
            .unwrap(),
        )
        .unwrap();

        fs::write(
            lesson_dir.join("progress.json"),
            serde_json::to_vec(&json!({
                "status": "done",
                "opened": "2026-05-09T08:00:00Z",
                "completed": "2026-05-10T08:00:00Z",
                "quiz": {"q1": {"answer": "A", "correct": true, "at": "2026-05-11T08:00:00Z"}}
            }))
            .unwrap(),
        )
        .unwrap();

        let syllabus = Syllabus {
            modules: vec![Module {
                id: "m1".to_owned(),
                title: json!("M1"),
                lessons: vec![SyllabusLesson {
                    id: "0001-intro".to_owned(),
                    title: json!("Intro"),
                    status: "done".to_owned(),
                    concepts: vec!["c1".to_owned()],
                    ..Default::default()
                }],
            }],
            ..Default::default()
        };

        let report = aggregate_learning(
            vec![LearningCourseRef {
                id: "GDGE".to_owned(),
                title: "Distributed DBs".to_owned(),
            }],
            vec![LearningAggInput {
                course_id: "GDGE".to_owned(),
                course_dir: cdir,
                syllabus,
            }],
            7,
            "2026-05-11",
        );

        assert_eq!(report.days, 7);
        assert_eq!(report.overview.total_concepts, 3);
        assert_eq!(report.overview.new_cards, 1);
        assert_eq!(report.overview.mature_cards, 1);
        assert_eq!(report.overview.overdue, 1);
        assert_eq!(report.overview.due_today, 0);
        assert_eq!(report.overview.median_stability, Some(16.0));
        assert_eq!(report.overview.active_streak_days, 3);
        assert_eq!(report.overview.lessons_done, 1);
        assert_eq!(report.overview.lessons_total, 1);
        assert_eq!(report.overview.attempts_finished, 1);
        assert_eq!(report.overview.mean_score_on20, Some(15.0));

        assert_eq!(report.forecast.len(), 30);
        assert_eq!(report.forecast[0].date, "2026-05-11");
        assert_eq!(report.forecast[0].overdue, 1);
        assert_eq!(report.forecast[4].date, "2026-05-15");
        assert_eq!(report.forecast[4].due, 1);

        assert_eq!(report.stability_bins[1].label, "1–3d");
        assert_eq!(report.stability_bins[1].count, 1);
        assert_eq!(report.stability_bins[4].label, "21–90d");
        assert_eq!(report.stability_bins[4].count, 1);

        assert_eq!(report.difficulty_bins[1].label, "2–4");
        assert_eq!(report.difficulty_bins[1].count, 1);
        assert_eq!(report.difficulty_bins[3].label, "6–8");
        assert_eq!(report.difficulty_bins[3].count, 1);

        assert_eq!(report.calibration["sure"].n, 1);
        assert_eq!(report.calibration["sure"].mean, 0.0);
        assert_eq!(report.calibration["guess"].n, 1);
        assert_eq!(report.calibration["guess"].mean, 1.0);
        assert_eq!(report.calibration["unsure"].n, 1);
        assert_eq!(report.calibration["unsure"].mean, 1.0);

        assert_eq!(report.weak_concepts.len(), 1);
        assert_eq!(report.weak_concepts[0].concept, "c1");
        assert_eq!(
            report.weak_concepts[0].lesson_id.as_deref(),
            Some("0001-intro")
        );

        assert_eq!(report.activity.len(), 7);
        let today_row = &report.activity[6];
        assert_eq!(today_row.date, "2026-05-11");
        assert_eq!(today_row.reviews, 1);
        assert_eq!(today_row.quiz_answers, 1);
        assert_eq!(today_row.total, 2);

        let serialized = serde_json::to_string(&report).unwrap();
        assert!(!serialized.contains("SECRET"));
        assert!(!serialized.contains("NEVER_EXPOSE"));
        assert!(!serialized.contains("rubric"));
    }
}
