//! Dashboard summary, ported from the Go `exam.Summary`. Only derived rows are
//! returned: no question variant (`q`), answer or exam secret is ever included.

use super::fsrs;
use super::grading;
use super::types::{Attempt, AttemptStatus, Score};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct HistoryEntry {
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub attempt: String,
    #[serde(default)]
    pub variant: String,
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub r: f64,
    #[serde(default)]
    pub confidence: Value,
    #[serde(default)]
    pub time_ms: Value,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct ConceptState {
    #[serde(default, rename = "box")]
    pub box_index: i64,
    #[serde(default)]
    pub lapses: i64,
    #[serde(default)]
    pub seen: i64,
    #[serde(default)]
    pub confident_error: bool,
    #[serde(default)]
    pub history: Vec<HistoryEntry>,
    #[serde(default)]
    pub due: String,
    #[serde(default)]
    pub stability: f64,
    #[serde(default)]
    pub difficulty: f64,
    #[serde(default)]
    pub reps: u32,
}

#[derive(Debug, Serialize)]
pub struct Progress {
    pub course: String,
    pub updated: String,
    pub concepts: HashMap<String, ConceptState>,
}

impl Progress {
    pub fn new(course: String, updated: String, concepts: HashMap<String, ConceptState>) -> Self {
        Self {
            course,
            updated,
            concepts,
        }
    }
}

#[derive(Debug, Serialize)]
struct TopicSummary {
    id: String,
    title: Value,
    concepts: i64,
    mastery: f64,
    seen: i64,
    due: i64,
}

#[derive(Debug, Serialize)]
struct ConceptSummary {
    id: String,
    title: Value,
    topic: String,
    variants: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    r#box: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lapses: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    seen: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    confident_error: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    due: Option<String>,
    last_r: Option<f64>,
    lessons: Vec<String>,
}

#[derive(Debug, Serialize)]
struct Calibration {
    n: i64,
    mean: f64,
}

#[derive(Debug, Serialize)]
struct AttemptSummary {
    id: String,
    created: String,
    kind: String,
    mode: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    lang: String,
    status: AttemptStatus,
    items: i64,
    limit_min: i64,
    duration_min: Option<f64>,
    score: Option<Score>,
}

#[derive(Debug, Serialize)]
pub struct ExamSummary {
    course: String,
    topics: Vec<TopicSummary>,
    concepts: Vec<ConceptSummary>,
    attempts: Vec<AttemptSummary>,
    calibration: HashMap<String, Calibration>,
    due: i64,
    new: i64,
    total: i64,
    closed_concepts: i64,
}

fn round(value: f64, digits: i32) -> f64 {
    let scale = 10.0_f64.powi(digits);
    (value * scale).round() / scale
}

fn states(progress: Option<&Value>) -> HashMap<String, ConceptState> {
    progress
        .and_then(|p| p.get("concepts"))
        .and_then(Value::as_object)
        .map(|concepts| {
            concepts
                .iter()
                .filter_map(|(id, value)| {
                    serde_json::from_value::<ConceptState>(value.clone())
                        .ok()
                        .map(|mut state| {
                            if state.stability <= 0.0
                                && state.difficulty <= 0.0
                                && (state.seen > 0 || state.box_index > 0)
                            {
                                let (s, d) = fsrs::migrate_from_box(state.box_index);
                                state.stability = s;
                                state.difficulty = d;
                            }
                            (id.clone(), state)
                        })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn merge_lessons(bank: Vec<String>, syllabus: &[String]) -> Vec<String> {
    let mut out = bank;
    for lesson in syllabus {
        if !out.iter().any(|known| known == lesson) {
            out.push(lesson.clone());
        }
    }
    out
}

fn has_pure_closed(concept: &Value) -> bool {
    concept
        .get("variants")
        .and_then(Value::as_array)
        .is_some_and(|variants| {
            variants.iter().any(|variant| {
                let format = variant.get("format").and_then(Value::as_str).unwrap_or("");
                let closed_points = variant
                    .get("choice_points")
                    .and_then(Value::as_f64)
                    .is_some_and(|points| points > 0.0);
                let has_rubric = variant
                    .get("rubric")
                    .and_then(Value::as_array)
                    .is_some_and(|rubric| !rubric.is_empty());
                let has_matcher = grading::has_valid_matcher(variant);
                (grading::is_closed(format) || has_matcher) && closed_points && !has_rubric
            })
        })
}

fn duration_min(attempt: &Attempt) -> Option<f64> {
    let (Some(started), Some(finished)) = (&attempt.started, &attempt.finished) else {
        return None;
    };
    let start = crate::timeutil::parse_rfc3339_secs(started)?;
    let end = crate::timeutil::parse_rfc3339_secs(finished)?;
    Some(round((end - start) as f64 / 60.0, 1))
}

/// Pure port of Go `BuildSummary` over bank, progress states and attempts.
pub fn build_summary(
    course: &str,
    bank: &Value,
    progress: Option<&Value>,
    attempts: &[Attempt],
    lessons: &HashMap<String, Vec<String>>,
    today: &str,
) -> ExamSummary {
    let states = states(progress);
    let topics = bank.get("topics").and_then(Value::as_array);
    let concepts = bank.get("concepts").and_then(Value::as_array);
    let mut out = ExamSummary {
        course: course.to_owned(),
        topics: Vec::new(),
        concepts: Vec::new(),
        attempts: Vec::new(),
        calibration: HashMap::new(),
        due: 0,
        new: 0,
        total: 0,
        closed_concepts: 0,
    };
    for topic in topics.into_iter().flatten() {
        let id = topic
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let mut summary = TopicSummary {
            id,
            title: topic.get("title").cloned().unwrap_or(Value::Null),
            concepts: 0,
            mastery: 0.0,
            seen: 0,
            due: 0,
        };
        let mut boxes = 0;
        for concept in concepts.into_iter().flatten() {
            if concept.get("topic").and_then(Value::as_str) != Some(summary.id.as_str()) {
                continue;
            }
            summary.concepts += 1;
            if let Some(state) = concept
                .get("id")
                .and_then(Value::as_str)
                .and_then(|id| states.get(id))
            {
                boxes += state.box_index;
                summary.seen += 1;
                if !state.due.is_empty() && state.due.as_str() <= today {
                    summary.due += 1;
                }
            }
        }
        if summary.concepts > 0 {
            summary.mastery = round(boxes as f64 / (5.0 * summary.concepts as f64), 3);
        }
        out.due += summary.due;
        out.topics.push(summary);
    }
    for concept in concepts.into_iter().flatten() {
        let id = concept
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let mut summary = ConceptSummary {
            id: id.clone(),
            title: concept.get("title").cloned().unwrap_or(Value::Null),
            topic: concept
                .get("topic")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            variants: concept
                .get("variants")
                .and_then(Value::as_array)
                .map_or(0, Vec::len) as i64,
            r#box: None,
            lapses: None,
            seen: None,
            confident_error: None,
            due: None,
            last_r: None,
            lessons: Vec::new(),
        };
        if let Some(state) = states.get(&id) {
            summary.r#box = Some(state.box_index);
            summary.lapses = Some(state.lapses);
            summary.seen = Some(state.seen);
            summary.confident_error = Some(state.confident_error);
            summary.due = Some(state.due.clone());
            summary.last_r = state.history.last().map(|entry| entry.r);
        } else {
            out.new += 1;
        }
        let syllabus_lessons = lessons.get(&id).map(Vec::as_slice).unwrap_or_default();
        summary.lessons = merge_lessons(strings(concept.get("lessons")), syllabus_lessons);
        if has_pure_closed(concept) {
            out.closed_concepts += 1;
        }
        out.concepts.push(summary);
    }
    out.total = concepts.map_or(0, Vec::len) as i64;

    let mut sums: HashMap<String, (i64, f64)> = HashMap::new();
    for state in states.values() {
        for entry in &state.history {
            let Some(confidence) = entry.confidence.as_str() else {
                continue;
            };
            if confidence.is_empty() {
                continue;
            }
            let sum = sums.entry(confidence.to_owned()).or_default();
            sum.0 += 1;
            sum.1 += entry.r;
        }
    }
    for (confidence, (n, sum)) in sums {
        out.calibration.insert(
            confidence,
            Calibration {
                n,
                mean: round(sum / n as f64, 3),
            },
        );
    }

    for attempt in attempts.iter().rev() {
        out.attempts.push(AttemptSummary {
            id: attempt.id.clone(),
            created: attempt.created.clone(),
            kind: attempt.kind.clone(),
            mode: attempt.mode.clone(),
            lang: attempt.lang.clone(),
            status: attempt.status,
            items: attempt.items.len() as i64,
            limit_min: attempt.limit_min,
            duration_min: duration_min(attempt),
            score: attempt.score.clone(),
        });
    }
    out
}

/// The Go handler's empty summary when the course has no exam bank.
pub fn empty_summary(course: &str, today: &str) -> ExamSummary {
    build_summary(course, &json!({}), None, &[], &HashMap::new(), today)
}
