//! JSON shapes returned by the read-only API (mirrors Go `internal/model`).

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct LibraryRef {
    pub path: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AppInfo {
    pub version: String,
    pub library: Option<LibraryRef>,
    pub recent_libraries: Vec<String>,
    pub settings: Value,
    pub providers: Value,
    pub plantuml: Value,
    pub routing: Value,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Course {
    pub id: String,
    pub title: String,
    pub short: String,
    pub color: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub languages: Vec<String>,
    pub primary_language: String,
    pub mode: String,
    pub materials: Vec<String>,
    pub restricted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exam_date: Option<String>,
    pub created: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct CourseStats {
    pub lessons_planned: i64,
    pub lessons_ready: i64,
    pub lessons_done: i64,
    pub concepts: i64,
    pub due: i64,
    pub mastery: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_score: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct NextLesson {
    pub id: String,
    pub title: Value,
    pub status: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DailyTarget {
    pub days_left: i64,
    pub lessons_left: i64,
    pub lessons_today: i64,
    pub due_today: i64,
    pub reviews_today: i64,
    pub minutes_today: i64,
    pub exam_date: String,
    pub status: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct CourseCard {
    #[serde(flatten)]
    pub course: Course,
    pub stats: CourseStats,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_lesson: Option<NextLesson>,
    pub running_jobs: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_target: Option<DailyTarget>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_materials: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Syllabus {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated: Option<String>,
    pub modules: Vec<Module>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Module {
    pub id: String,
    pub title: Value,
    pub lessons: Vec<SyllabusLesson>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct SyllabusLesson {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
    pub title: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<Value>,
    pub concepts: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sources: Option<Value>,
    pub status: String,
    pub langs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct WeakConcept {
    pub id: String,
    pub title: Value,
    pub r#box: i64,
    pub lapses: i64,
    pub confident_error: bool,
    pub lessons: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct CourseDetail {
    #[serde(flatten)]
    pub card: CourseCard,
    pub mission: String,
    pub syllabus: Syllabus,
    pub weak_concepts: Vec<WeakConcept>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LessonDetail {
    pub meta: Value,
    pub status: String,
    pub content: Value,
    pub threads: Vec<Value>,
    pub progress: Value,
    pub concepts: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tutor: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<String>>,
}
