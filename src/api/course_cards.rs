//! Derived course-card values, ported from Go `app.card`, `app.pacing` and
//! `app.WeakConcepts`. Every calculation here is pure and offline.

use super::ApiError;
use super::content_routes::course::{file_rows, load_materials};
use super::exam::store_for;
use super::exam_domain::store::{now_iso, parse_day};
use super::jobs::JobStore;
use crate::app::AppState;
use crate::fsutil::{self, FsError};
use crate::model::{CourseCard, DailyTarget, Syllabus, WeakConcept};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

/// Mean box across bank concepts, rounded like Go's `int(x*1000+0.5)/1000`.
pub(crate) fn mastery(boxes: i64, total: i64) -> f64 {
    if total <= 0 {
        return 0.0;
    }
    (1000.0 * boxes as f64 / (5.0 * total as f64)).round() / 1000.0
}

/// Go's `time.Parse("2006-01-02", ...)`: strict layout and real calendar days.
fn day_number(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    if bytes
        .iter()
        .enumerate()
        .any(|(i, byte)| i != 4 && i != 7 && !byte.is_ascii_digit())
    {
        return None;
    }
    let year: i32 = value[0..4].parse().ok()?;
    let month: usize = value[5..7].parse().ok()?;
    let day: u32 = value[8..10].parse().ok()?;
    if month == 0 || month > 12 {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let lengths = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if day == 0 || day > lengths[month - 1] {
        return None;
    }
    parse_day(value)
}

fn ceil_div(value: i64, by: i64) -> i64 {
    (value + by - 1) / by
}

/// Port of Go `ComputeDailyTarget`. `exam_date` and `today` are YYYY-MM-DD.
pub(crate) fn daily_target(
    exam_date: &str,
    today: &str,
    lessons_left: i64,
    due: i64,
    new_concepts: i64,
) -> Option<DailyTarget> {
    if exam_date.is_empty() {
        return None;
    }
    let days_left = day_number(exam_date)? - day_number(today)?;
    let mut out = DailyTarget {
        days_left,
        lessons_left,
        lessons_today: 0,
        due_today: due,
        reviews_today: 0,
        minutes_today: 0,
        exam_date: exam_date.to_owned(),
        status: String::new(),
    };
    if days_left < 0 {
        out.status = "past".into();
        out.reviews_today = due;
        out.minutes_today = due * 2;
        return Some(out);
    }
    if lessons_left == 0 && due == 0 {
        out.status = "complete".into();
        return Some(out);
    }
    let days = days_left.max(1);
    if lessons_left > 0 {
        out.lessons_today = ceil_div(lessons_left, days);
    }
    out.reviews_today = due;
    if due == 0 && new_concepts > 0 {
        out.reviews_today = new_concepts.min(3.max(ceil_div(new_concepts, days)));
    }
    out.minutes_today = out.lessons_today * 15 + out.reviews_today * 2;
    out.status = if days_left == 0 {
        "exam_day"
    } else if out.lessons_today >= 2 || out.minutes_today >= 60 {
        "tight"
    } else {
        "on_track"
    }
    .into();
    Some(out)
}

/// Port of Go `app.WeakConcepts`: confident errors first, then lower box,
/// then more lapses; at most 12 entries.
pub(crate) fn weak_concepts(summary: &Value) -> Vec<WeakConcept> {
    let Some(concepts) = summary.get("concepts").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for concept in concepts {
        let Some(box_index) = concept.get("box").and_then(Value::as_i64) else {
            continue;
        };
        let confident_error = concept
            .get("confident_error")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let lapses = concept.get("lapses").and_then(Value::as_i64).unwrap_or(0);
        let last_r = concept.get("last_r").and_then(Value::as_f64);
        if !confident_error && !(lapses > 0 && box_index <= 1) && !last_r.is_some_and(|r| r < 0.8) {
            continue;
        }
        let lessons = concept
            .get("lessons")
            .and_then(Value::as_array)
            .map(|lessons| {
                lessons
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        out.push(WeakConcept {
            id: concept
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            title: concept.get("title").cloned().unwrap_or(Value::Null),
            r#box: box_index,
            lapses,
            confident_error,
            lessons,
        });
    }
    out.sort_by(|a, b| {
        b.confident_error
            .cmp(&a.confident_error)
            .then(a.r#box.cmp(&b.r#box))
            .then(b.lapses.cmp(&a.lapses))
    });
    out.truncate(12);
    out
}

/// Course and exercise files not folded into the last plan (Go `Unplanned`).
pub(crate) fn new_materials_count(state: &AppState, id: &str) -> Result<i64, ApiError> {
    if !fsutil::valid_name(id) {
        return Err(ApiError::NotFound("unknown course"));
    }
    let display = state.library_root_display();
    let dir = fsutil::safe_join(Path::new(&display), id)?;
    let rows = file_rows(&load_materials(&dir)?);
    let mut count = 0;
    for row in rows {
        let row = serde_json::to_value(row).map_err(|error| ApiError::Fs(FsError::Json(error)))?;
        if matches!(
            row.get("role").and_then(Value::as_str),
            Some("course" | "exercise")
        ) && row.get("planned").and_then(Value::as_bool) == Some(false)
        {
            count += 1;
        }
    }
    Ok(count)
}

/// Active jobs for one course (Go `Jobs.Active`).
pub(crate) fn running_jobs(store: &JobStore, course: &str) -> i64 {
    // shortcut: list() caps at 100 jobs, so active jobs beyond that are missed;
    // query the store by status when unbounded active tracking matters.
    store
        .list()
        .iter()
        .filter(|job| job.course == course && matches!(job.status.as_str(), "queued" | "running"))
        .count() as i64
}

fn summary_for(state: &AppState, id: &str) -> Option<Value> {
    let store = store_for(state, id).ok()?;
    if !store.has_bank() {
        return None;
    }
    let syllabus = state.library().syllabus(id).ok()?;
    let mut lessons: HashMap<String, Vec<String>> = HashMap::new();
    for module in &syllabus.modules {
        for lesson in &module.lessons {
            for concept in &lesson.concepts {
                lessons
                    .entry(concept.clone())
                    .or_default()
                    .push(lesson.id.clone());
            }
        }
    }
    store.summary_value(&lessons).ok()
}

fn lessons_left(syllabus: &Syllabus) -> i64 {
    syllabus
        .modules
        .iter()
        .flat_map(|module| &module.lessons)
        .filter(|lesson| lesson.status != "done" && !lesson.skipped.unwrap_or(false))
        .count() as i64
}

/// Fill the exam-, job- and material-derived fields of one card. A missing or
/// broken bank leaves those stats at zero (Go's "broken bank must not hide the course").
pub(crate) fn enrich_card(state: &AppState, card: &mut CourseCard, store: &JobStore) {
    let id = card.course.id.clone();
    let summary = summary_for(state, &id);
    let syllabus = state.library().syllabus(&id).unwrap_or_default();
    card.running_jobs = running_jobs(store, &id);
    let new_materials = new_materials_count(state, &id).unwrap_or(0);
    card.new_materials = (new_materials > 0).then_some(new_materials);

    let mut new_concepts = 0;
    if let Some(summary) = &summary {
        card.stats.concepts = summary.get("total").and_then(Value::as_i64).unwrap_or(0);
        card.stats.due = summary.get("due").and_then(Value::as_i64).unwrap_or(0);
        let boxes: i64 = summary
            .get("concepts")
            .and_then(Value::as_array)
            .map(|concepts| {
                concepts
                    .iter()
                    .filter_map(|concept| concept.get("box").and_then(Value::as_i64))
                    .sum()
            })
            .unwrap_or(0);
        card.stats.mastery = mastery(boxes, card.stats.concepts);
        card.stats.last_score =
            summary
                .get("attempts")
                .and_then(Value::as_array)
                .and_then(|attempts| {
                    attempts.iter().find_map(|attempt| {
                        if attempt.get("status").and_then(Value::as_str) == Some("graded") {
                            attempt
                                .get("score")
                                .and_then(|score| score.get("on20"))
                                .and_then(Value::as_f64)
                        } else {
                            None
                        }
                    })
                });
        new_concepts = summary.get("new").and_then(Value::as_i64).unwrap_or(0);
    }
    let today: String = now_iso().chars().take(10).collect();
    let exam_date = card.course.exam_date.clone().unwrap_or_default();
    card.daily_target = daily_target(
        &exam_date,
        &today,
        lessons_left(&syllabus),
        card.stats.due,
        new_concepts,
    );
}

/// Weak concepts for a course detail; empty without a usable bank.
pub(crate) fn weak_concepts_for(state: &AppState, id: &str) -> Vec<WeakConcept> {
    summary_for(state, id)
        .as_ref()
        .map(weak_concepts)
        .unwrap_or_default()
}
