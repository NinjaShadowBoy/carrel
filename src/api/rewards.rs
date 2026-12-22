//! Seven-day study strip, independent of the full analytics dashboard.
use super::{ApiError, activity::Activity};
use crate::{
    app::AppState,
    exam::summary::states,
    fsutil,
    model::Syllabus,
    timeutil::{days_from_date, now_utc},
};
use axum::{Json, extract::State};
use serde::Serialize;

#[derive(Serialize)]
pub(super) struct StudyDays {
    streak: i64,
    days: Vec<Day>,
}

#[derive(Serialize)]
struct Day {
    date: String,
    count: i64,
}

pub(super) async fn study_days(State(state): State<AppState>) -> Result<Json<StudyDays>, ApiError> {
    let library = state.library();
    tokio::task::spawn_blocking(move || {
        let mut activity = Activity::default();
        for course in library.courses()? {
            if course.restricted {
                continue;
            }
            let Some(dir) = library.course_dir(&course.id)? else {
                continue;
            };
            let syllabus = fsutil::safe_join(&dir, "study/syllabus.json")?;
            if let Some(plan) = fsutil::read_json::<Syllabus>(&syllabus)? {
                for lesson in plan.modules.iter().flat_map(|m| &m.lessons) {
                    activity.lesson(&dir, &lesson.id);
                }
            }
            let exam = fsutil::safe_join(&dir, "study/exam/progress.json")?;
            let progress = fsutil::read_json(&exam)?;
            for concept in states(progress.as_ref()).values() {
                for entry in &concept.history {
                    activity.review(&entry.date);
                }
            }
        }
        let today = days_from_date(now_utc().date());
        Ok(Json(StudyDays {
            streak: activity.streak(today),
            days: activity
                .recent(today, 7)
                .into_iter()
                .map(|d| Day {
                    count: d.studied(),
                    date: d.date,
                })
                .collect(),
        }))
    })
    .await
    .map_err(|e| fsutil::FsError::Io(std::io::Error::other(e)))?
}
