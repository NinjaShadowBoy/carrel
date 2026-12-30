//! Composition of config, library and the response models.

#[cfg(feature = "assistant")]
use crate::agent::{
    detect as agent_detect,
    http::HttpConfig,
    run::{RealRunner, Runner},
};
use crate::config::Config;
use crate::fsutil::{self, FsError};
use crate::library::Library;
use crate::lock::{LibraryLock, LibraryLockError};
use crate::model::{
    AppInfo, Course, CourseCard, CourseDetail, CourseStats, LessonDetail, LibraryRef, NextLesson,
    RoutingInfo, Syllabus,
};
use crate::sandbox::{OfflineSandbox, SandboxRuntime};
use serde_json::{Value, json};
#[cfg(feature = "assistant")]
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex, RwLock,
    atomic::{AtomicBool, AtomicU16, Ordering},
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

pub type CliFinder = Arc<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>;

#[cfg(feature = "assistant")]
mod sessions {
    use super::*;
    /// Injectable backend for `POST /api/chat/turn` so contract tests run
    /// deterministically against a loopback HTTP stub or scripted CLI runner.
    #[derive(Clone)]
    pub struct ChatBackend {
        pub http_config: Option<HttpConfig>,
        pub cli_runner: Arc<dyn Runner>,
        pub cli_finder: CliFinder,
    }

    impl Default for ChatBackend {
        fn default() -> Self {
            Self {
                http_config: None,
                cli_runner: Arc::new(RealRunner),
                cli_finder: Arc::new(agent_detect::find_binary),
            }
        }
    }

    /// Key identifying one resumable CLI chat session slot.
    #[derive(Clone, Debug, PartialEq, Eq, Hash)]
    pub struct ChatSessionKey {
        pub owner: String,
        pub thread_id: String,
        pub provider: String,
    }

    #[derive(Default)]
    struct ChatSessionInner {
        sessions: HashMap<ChatSessionKey, String>,
        active: HashSet<ChatSessionKey>,
    }

    /// Server-side registry binding resumable CLI chat sessions to their owning
    /// client scope (`owner` or `device:<id>`) and preventing concurrent turns on
    /// the same `(owner, thread_id, provider)` from corrupting CLI session state.
    #[derive(Default)]
    pub struct ChatSessionStore {
        inner: Mutex<ChatSessionInner>,
    }

    /// RAII guard releasing an active chat session slot on drop.
    pub struct ActiveChatGuard {
        store: Arc<ChatSessionStore>,
        key: ChatSessionKey,
    }

    impl Drop for ActiveChatGuard {
        fn drop(&mut self) {
            let mut inner = self.store.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.active.remove(&self.key);
        }
    }

    impl ChatSessionStore {
        pub fn try_acquire(self: &Arc<Self>, key: ChatSessionKey) -> Option<ActiveChatGuard> {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !inner.active.insert(key.clone()) {
                return None;
            }
            Some(ActiveChatGuard {
                store: Arc::clone(self),
                key,
            })
        }

        pub fn get(&self, key: &ChatSessionKey) -> Option<String> {
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.sessions.get(key).cloned()
        }

        /// True if `session_id` is currently bound to a different owner scope.
        pub fn is_owned_by_other(&self, owner: &str, session_id: &str) -> bool {
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner
                .sessions
                .iter()
                .any(|(k, sid)| sid == session_id && k.owner != owner)
        }

        pub fn set(&self, key: ChatSessionKey, session_id: String) {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.sessions.insert(key, session_id);
        }

        pub fn remove(&self, key: &ChatSessionKey) {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.sessions.remove(key);
        }

        /// Drop all session bindings for `(owner, thread_id)`. Returns `false` if
        /// any provider on that thread currently has a turn in flight.
        pub fn remove_thread(&self, owner: &str, thread_id: &str) -> bool {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner
                .active
                .iter()
                .any(|k| k.owner == owner && k.thread_id == thread_id)
            {
                return false;
            }
            inner
                .sessions
                .retain(|k, _| !(k.owner == owner && k.thread_id == thread_id));
            true
        }
    }
}
#[cfg(feature = "assistant")]
pub use sessions::*;

