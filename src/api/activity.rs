//! Shared study history. Only dates are needed from a lesson, never its answers.
use crate::{
    fsutil,
    timeutil::{date_from_days, days_from_date, format_date, parse_date},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Debug, Default, Serialize)]
pub struct LearningActivityDay {
    pub date: String,
    pub reviews: i64,
    pub lessons_opened: i64,
    pub lessons_completed: i64,
    pub quiz_answers: i64,
    pub total: i64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct LessonQuizMeta {
    at: String,
    prior_days: BTreeSet<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct LessonProgressMeta {
    opened: Option<String>,
    completed: Option<String>,
    quiz: BTreeMap<String, LessonQuizMeta>,
}

#[derive(Default)]
pub(super) struct Activity(BTreeMap<i64, LearningActivityDay>);

impl LearningActivityDay {
    pub(super) fn studied(&self) -> i64 {
        self.reviews + self.lessons_completed + self.quiz_answers
    }
}

impl Activity {
    fn day(&mut self, ts: &str) -> Option<&mut LearningActivityDay> {
        let date = parse_date(ts.get(..10)?)?;
        Some(self.0.entry(days_from_date(date)).or_default())
    }

    pub(super) fn review(&mut self, ts: &str) {
        if let Some(day) = self.day(ts) {
            day.reviews += 1;
        }
    }

    pub(super) fn lesson(&mut self, dir: &Path, id: &str) {
        if !fsutil::valid_name(id) {
            return;
        }
        let Ok(path) = fsutil::safe_join(dir, &format!("study/lessons/{id}/progress.json")) else {
            return;
        };
        let Ok(Some(progress)) = fsutil::read_json::<LessonProgressMeta>(&path) else {
            return;
        };
        if let Some(day) = progress.opened.as_deref().and_then(|date| self.day(date)) {
            day.lessons_opened += 1;
        }
        if let Some(day) = progress
            .completed
            .as_deref()
            .and_then(|date| self.day(date))
        {
            day.lessons_completed += 1;
        }
        for quiz in progress.quiz.values() {
            for ts in quiz.prior_days.iter().chain([&quiz.at]) {
                if let Some(day) = self.day(ts) {
                    day.quiz_answers += 1;
                }
            }
        }
    }

    // Give the learner all of today to continue yesterday's streak.
    pub(super) fn streak(&self, today: i64) -> i64 {
        let active = |d| self.0.get(&d).is_some_and(|day| day.studied() > 0);
        let last = if active(today) { today } else { today - 1 };
        let mut length = 0;
        while active(last - length) {
            length += 1;
        }
        length
    }

    pub(super) fn recent(mut self, today: i64, days: i64) -> Vec<LearningActivityDay> {
        (today - days + 1..=today)
            .filter_map(|n| {
                let mut row = self.0.remove(&n).unwrap_or_default();
                row.date = format_date(date_from_days(n)?);
                row.total = row.studied() + row.lessons_opened;
                Some(row)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opening_alone_does_not_extend_a_streak() {
        let mut activity = Activity::default();
        activity.review("1970-01-01");
        activity.review("1970-01-02");
        activity.day("1970-01-03").unwrap().lessons_opened = 1;
        assert_eq!(activity.streak(2), 2);
        assert_eq!(activity.streak(3), 0);
        activity.review("1970-01-04");
        assert_eq!(activity.streak(3), 1);
    }
}
