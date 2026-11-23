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
use std::sync::{Arc, RwLock};

struct LibrarySnapshot {
    library: Arc<Library>,
    root_display: String,
}

#[derive(Clone)]
pub struct AppState {
    current: Arc<RwLock<LibrarySnapshot>>,
    pub version: String,
}

impl AppState {
    pub fn new(library_root: &Path, version: &str) -> Result<Self, FsError> {
        let library = Library::open(library_root)?;
        let display = library_root.canonicalize()?.to_string_lossy().into_owned();
        Ok(Self {
            current: Arc::new(RwLock::new(LibrarySnapshot {
                library: Arc::new(library),
                root_display: display,
            })),
            version: version.to_owned(),
        })
    }

    fn snapshot(&self) -> LibrarySnapshot {
        let guard = self
            .current
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        LibrarySnapshot {
            library: guard.library.clone(),
            root_display: guard.root_display.clone(),
        }
    }

    pub fn library(&self) -> Arc<Library> {
        self.snapshot().library
    }

    pub fn library_root_display(&self) -> String {
        self.snapshot().root_display
    }

    /// Switch the active library only after the new root is validated, opened
    /// and persisted, so a failure leaves the old snapshot intact.
    pub fn set_library(&self, root: &str, create: bool) -> Result<(), FsError> {
        if root.trim().is_empty() {
            return Err(FsError::Invalid("path is required".to_owned()));
        }
        let path = Path::new(root);
        if !path.is_absolute() {
            return Err(FsError::Invalid("library path must be absolute".to_owned()));
        }
        match path.metadata() {
            Ok(metadata) if !metadata.is_dir() => {
                return Err(FsError::Invalid(format!("{root} is not a folder")));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if !create {
                    return Err(FsError::Invalid("library path does not exist".to_owned()));
                }
                std::fs::create_dir_all(path).map_err(FsError::Io)?;
            }
            Err(error) => return Err(FsError::Io(error)),
        }
        let library = Arc::new(Library::open(path)?);
        let display = path.canonicalize()?.to_string_lossy().into_owned();
        Config::add_recent_library(&display)?;
        let mut guard = self
            .current
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = LibrarySnapshot {
            library,
            root_display: display,
        };
        Ok(())
    }

    pub fn info(&self) -> AppInfo {
        let cfg = Config::load();
        let display = self.library_root_display();
        let path = Path::new(&display);
        AppInfo {
            version: self.version.clone(),
            library: Some(LibraryRef {
                path: display.clone(),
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
        let library = self.library();
        let mut cards = Vec::new();
        for course in library.courses()? {
            let syllabus = library.syllabus(&course.id)?;
            cards.push(self.card(course, &syllabus));
        }
        Ok(cards)
    }

    pub fn course_detail(&self, id: &str) -> Result<Option<CourseDetail>, FsError> {
        let library = self.library();
        let Some(course) = library.course(id)? else {
            return Ok(None);
        };
        let syllabus = library.syllabus(id)?;
        let card = self.card(course, &syllabus);
        let root_display = self.library_root_display();
        let root = Path::new(&root_display);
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
        self.library().lesson(id, lid)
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
        stats.concepts = self.library().concept_count(&course.id).unwrap_or(0);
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
