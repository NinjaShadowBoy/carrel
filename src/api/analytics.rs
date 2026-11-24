//! `GET /api/analytics` — persistent usage/cost report.

use super::jobs::{Job, JobUsage, now_iso};
use axum::{Json, extract::Query};
use serde::{Deserialize, Serialize};
use serde_json::Value;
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

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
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

/// Go's `model.TaskCategory`.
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

fn number(text: &str, from: usize, to: usize) -> Option<i64> {
    text.get(from..to)?.parse().ok()
}

/// Days from 1970-01-01, after Howard Hinnant's civil calendar algorithms.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// RFC3339 UTC milliseconds, without a date dependency. Accepts `Z` and
/// numeric offsets; unparseable timestamps yield no duration.
fn epoch_millis(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() < 20
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let year = number(text, 0, 4)?;
    let month = number(text, 5, 7)?;
    let day = number(text, 8, 10)?;
    let hour = number(text, 11, 13)?;
    let minute = number(text, 14, 16)?;
    let second = number(text, 17, 19)?;

    let days = days_from_civil(year, month, day);
    let mut millis = (days * 86_400 + hour * 3_600 + minute * 60 + second) * 1000;

    let mut rest = &text[19..];
    if let Some(fraction) = rest.strip_prefix('.') {
        let digits: Vec<u8> = fraction.bytes().take_while(u8::is_ascii_digit).collect();
        if digits.is_empty() {
            return None;
        }
        let mut scale = 100;
        for digit in digits.iter().take(3) {
            millis += i64::from(digit - b'0') * scale;
            scale /= 10;
        }
        rest = &fraction[digits.len()..];
    }
    if let Some(tail) = rest.strip_prefix('Z') {
        if !tail.is_empty() {
            return None;
        }
    } else if rest.len() == 6
        && matches!(rest.as_bytes()[0], b'+' | b'-')
        && rest.as_bytes()[3] == b':'
    {
        let sign = if rest.starts_with('-') { -1 } else { 1 };
        let offset = (number(rest, 1, 3)? * 3_600 + number(rest, 4, 6)? * 60) * 1000;
        millis -= sign * offset;
    } else {
        return None;
    }
    Some(millis)
}

fn duration_between(started: Option<&str>, finished: Option<&str>) -> i64 {
    let (Some(started), Some(finished)) = (started, finished) else {
        return 0;
    };
    let (Some(start), Some(end)) = (epoch_millis(started), epoch_millis(finished)) else {
        return 0;
    };
    (end - start).max(0)
}

fn usage_number(usage: Option<&JobUsage>, get: impl FnOnce(&JobUsage) -> Option<i64>) -> i64 {
    usage.and_then(get).unwrap_or(0)
}

/// USD per 1M tokens; `cached_output` overrides the output rate when positive.
#[derive(Clone, Copy)]
struct TokenRates {
    input: f64,
    output: f64,
    read: f64,
    write: f64,
    cached_output: f64,
}

const fn rates(input: f64, output: f64, read: f64, write: f64, cached_output: f64) -> TokenRates {
    TokenRates {
        input,
        output,
        read,
        write,
        cached_output,
    }
}

const FREE: TokenRates = rates(0.0, 0.0, 0.0, 0.0, 0.0);

