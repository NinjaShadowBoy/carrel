//! Composition of config, library and the response models.

use crate::config::Config;
use crate::fsutil::{self, FsError};
use crate::library::Library;
use crate::model::{
    AppInfo, Course, CourseCard, CourseDetail, CourseStats, LessonDetail, LibraryRef, NextLesson,
    Syllabus,
};
use serde_json::json;
use std::io;
use std::path::Path;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub library: Arc<Library>,
    pub version: String,
    pub library_root_display: String,
}

impl AppState {
    pub fn new(library_root: &Path, version: &str) -> Result<Self, FsError> {
        let library = Library::open(library_root)?;
        let display = library_root.canonicalize()?.to_string_lossy().into_owned();
        Ok(Self {
            library: Arc::new(library),
            version: version.to_owned(),
            library_root_display: display,
        })
    }

    pub fn info(&self) -> AppInfo {
        let cfg = Config::load();
        let path = Path::new(&self.library_root_display);
        AppInfo {
            version: self.version.clone(),
            library: Some(LibraryRef {
                path: self.library_root_display.clone(),
                name: path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            }),
            recent_libraries: cfg.recent_libraries.clone(),
            settings: cfg.settings.clone(),
            providers: json!([]),
            plantuml: json!({"java": false, "jar": false}),
            routing: json!({
                "tiers": [],
                "job_tiers": {},
                "tier_models": {},
                "codex_effort": {},
                "default_fallbacks": {}
            }),
        }
    }

    pub fn courses(&self) -> Result<Vec<CourseCard>, FsError> {
        // Exam-derived stats (due, mastery, last_score, daily target) are not ported yet.
        let mut cards = Vec::new();
        for course in self.library.courses()? {
            let syllabus = self.library.syllabus(&course.id)?;
            cards.push(self.card(course, &syllabus));
        }
        Ok(cards)
    }

    pub fn course_detail(&self, id: &str) -> Result<Option<CourseDetail>, FsError> {
        let Some(course) = self.library.course(id)? else {
            return Ok(None);
        };
        let syllabus = self.library.syllabus(id)?;
        let card = self.card(course, &syllabus);
        let root = Path::new(&self.library_root_display);
        let dir = fsutil::safe_join(root, id)?;
        let mission_path = dir.join("study").join("mission.md");
        let mission = match std::fs::read_to_string(&mission_path) {
            Ok(s) => s.trim_start_matches('\u{feff}').to_owned(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e.into()),
        };
        Ok(Some(CourseDetail {
            card,
            mission,
            syllabus,
            weak_concepts: Vec::new(),
        }))
    }

    pub fn lesson_detail(&self, id: &str, lid: &str) -> Result<Option<LessonDetail>, FsError> {
        self.library.lesson(id, lid)
    }

    fn card(&self, course: Course, syllabus: &Syllabus) -> CourseCard {
        let mut stats = CourseStats::default();
        let mut next_lesson = None;
        for module in &syllabus.modules {
            for lesson in &module.lessons {
                stats.lessons_planned += 1;
                if lesson.status != "planned" {
                    stats.lessons_ready += 1;
                }
                if lesson.status == "done" {
                    stats.lessons_done += 1;
                }
                if next_lesson.is_none()
                    && lesson.status != "done"
                    && !lesson.skipped.unwrap_or(false)
                {
                    next_lesson = Some(NextLesson {
                        id: lesson.id.clone(),
                        title: lesson.title.clone(),
                        status: lesson.status.clone(),
                    });
                }
            }
        }
        stats.concepts = self.library.concept_count(&course.id).unwrap_or(0);
        CourseCard {
            course,
            stats,
            next_lesson,
            running_jobs: 0,
            daily_target: None,
            new_materials: None,
        }
    }
}
