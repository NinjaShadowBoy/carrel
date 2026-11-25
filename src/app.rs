//! Composition of config, library and the response models.

use crate::config::Config;
use crate::fsutil::{self, FsError};
use crate::library::Library;
use crate::model::{
    AppInfo, Course, CourseCard, CourseDetail, CourseStats, LessonDetail, LibraryRef, NextLesson,
    RoutingInfo, Syllabus,
};
use serde_json::{Value, json};
use std::io;
use std::path::Path;
use std::sync::{
    Arc, RwLock,
    atomic::{AtomicBool, Ordering},
};

/// Injectable `GET /api/app` detector; the bool is Go's `force` (`?refresh=1`).
pub type InfoDetector = Arc<dyn Fn(bool) -> Value + Send + Sync>;

fn offline_providers() -> InfoDetector {
    Arc::new(|_| json!([]))
}

fn offline_plantuml() -> InfoDetector {
    Arc::new(|_| json!({"java": false, "jar": false}))
}

struct LibrarySnapshot {
    library: Arc<Library>,
    root_display: String,
}

/// What the file watcher knows after a rescan, handed to the preparation seam.
#[derive(Clone, Debug)]
pub struct MaterialStatus {
    #[allow(dead_code)] // Wave E reports the prepared course in the UI.
    pub course: String,
    pub restricted: bool,
    pub sources: bool,
    pub manual: bool,
    pub pending: usize,
    pub digest_files: Vec<(String, i64)>,
}

/// Go's `prepareMaterials`: classify guessed roles first, else digest PDFs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MaterialPlan {
    Skip,
    Classify,
    Digests(Vec<(String, i64)>),
}

pub trait MaterialPreparer: Send + Sync {
    fn plan(&self, status: &MaterialStatus) -> MaterialPlan;
}

#[derive(Default)]
pub struct DefaultMaterialPreparer;

impl MaterialPreparer for DefaultMaterialPreparer {
    fn plan(&self, status: &MaterialStatus) -> MaterialPlan {
        if status.restricted || status.sources || status.manual {
            MaterialPlan::Skip
        } else if status.pending > 0 {
            MaterialPlan::Classify
        } else {
            MaterialPlan::Digests(status.digest_files.clone())
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    current: Arc<RwLock<LibrarySnapshot>>,
    preparer: Arc<dyn MaterialPreparer>,
    loaded: Arc<AtomicBool>,
    providers: InfoDetector,
    plantuml: InfoDetector,
    tools: Option<InfoDetector>,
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
            preparer: Arc::new(DefaultMaterialPreparer),
            loaded: Arc::new(AtomicBool::new(true)),
            providers: offline_providers(),
            plantuml: offline_plantuml(),
            tools: None,
            version: version.to_owned(),
        })
    }

    /// Boot with no library open: the 409 gate keeps library routes off the
    /// placeholder snapshot until `set_library` installs the real one.
    pub fn new_without_library(version: &str) -> Self {
        // shortcut: the temp root is never read while `loaded` is false; upgrade
        // when `library()` can return `Option<Arc<Library>>` without churn.
        let root = std::env::temp_dir();
        let library =
            Arc::new(Library::open(&root).expect("the temp directory is a valid library root"));
        let display = root.to_string_lossy().into_owned();
        Self {
            current: Arc::new(RwLock::new(LibrarySnapshot {
                library,
                root_display: display,
            })),
            preparer: Arc::new(DefaultMaterialPreparer),
            loaded: Arc::new(AtomicBool::new(false)),
            providers: offline_providers(),
            plantuml: offline_plantuml(),
            tools: None,
            version: version.to_owned(),
        }
    }

    /// Replace the offline detection seams with the real probes used by `serve`.
    pub fn with_detectors(mut self, providers: InfoDetector, plantuml: InfoDetector) -> Self {
        self.providers = providers;
        self.plantuml = plantuml;
        self
    }

    pub fn with_tools_detector(mut self, tools: InfoDetector) -> Self {
        self.tools = Some(tools);
        self
    }

    /// False until a library is opened, matching Go's `App.Library() == nil`.
    pub fn has_library(&self) -> bool {
        self.loaded.load(Ordering::Relaxed)
    }

    /// Swap the preparation seam (offline contract tests inject a recorder).
    #[allow(dead_code)] // Wave E wires production preparation through AppState.
    pub fn with_material_preparer(mut self, preparer: Arc<dyn MaterialPreparer>) -> Self {
        self.preparer = preparer;
        self
    }

    pub fn material_preparer(&self) -> &dyn MaterialPreparer {
        self.preparer.as_ref()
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
        self.loaded.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// Pre-warm provider, PlantUML and tool caches in background threads on boot,
    /// matching Go's `App.WarmUp`, so initial page loads never wait on CLI probes.
    pub fn warm_up(&self) {
        let providers = self.providers.clone();
        let plantuml = self.plantuml.clone();
        let tools = self.tools.clone();
        let _ = std::thread::Builder::new()
            .name("carrel-warmup".into())
            .spawn(move || {
                std::thread::scope(|scope| {
                    scope.spawn(move || {
                        let _ = providers(true);
                    });
                    scope.spawn(move || {
                        let _ = plantuml(true);
                    });
                    if let Some(tools) = tools {
                        scope.spawn(move || {
                            let _ = tools(true);
                        });
                    }
                });
            });
    }

    pub fn info(&self, refresh: bool) -> AppInfo {
        let cfg = Config::load();
        let library = self.has_library().then(|| {
            let display = self.library_root_display();
            let name = Path::new(&display)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            LibraryRef {
                path: display,
                name,
            }
        });
        let (providers, plantuml, tools) = if refresh {
            std::thread::scope(|scope| {
                let p = scope.spawn(|| (self.providers)(true));
                let pl = scope.spawn(|| (self.plantuml)(true));
                let t = scope.spawn(|| self.tools.as_ref().map(|detector| detector(true)));
                (
                    p.join().unwrap_or_else(|_| json!([])),
                    pl.join()
                        .unwrap_or_else(|_| json!({"java": false, "jar": false})),
                    t.join().unwrap_or(None),
                )
            })
        } else {
            (
                (self.providers)(false),
                (self.plantuml)(false),
                self.tools.as_ref().map(|detector| detector(false)),
            )
        };
        AppInfo {
            version: self.version.clone(),
            library,
            recent_libraries: cfg.recent_libraries.clone(),
            settings: cfg.settings.clone(),
            providers,
            plantuml,
            tools,
            routing: RoutingInfo::defaults(),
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
        let mission = fsutil::read_text(&mission_path)?.unwrap_or_default();
        Ok(Some(CourseDetail {
            card,
            mission,
            syllabus,
            weak_concepts: Vec::new(),
        }))
    }

    pub fn lesson_detail(
        &self,
        id: &str,
        lid: &str,
        learner: &str,
    ) -> Result<Option<LessonDetail>, FsError> {
        self.library().lesson(id, lid, learner)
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