/// Go's `priceTable`, kept in the same order: the first `contains` match wins.
const PRICE_TABLE: &[(&str, TokenRates)] = &[
    (":free", FREE),
    ("-free", FREE),
    ("big-pickle", FREE),
    ("beam-free", FREE),
    ("opus-5", rates(5.0, 25.0, 0.5, 6.25, 0.0)),
    ("opus-4-5", rates(5.0, 25.0, 0.5, 6.25, 0.0)),
    ("haiku-4-5", rates(1.0, 5.0, 0.1, 1.25, 0.0)),
    ("haiku-3-5", rates(0.8, 4.0, 0.08, 1.0, 0.0)),
    ("haiku", rates(0.8, 4.0, 0.08, 1.0, 0.0)),
    ("sonnet-5", rates(3.0, 15.0, 0.3, 3.75, 0.0)),
    ("sonnet-4-5", rates(3.0, 15.0, 0.3, 3.75, 0.0)),
    ("sonnet-4", rates(3.0, 15.0, 0.3, 3.75, 0.0)),
    ("sonnet-3-5", rates(3.0, 15.0, 0.3, 3.75, 0.0)),
    ("sonnet", rates(3.0, 15.0, 0.3, 3.75, 0.0)),
    ("opus-4", rates(15.0, 75.0, 1.5, 18.75, 0.0)),
    ("opus-3-5", rates(15.0, 75.0, 1.5, 18.75, 0.0)),
    ("opus", rates(15.0, 75.0, 1.5, 18.75, 0.0)),
    ("gpt-6", rates(2.0, 12.0, 0.2, 2.0, 0.0)),
    ("gpt-5", rates(1.25, 10.0, 0.125, 1.25, 0.0)),
    ("gpt-4-1", rates(2.0, 8.0, 0.5, 2.0, 0.0)),
    ("gpt-4o", rates(2.5, 10.0, 0.25, 2.5, 0.0)),
    ("o4-mini", rates(1.1, 4.4, 0.275, 1.1, 0.0)),
    ("o3", rates(2.0, 8.0, 0.5, 2.0, 0.0)),
    ("codex", rates(1.25, 10.0, 0.125, 1.25, 0.0)),
    ("gemini-4-flash", rates(0.3, 2.5, 0.03, 0.3, 0.0)),
    ("gemini-3-flash", rates(0.3, 2.5, 0.03, 0.3, 0.0)),
    ("gemini-2-5-flash", rates(0.3, 2.5, 0.03, 0.3, 0.0)),
    ("flash", rates(0.3, 2.5, 0.03, 0.3, 0.0)),
    ("gemini-4-pro", rates(2.0, 12.0, 0.2, 2.0, 0.0)),
    ("gemini-3-pro", rates(2.0, 12.0, 0.2, 2.0, 0.0)),
    ("gemini-2-5-pro", rates(1.25, 10.0, 0.125, 1.25, 0.0)),
    ("gemini", rates(1.25, 10.0, 0.125, 1.25, 0.0)),
    ("deepseek-reasoner", rates(0.55, 2.19, 0.55, 2.19, 0.0)),
    ("deepseek", rates(0.27, 1.1, 0.27, 1.1, 0.0)),
    ("qwen", rates(0.2, 0.8, 0.2, 0.8, 0.0)),
    ("glm", rates(0.2, 0.8, 0.2, 0.8, 0.0)),
    ("kimi", rates(0.5, 2.0, 0.5, 2.0, 0.0)),
];

const PREFIXES: [&str; 9] = [
    "anthropic/",
    "openai/",
    "google/",
    "openrouter/",
    "opencode/",
    "kilo/",
    "model/",
    "models/",
    "github-copilot/",
];

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Length of the leftmost `-?\d{8}\b` match at `at`, if one starts there.
fn model_date_len(bytes: &[u8], at: usize) -> Option<usize> {
    let digits_at = if bytes.get(at) == Some(&b'-') {
        at + 1
    } else {
        at
    };
    let end = digits_at + 8;
    if end > bytes.len()
        || !bytes[digits_at..end].iter().all(|b| b.is_ascii_digit())
        || bytes.get(end).is_some_and(|b| is_word_byte(*b))
    {
        return None;
    }
    Some(end - at)
}

/// `modelDate.ReplaceAllString` with a std-only scanner (Go's `\b` is ASCII).
fn strip_model_dates(name: &str) -> String {
    let bytes = name.as_bytes();
    let mut out = String::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if let Some(len) = model_date_len(bytes, at) {
            at += len;
            continue;
        }
        let ch = name[at..].chars().next().unwrap_or('?');
        out.push(ch);
        at += ch.len_utf8();
    }
    out
}