#[derive(Clone)]
pub struct AppState {
    current: Arc<RwLock<LibrarySnapshot>>,
    preparer: Arc<dyn MaterialPreparer>,
    loaded: Arc<AtomicBool>,
    lock_enabled: Arc<AtomicBool>,
    lock_port: Arc<AtomicU16>,
    lock: Arc<Mutex<Option<LibraryLock>>>,
    switch_lock: Arc<Mutex<()>>,
    providers: InfoDetector,
    plantuml: InfoDetector,
    tools: Option<InfoDetector>,
    #[cfg(feature = "assistant")]
    chat_backend: Arc<ChatBackend>,
    #[cfg(feature = "assistant")]
    chat_sessions: Arc<ChatSessionStore>,
    #[cfg(feature = "assistant")]
    chat_runtime_dir: Option<PathBuf>,
    sandbox: Arc<dyn SandboxRuntime>,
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
            lock_enabled: Arc::new(AtomicBool::new(false)),
            lock_port: Arc::new(AtomicU16::new(0)),
            lock: Arc::new(Mutex::new(None)),
            switch_lock: Arc::new(Mutex::new(())),
            providers: offline_providers(),
            plantuml: offline_plantuml(),
            tools: None,
            #[cfg(feature = "assistant")]
            chat_backend: Arc::new(ChatBackend::default()),
            #[cfg(feature = "assistant")]
            chat_sessions: Arc::new(ChatSessionStore::default()),
            #[cfg(feature = "assistant")]
            chat_runtime_dir: None,
            sandbox: Arc::new(OfflineSandbox::unavailable()),
            version: version.to_owned(),
        })
    }

    /// Boot with no library open: the 409 gate keeps library routes off the
    /// empty placeholder snapshot until `set_library` installs the real one.
    pub fn new_without_library(version: &str) -> Self {
        let root = std::path::PathBuf::new();
        let library = Arc::new(Library::empty(root));
        Self {
            current: Arc::new(RwLock::new(LibrarySnapshot {
                library,
                root_display: String::new(),
            })),
            preparer: Arc::new(DefaultMaterialPreparer),
            loaded: Arc::new(AtomicBool::new(false)),
            lock_enabled: Arc::new(AtomicBool::new(false)),
            lock_port: Arc::new(AtomicU16::new(0)),
            lock: Arc::new(Mutex::new(None)),
            switch_lock: Arc::new(Mutex::new(())),
            providers: offline_providers(),
            plantuml: offline_plantuml(),
            tools: None,
            #[cfg(feature = "assistant")]
            chat_backend: Arc::new(ChatBackend::default()),
            #[cfg(feature = "assistant")]
            chat_sessions: Arc::new(ChatSessionStore::default()),
            #[cfg(feature = "assistant")]
            chat_runtime_dir: None,
            sandbox: Arc::new(OfflineSandbox::unavailable()),
            version: version.to_owned(),
        }
    }

    /// Enable single-instance OS advisory locking for the active library and any
    /// subsequent library switches (`serve` enables this at startup).
    pub fn enable_instance_lock(&self, port: u16) -> Result<(), LibraryLockError> {
        self.lock_enabled.store(true, Ordering::SeqCst);
        self.lock_port.store(port, Ordering::SeqCst);
        if !self.has_library() {
            return Ok(());
        }
        let root = self.library_root_display();
        let acquired = LibraryLock::acquire(Path::new(&root), port, &self.version)?;
        let mut guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(acquired);
        Ok(())
    }

    /// Update the bound HTTP port stored in `.carrel.instance.json` once bound.
    pub fn update_lock_port(&self, port: u16) {
        self.lock_port.store(port, Ordering::SeqCst);
        let mut guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(lock) = guard.as_mut() {
            lock.update_port(port);
        }
    }

    /// Release the active library lock cleanly (called during graceful shutdown).
    pub fn release_lock(&self) {
        let mut guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let _ = guard.take();
    }

    /// True if a library is open AND its root folder still exists on disk.
    pub fn library_available(&self) -> bool {
        if !self.has_library() {
            return false;
        }
        Path::new(&self.library_root_display()).is_dir()
    }

    /// Close the active library cleanly, releasing its OS lock.
    pub fn close_library(&self) {
        let _switch_guard = self.switch_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut guard = self
            .current
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = LibrarySnapshot {
            library: Arc::new(Library::empty(std::path::PathBuf::new())),
            root_display: String::new(),
        };
        self.loaded.store(false, Ordering::SeqCst);
        drop(guard);
        self.release_lock();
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

    /// Override the chat relay backend (used by offline contract tests).
    #[allow(dead_code)]
    #[cfg(feature = "assistant")]
    pub fn with_chat_backend(mut self, backend: ChatBackend) -> Self {
        self.chat_backend = Arc::new(backend);
        self
    }

    #[cfg(feature = "assistant")]
    pub fn chat_backend(&self) -> Arc<ChatBackend> {
        Arc::clone(&self.chat_backend)
    }

    /// Override the chat session runtime directory (used by offline tests so
    /// isolated CLI session dirs stay inside a tempdir).
    #[allow(dead_code)]
    #[cfg(feature = "assistant")]
    pub fn with_chat_runtime_dir(mut self, dir: PathBuf) -> Self {
        self.chat_runtime_dir = Some(dir);
        self
    }

    #[cfg(feature = "assistant")]
    pub fn chat_runtime_dir(&self) -> PathBuf {
        self.chat_runtime_dir
            .clone()
            .unwrap_or_else(|| crate::config::config_dir().join("runtime").join("chat"))
    }

    #[cfg(feature = "assistant")]
    pub fn chat_sessions(&self) -> Arc<ChatSessionStore> {
        Arc::clone(&self.chat_sessions)
    }

    /// Override the practical exam sandbox runtime (production injects `OciRuntime`;
    /// offline contract tests inject `OfflineSandbox`).
    pub fn with_sandbox(mut self, sandbox: Arc<dyn SandboxRuntime>) -> Self {
        self.sandbox = sandbox;
        self
    }

    pub fn sandbox(&self) -> Arc<dyn SandboxRuntime> {
        Arc::clone(&self.sandbox)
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

    /// Switch the active library only after the new root is validated, locked,
    /// opened and persisted, so a failure leaves the old snapshot and lock intact.
    pub fn set_library(&self, root: &str, create: bool) -> Result<(), FsError> {
        let _switch_guard = self.switch_lock.lock().unwrap_or_else(|e| e.into_inner());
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
                std::fs::create_dir_all(path).map_err(|e| FsError::from_io(Some(path), e))?;
            }
            Err(error) => return Err(FsError::from_io(Some(path), error)),
        }
        let canon = path
            .canonicalize()
            .map_err(|e| FsError::from_io(Some(path), e))?;
        let display = canon.to_string_lossy().into_owned();

        // Acquire the new library lock BEFORE swapping or dropping the old lock.
        let same_as_current = self.has_library()
            && Path::new(&self.library_root_display())
                .canonicalize()
                .ok()
                .is_some_and(|cur| cur == canon);
        let new_lock = if self.lock_enabled.load(Ordering::SeqCst) && !same_as_current {
            let port = self.lock_port.load(Ordering::SeqCst);
            match LibraryLock::acquire(&canon, port, &self.version) {
                Ok(lock) => Some(lock),
                Err(LibraryLockError::AlreadyLocked { holder }) => {
                    let detail = match holder {
                        Some(m) if !m.url.is_empty() => {
                            format!(
                                "already open in another Carrel instance (PID {}, {})",
                                m.pid, m.url
                            )
                        }
                        Some(m) => {
                            format!("already open in another Carrel instance (PID {})", m.pid)
                        }
                        None => "already open in another Carrel instance".to_owned(),
                    };
                    return Err(FsError::Locked {
                        path: display,
                        detail,
                    });
                }
                Err(LibraryLockError::Io(err)) => return Err(err),
            }
        } else {
            None
        };

        let library = Arc::new(Library::open(&canon)?);
        let _ = fsutil::cleanup_stale_temps(&canon);
        Config::add_recent_library(&display)?;
        let mut guard = self
            .current
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = LibrarySnapshot {
            library,
            root_display: display,
        };
        self.loaded.store(true, Ordering::SeqCst);
        drop(guard);
        if let Some(lock) = new_lock {
            let mut lock_guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
            *lock_guard = Some(lock);
        }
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
        let sandbox_status = self.sandbox.detect(refresh);
        let tools = Some(match tools {
            Some(Value::Object(mut map)) => {
                if !map.contains_key("sandbox") {
                    map.insert(
                        "sandbox".to_owned(),
                        serde_json::to_value(sandbox_status).unwrap_or(Value::Null),
                    );
                }
                Value::Object(map)
            }
            Some(other) => other,
            None => json!({
                "sandbox": sandbox_status,
            }),
        });
        let library_status = library.as_ref().map(|l| {
            if Path::new(&l.path).is_dir() {
                "ok".to_owned()
            } else {
                "unavailable".to_owned()
            }
        });
        let mut settings = cfg.settings.clone();
        if let Some(map) = settings.as_object_mut() {
            let has_key = map
                .get("http_api_key")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty())
                || std::env::var("CARREL_HTTP_API_KEY")
                    .ok()
                    .is_some_and(|s| !s.trim().is_empty());
            map.remove("http_api_key");
            map.insert("http_has_key".to_owned(), Value::Bool(has_key));
        }
        AppInfo {
            version: self.version.clone(),
            library,
            library_status,
            recent_libraries: cfg.recent_libraries.clone(),
            settings,
            providers,
            plantuml,
            tools,
            routing: RoutingInfo::defaults(),
        }
    }

    pub fn courses(&self) -> Result<Vec<CourseCard>, FsError> {
        self.courses_with(|_, _| {})
    }

    pub(crate) fn courses_with(
        &self,
        mut enrich: impl FnMut(&mut CourseCard, &Syllabus),
    ) -> Result<Vec<CourseCard>, FsError> {
        let library = self.library();
        let mut cards = Vec::new();
        for course in library.courses()? {
            let syllabus = library.syllabus(&course.id)?;
            let mut card = self.card(course, &syllabus);
            enrich(&mut card, &syllabus);
            cards.push(card);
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
