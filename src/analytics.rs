//! Persistent analytics event log: `<config_dir>/jobs/analytics.jsonl`, plus
//! job-to-event conversion and token cost estimation.

use crate::jobs::store::{Job, JobUsage};
use crate::timeutil::parse_rfc3339_ms;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

const EVENT_FILE: &str = "analytics.jsonl";

fn is_false(value: &bool) -> bool {
    !*value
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

fn duration_between(started: Option<&str>, finished: Option<&str>) -> i64 {
    let (Some(started), Some(finished)) = (started, finished) else {
        return 0;
    };
    let (Some(start), Some(end)) = (parse_rfc3339_ms(started), parse_rfc3339_ms(finished)) else {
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

const PREFIXES: [&str; 7] = [
    "anthropic/",
    "openai/",
    "google/",
    "openrouter/",
    "opencode/",
    "model/",
    "models/",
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
pub fn estimate_cost(provider: &str, model: &str, usage: &JobUsage) -> Option<f64> {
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
    let normalized = strip_model_dates(&bare.replace(['_', '.'], "-"));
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
    record(event_from_job(job));
}

/// One append-only JSONL file guarded by a local write lock.
#[derive(Debug)]
pub struct AnalyticsStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl AnalyticsStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            path: dir.into().join(EVENT_FILE),
            lock: Mutex::new(()),
        }
    }

    pub fn append(&self, event: &AnalyticsEvent) -> io::Result<()> {
        let mut line = serde_json::to_vec(event)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        line.push(b'\n');
        let _guard = self.lock.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        file.write_all(&line)
    }

    /// Reads all parseable, identified lines; truncated or malformed ones are skipped.
    pub fn read(&self) -> Vec<AnalyticsEvent> {
        let Ok(bytes) = std::fs::read(&self.path) else {
            return Vec::new();
        };
        let bytes = crate::fsutil::strip_bom(&bytes);
        String::from_utf8_lossy(bytes)
            .lines()
            .filter_map(|line| serde_json::from_str::<AnalyticsEvent>(line).ok())
            .filter(|event| !event.id.is_empty())
            .collect()
    }

    /// Go's `backfillLocked`: record finished or usage-bearing jobs that predate
    /// the event log, skipping anything already recorded by event id.
    pub fn backfill(&self, jobs: &[Job]) -> io::Result<()> {
        let mut seen: BTreeSet<String> = self.read().into_iter().map(|event| event.id).collect();
        for job in jobs {
            if job.finished.is_none() && job.usage.is_none() {
                continue;
            }
            let event = event_from_job(job);
            if event.id.is_empty() || !seen.insert(event.id.clone()) {
                continue;
            }
            self.append(&event)?;
        }
        Ok(())
    }
}

static STORE: OnceLock<AnalyticsStore> = OnceLock::new();

/// Explicit initialisation for startup code and tests.
pub fn init(dir: impl Into<PathBuf>) {
    let _ = STORE.set(AnalyticsStore::new(dir));
}

pub fn init_default() {
    init(crate::config::config_dir().join("jobs"));
}

/// Best-effort sink: a failed analytics write must never fail a job or request.
pub fn record(event: AnalyticsEvent) {
    let Some(store) = STORE.get() else {
        return;
    };
    if let Err(error) = store.append(&event) {
        tracing::warn!(error = %error, "analytics event write failed");
    }
}

pub fn events() -> Vec<AnalyticsEvent> {
    STORE.get().map(AnalyticsStore::read).unwrap_or_default()
}

/// Injected startup hook: callers pass whatever job snapshot they loaded. No
/// persisted job files are read here, so tests can supply jobs directly.
pub fn startup_backfill(store: &AnalyticsStore, jobs: &[Job]) -> io::Result<()> {
    store.backfill(jobs)
}

#[cfg(test)]
mod tests {
    use super::*;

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
            ("opencode", "recursive/flint-v1.0:free", true, 0.0),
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
            "opencode",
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