/// Go's `model.EstimateCost`: `None` means the model is not in the price table.
fn estimate_cost(provider: &str, model: &str, usage: &JobUsage) -> Option<f64> {
    let trimmed = model.trim().to_lowercase();
    let name = if trimmed.is_empty() {
        provider.trim().to_lowercase()
    } else {
        trimmed
    };
    let bare = PREFIXES
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .unwrap_or(name.as_str());
    let normalized = strip_model_dates(&bare.replace('_', "-").replace('.', "-"));
    let norm = normalized.trim();
    if norm.is_empty() {
        return None;
    }
    let (_, price) = PRICE_TABLE
        .iter()
        .find(|(pattern, _)| norm.contains(pattern))?;
    let m = 1e-6_f64;
    let out_rate = if price.cached_output > 0.0 {
        price.cached_output
    } else {
        price.output
    };
    let mut usd =
        usage.input_tokens as f64 * m * price.input + usage.output_tokens as f64 * m * price.output;
    usd += usage.cache_read_tokens.unwrap_or(0) as f64 * m * price.read
        + usage.cache_write_tokens.unwrap_or(0) as f64 * m * price.write;
    usd += usage.cached_output.unwrap_or(0) as f64 * m * out_rate;
    Some(usd)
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
        status: job.status.clone(),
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
    }
}

/// Best-effort final-state recording, called by the job runtime after `finished`.
pub fn record_job_event(job: &Job) {
    super::analytics_domain::record(event_from_job(job));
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
    if epoch_millis(timestamp).is_none() {
        return None;
    }
    let bytes = day.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let (year, month, date) = (number(day, 0, 4)?, number(day, 5, 7)?, number(day, 8, 10)?);
    let days = days_from_civil(year, month, date);
    if civil_from_days(days) != (year, month, date) {
        return None;
    }
    let weekday = (days + 4).rem_euclid(7); // 1970-01-01 was a Thursday
    let (year, month, date) = civil_from_days(days - (weekday + 6) % 7);
    Some(format!("{year:04}-{month:02}-{date:02}"))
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
    let all = super::analytics_domain::events();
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

    #[test]
    fn estimate_cost_matches_go_price_table() {
        for (provider, model, matched, want) in [
            (
                "claude",
                "claude-sonnet-4-5-20250929",
                true,
                3.0 * 1e-6 * 1000.0 + 15.0 * 1e-6 * 100.0,
            ),
            (
                "openai",
                "openai/gpt-5-20250807",
                true,
                1.25e-6 * 1000.0 + 10.0e-6 * 100.0,
            ),
            (
                "google",
                "gemini-2.5-flash",
                true,
                0.3e-6 * 1000.0 + 2.5e-6 * 100.0,
            ),
            ("openrouter", "deepseek/deepseek-chat", true, 0.0),
            ("kilo", "recursive/flint-v1.0:free", true, 0.0),
            ("opencode", "big-pickle", true, 0.0),
            ("claude", "totally-unknown-model", false, 0.0),
        ] {
            let usage = JobUsage {
                input_tokens: 1000,
                output_tokens: 100,
                ..Default::default()
            };
            let got = estimate_cost(provider, model, &usage);
            assert_eq!(got.is_some(), matched, "model {model}");
            if matched && want > 0.0 {
                let usd = got.unwrap_or(f64::NAN);
                assert!((usd - want).abs() <= want * 0.001, "model {model}: {usd}");
            }
        }
        let free = estimate_cost(
            "kilo",
            "x:free",
            &JobUsage {
                input_tokens: 1_000_000,
                ..Default::default()
            },
        );
        assert_eq!(free, Some(0.0));
        let reasoning = estimate_cost(
            "openai",
            "gpt-5",
            &JobUsage {
                cached_output: Some(1_000_000),
                ..Default::default()
            },
        );
        assert_eq!(reasoning, Some(10.0));
    }
}
