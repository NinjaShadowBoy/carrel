//! Machine-local tutor sessions (Go `internal/app/tutor.go` subset).
//!
//! Only the store, lesson stamp and reset are ported: provider CLIs, resume and
//! `thread.followup` stay in the Go app; NEED/MISCONCEPTION replies are now
//! post-processed by the offline job runtime in `jobexec.rs`.

use crate::{
    config::config_dir,
    fsutil::{self, FsError},
    model::TutorSession,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, OnceLock},
    time::UNIX_EPOCH,
};

const STORE_FILE: &str = "tutor-sessions.json";
const MAX_TURNS: i64 = 8;
const LANGS: [&str; 2] = ["fr", "en"];

/// Go's `questionDocTitle`: pages found for the current question, not the ones
/// already loaded into a resumed tutor session.
pub const QUESTION_DOC_TITLE: &str = "Other course pages that match the question";

#[derive(Clone, Debug, Default)]
pub struct TutorDoc {
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug, Default)]
pub struct TutorVars {
    pub docs: Vec<TutorDoc>,
    pub context: BTreeMap<String, Value>,
}

static STORE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn store_lock() -> Result<MutexGuard<'static, ()>, FsError> {
    Ok(STORE_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner()))
}

fn store_path() -> Result<PathBuf, FsError> {
    let dir = config_dir();
    if dir.is_dir() {
        Ok(fsutil::safe_join(&dir, STORE_FILE)?)
    } else {
        // STORE_FILE is a constant: no untrusted path reaches this join.
        Ok(dir.join(STORE_FILE))
    }
}

fn load(path: &Path) -> BTreeMap<String, TutorSession> {
    let Ok(bytes) = fs::read(path) else {
        return BTreeMap::new();
    };
    let bytes = fsutil::strip_bom(&bytes);
    match serde_json::from_slice::<Value>(bytes) {
        Ok(Value::Object(map)) => map
            .into_iter()
            .filter_map(|(key, value)| {
                serde_json::from_value(value)
                    .ok()
                    .map(|session| (key, session))
            })
            .collect(),
        Ok(_) => {
            tracing::warn!(path = %path.display(), "tutor store is not an object; ignoring");
            BTreeMap::new()
        }
        Err(error) => {
            tracing::warn!(path = %path.display(), error = %error, "bad tutor store; ignoring");
            BTreeMap::new()
        }
    }
}

fn save(path: &Path, sessions: &BTreeMap<String, TutorSession>) -> Result<(), FsError> {
    let bytes = serde_json::to_vec(sessions)?;
    fsutil::write_atomic(path, &bytes)
}

/// Key identifying a lesson's machine-local tutor session.
pub fn key(course_dir: &Path, lid: &str) -> String {
    format!("{}|{lid}", course_dir.to_string_lossy().to_lowercase())
}

/// `lang:modTimeUnixNanos:size` per lesson file, sorted like Go's `lessonStamp`.
pub fn lesson_stamp(dir: &Path) -> String {
    let mut parts = Vec::new();
    for lang in LANGS {
        let Ok(meta) = fs::metadata(dir.join(format!("lesson.{lang}.md"))) else {
            continue;
        };
        let nanos = meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |duration| duration.as_nanos());
        parts.push(format!("{lang}:{nanos}:{}", meta.len()));
    }
    parts.sort();
    parts.join(",")
}

/// Go's `tutorFor` freshness checks; provider changes come from settings.
pub fn fresh(session: &TutorSession, provider: &str, stamp: &str) -> bool {
    session.provider == provider && session.stamp == stamp && session.turns < MAX_TURNS
}

pub fn get(key: &str) -> Result<Option<TutorSession>, FsError> {
    let _guard = store_lock()?;
    Ok(load(&store_path()?).remove(key))
}

#[allow(dead_code)] // tests seed sessions; no ported provider writes them yet
pub fn put(key: &str, session: &TutorSession) -> Result<(), FsError> {
    let _guard = store_lock()?;
    let path = store_path()?;
    let mut sessions = load(&path);
    sessions.insert(key.to_owned(), session.clone());
    save(&path, &sessions)
}

/// Removes one entry, leaving the lesson's threads untouched. Returns whether
/// an entry was present (Go's `Delete` is a no-op for unknown keys).
pub fn delete(key: &str) -> Result<bool, FsError> {
    let _guard = store_lock()?;
    let path = store_path()?;
    let mut sessions = load(&path);
    if sessions.remove(key).is_none() {
        return Ok(false);
    }
    save(&path, &sessions)?;
    Ok(true)
}

/// Go's `followupVars`: a resumed session already holds the lesson text, its
/// course pages and the earlier threads; only pages found for this question
/// are new to it.
pub fn followup_context(vars: &TutorVars) -> TutorVars {
    TutorVars {
        docs: vars
            .docs
            .iter()
            .filter(|doc| doc.title == QUESTION_DOC_TITLE)
            .cloned()
            .collect(),
        context: vars
            .context
            .iter()
            .filter(|(key, _)| key.as_str() != "earlier")
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    }
}

/// Go's `input`: the part of a prompt that changes with each question. The
/// thread (its anchor and every message) must stay in a followup even though
/// the lesson and the older threads are already in the resumed session.
pub fn input_context(context: &BTreeMap<String, Value>) -> String {
    if context.is_empty() {
        return String::new();
    }
    let body = serde_json::to_string_pretty(context).unwrap_or_else(|_| "{}".to_owned());
    format!("\n\n# Input\n\nContext from the app:\n\n```json\n{body}\n```\n")
}

/// Prompt for the next question in an existing lesson tutor session. Mirrors
/// `agent/thread.followup.md`; no registered placeholders are used.
pub fn followup_prompt(vars: &TutorVars) -> String {
    let mut out = String::from(
        "# Next question on the same lesson\n\n\
This conversation is this lesson's tutor session. The learner asked another\n\
question, either in a new thread or as a reply in an earlier one. Answer it\n\
with the same rules as your first task in this session (\"answer the learner\n\
inside a lesson\"): no tools, same output format, same length table, same\n\
`NEED:` line for missing pages, same drawing rules, same `MISCONCEPTION` line.\n\n\
The thread, with all its messages, is in the input at the end of this\n\
prompt. The lesson and its course pages are earlier in this conversation.\n\
Answer in the thread's language even if the lesson you saw is in another\n\
one.\n\n\
The learner sees each thread on its own, next to its passage. Never write\n\
\"as I said above\" about another thread: restate what this answer needs.\n",
    );
    for doc in &vars.docs {
        out.push_str(&format!("\n\n## {}\n\n{}", doc.title, doc.body));
    }
    out.push_str(&input_context(&vars.context));
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagramFence {
    pub start: usize,
    pub end: usize,
    pub lang: String,
    pub src: String,
}

fn line_end_positions(text: &str) -> Vec<(usize, usize, usize)> {
    let bytes = text.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            let content_end = if i > start && bytes[i - 1] == b'\r' {
                i - 1
            } else {
                i
            };
            lines.push((start, content_end, i + 1));
            start = i + 1;
        }
        i += 1;
    }
    if start < bytes.len() {
        let content_end = if bytes[bytes.len() - 1] == b'\r' {
            bytes.len() - 1
        } else {
            bytes.len()
        };
        lines.push((start, content_end, bytes.len()));
    }
    lines
}

/// Extract ```` ```(d2|fig|fig.json|plantuml) ```` fenced diagram blocks in order.
pub fn find_diagram_fences(text: &str) -> Vec<DiagramFence> {
    let lines = line_end_positions(text);
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let (l_start, l_end, _) = lines[i];
        let trimmed_end = text[l_start..l_end].trim_end_matches([' ', '\t']);
        if let Some(tag_raw) = trimmed_end.strip_prefix("```") {
            let tag = tag_raw.to_ascii_lowercase();
            if matches!(tag.as_str(), "d2" | "fig" | "fig.json" | "plantuml") {
                let mut j = i + 1;
                while j < lines.len() {
                    let (c_start, c_end, c_next) = lines[j];
                    if text[c_start..c_end] == *"```" || text[c_start..c_end].starts_with("```") {
                        let body = if j > i + 1 {
                            let body_start = lines[i + 1].0;
                            let body_end = lines[j - 1].1;
                            text[body_start..body_end].to_owned()
                        } else {
                            String::new()
                        };
                        let close_end = c_start + 3;
                        let end = if text[close_end..c_next]
                            .trim_matches(['\r', '\n'])
                            .is_empty()
                        {
                            c_next
                        } else {
                            close_end
                        };
                        let _ = end;
                        out.push(DiagramFence {
                            start: l_start,
                            end: close_end,
                            lang: tag,
                            src: body,
                        });
                        i = j;
                        break;
                    }
                    j += 1;
                }
            }
        }
        i += 1;
    }
    out
}

pub fn tutor_diagram_format(lang: &str) -> (&'static str, &'static str, &'static str) {
    match lang.to_ascii_lowercase().as_str() {
        "d2" => (".d2", "d2", "D2"),
        "fig" | "fig.json" => (".fig.json", "fig", "Visual engine"),
        _ => (".puml", "plantuml", "PlantUML"),
    }
}

fn diagram_kind(src: &str) -> &'static str {
    let s = src.to_ascii_lowercase();
    if s.contains("c4") && s.contains("component(") {
        "c4-component"
    } else if s.contains("c4") && s.contains("container") {
        "c4-container"
    } else if s.contains("c4") {
        "c4-context"
    } else if s.contains("@startmindmap") || s.contains("\nmindmap") {
        "mindmap"
    } else if s.contains("participant ") || (s.contains("actor ") && s.contains("->")) {
        "sequence"
    } else if s.contains("[*]") {
        "state"
    } else if s.contains("start\n")
        || s.contains("start\r\n")
        || (s.contains(':') && (s.contains(";\n") || s.contains(";\r\n")))
    {
        "activity"
    } else if s.contains("class ") {
        "class"
    } else {
        "other"
    }
}

pub fn tutor_diagram_meta(lang: &str, src: &str) -> (String, String) {
    match lang.to_ascii_lowercase().as_str() {
        "d2" => (String::new(), "d2".to_owned()),
        "fig" | "fig.json" => {
            if let Ok(fig) = crate::visual::envelope::parse_fig(src.as_bytes()) {
                let caption = fig.title.resolve("en", "fr");
                let kind = if fig.engine.is_empty() {
                    "fig".to_owned()
                } else {
                    fig.engine
                };
                (caption, kind)
            } else {
                (String::new(), "fig".to_owned())
            }
        }
        _ => {
            let caption = src
                .lines()
                .find_map(|line| {
                    let trimmed = line.trim_start();
                    let rest = trimmed.strip_prefix("title")?;
                    if rest.is_empty() || !rest.starts_with(char::is_whitespace) {
                        return None;
                    }
                    let val = rest.trim();
                    (!val.is_empty()).then(|| val.to_owned())
                })
                .unwrap_or_default();
            (caption, diagram_kind(src).to_owned())
        }
    }
}

pub fn next_diagram_name(dir: &Path, tid: &str) -> String {
    for n in 1.. {
        let name = format!("{tid}-{n}");
        let taken = [".d2", ".fig.json", ".puml", ".svg"]
            .iter()
            .any(|ext| dir.join(format!("{name}{ext}")).exists());
        if !taken {
            return name;
        }
    }
    unreachable!()
}

/// Lifecycle state of a lesson tutor thread, preserving exact `snake_case` wire strings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadStatus {
    #[default]
    Pending,
    Answered,
    Error,
}

impl ThreadStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Answered => "answered",
            Self::Error => "error",
        }
    }
}

impl fmt::Display for ThreadStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Anchor {
    pub quote: String,
    pub prefix: String,
    pub suffix: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Message {
    pub role: String,
    pub text: String,
    pub at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Thread {
    pub id: String,
    pub kind: String,
    pub lang: String,
    pub anchor: Option<Anchor>,
    pub status: ThreadStatus,
    pub messages: Vec<Message>,
    pub created: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ThreadsFile {
    pub threads: Vec<Thread>,
}

fn lesson_dir_in(library_root: &Path, course: &str, lid: &str) -> Result<PathBuf, FsError> {
    if !fsutil::valid_name(course) || !fsutil::valid_name(lid) {
        return Err(FsError::Invalid("unknown lesson".into()));
    }
    let course_dir = fsutil::safe_join(library_root, course)?;
    let dir = fsutil::safe_join(&course_dir.join("study").join("lessons"), lid)?;
    if !dir.is_dir() {
        return Err(FsError::Invalid("unknown lesson".into()));
    }
    Ok(dir)
}

pub fn threads_path_in(library_root: &Path, course: &str, lid: &str) -> Result<PathBuf, FsError> {
    let dir = lesson_dir_in(library_root, course, lid)?;
    fsutil::safe_join(&dir, "threads.json")
}

pub fn load_threads(path: &Path) -> Result<ThreadsFile, FsError> {
    Ok(fsutil::read_json(path)?.unwrap_or_default())
}

/// Serialize tutor questions per lesson.
pub fn with_tutor_lock<T>(
    library_root: &Path,
    course: &str,
    lid: &str,
    f: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let course_dir = fsutil::safe_join(library_root, course).map_err(|error| error.to_string())?;
    let lock_key = format!("tutor|{}", key(&course_dir, lid));
    fsutil::with_path_lock(&config_dir().join(lock_key), f)
}

/// Session a resumed `thread.answer` should continue, if the stored session is
/// still fresh for this provider and lesson revision.
pub fn tutor_session(
    library_root: &Path,
    course: &str,
    lid: &str,
    provider: &str,
) -> Result<(String, bool), FsError> {
    let lesson_dir = lesson_dir_in(library_root, course, lid)?;
    let course_dir = fsutil::safe_join(library_root, course)?;
    let session_key = key(&course_dir, lid);
    let Some(existing) = get(&session_key)? else {
        return Ok((String::new(), false));
    };
    let stamp = lesson_stamp(&lesson_dir);
    if fresh(&existing, provider, &stamp) {
        Ok((existing.id, true))
    } else {
        Ok((String::new(), false))
    }
}

/// The current thread as prompt context: its anchor and all its messages.
pub fn thread_context(
    library_root: &Path,
    course: &str,
    lid: &str,
    tid: &str,
) -> Result<Option<Value>, FsError> {
    if !fsutil::valid_name(tid) {
        return Err(FsError::Invalid("invalid thread id".into()));
    }
    let path = threads_path_in(library_root, course, lid)?;
    let thread = load_threads(&path)?
        .threads
        .into_iter()
        .find(|thread| thread.id == tid);
    thread
        .map(|thread| {
            serde_json::to_value(thread).map_err(|error| FsError::Invalid(error.to_string()))
        })
        .transpose()
}

/// Drop a lesson's stale provider session after a failed continuation.
pub fn drop_tutor_session(library_root: &Path, course: &str, lid: &str) -> Result<(), FsError> {
    let course_dir = fsutil::safe_join(library_root, course)?;
    let session_key = key(&course_dir, lid);
    delete(&session_key)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn finish_thread_with_session(
    library_root: &Path,
    course: &str,
    lid: &str,
    tid: &str,
    job_id: &str,
    result: Result<&str, &str>,
    provider: &str,
    session: &str,
    resume: bool,
    allow_offline_session: bool,
) -> Result<(), FsError> {
    if !fsutil::valid_name(tid) {
        return Err(FsError::Invalid("invalid thread id".into()));
    }
    let path = threads_path_in(library_root, course, lid)?;
    let now = crate::timeutil::now_iso();
    let answer = fsutil::with_path_lock(&path, || -> Result<Option<String>, FsError> {
        let mut file = load_threads(&path)?;
        let Some(thread) = file.threads.iter_mut().find(|thread| thread.id == tid) else {
            tracing::warn!(job_id = %job_id, thread = %tid, "thread vanished before the answer");
            return Ok(None);
        };
        match result {
            Err(error) => {
                thread.status = ThreadStatus::Error;
                thread.error = Some(error.to_owned());
                fsutil::write_json_atomic(&path, &file)?;
                Ok(None)
            }
            Ok(text) if text.trim().is_empty() => {
                thread.status = ThreadStatus::Error;
                thread.error = Some("the tutor returned an empty answer".into());
                fsutil::write_json_atomic(&path, &file)?;
                Ok(None)
            }
            Ok(text) => {
                thread.messages.push(Message {
                    role: "tutor".into(),
                    text: text.to_owned(),
                    at: now.clone(),
                    job: Some(job_id.to_owned()),
                });
                thread.status = ThreadStatus::Answered;
                thread.error = None;
                fsutil::write_json_atomic(&path, &file)?;
                Ok(Some(text.to_owned()))
            }
        }
    })?;
    if answer.is_none() {
        return Ok(());
    }

    let course_dir = fsutil::safe_join(library_root, course)?;
    let lesson_dir = lesson_dir_in(library_root, course, lid)?;
    let stamp = lesson_stamp(&lesson_dir);
    let session_key = key(&course_dir, lid);
    let existing = get(&session_key)?;
    let session_record = match existing {
        Some(previous) if resume && fresh(&previous, provider, &stamp) => {
            let id = if session.is_empty() {
                previous.id.clone()
            } else {
                session.to_owned()
            };
            if id.is_empty() {
                return Ok(());
            }
            TutorSession {
                id,
                provider: provider.to_owned(),
                stamp: stamp.clone(),
                turns: previous.turns + 1,
                updated: now.clone(),
                ..previous
            }
        }
        _ => {
            let id = if !session.is_empty() {
                session.to_owned()
            } else if allow_offline_session {
                format!("offline-{job_id}")
            } else {
                return Ok(());
            };
            TutorSession {
                provider: provider.to_owned(),
                id,
                stamp,
                turns: 1,
                started: now.clone(),
                updated: now,
            }
        }
    };
    if let Err(error) = put(&session_key, &session_record) {
        tracing::warn!(job_id = %job_id, error = %error, "could not save tutor session");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagram_fences_and_meta_match_go() {
        let text = "Before\r\n```fig\r\n{\"version\":1,\"engine\":\"plot\",\"title\":{\"en\":\"Curve\"},\"spec\":{}}\r\n```\r\nMiddle\n```D2\t\na -> b\n```\nAfter";
        let fences = find_diagram_fences(text);
        assert_eq!(fences.len(), 2);
        assert_eq!(fences[0].lang, "fig");
        assert_eq!(
            tutor_diagram_meta("fig", &fences[0].src),
            ("Curve".to_owned(), "plot".to_owned())
        );
        assert_eq!(fences[1].lang, "d2");
        assert_eq!(fences[1].src, "a -> b");
        assert_eq!(
            tutor_diagram_meta("d2", &fences[1].src),
            (String::new(), "d2".to_owned())
        );
        assert_eq!(
            tutor_diagram_meta(
                "plantuml",
                "@startuml\ntitle Auth flow\nactor Alice\nAlice -> Bob: hi\n@enduml"
            ),
            ("Auth flow".to_owned(), "sequence".to_owned())
        );

        let dir = tempfile::tempdir().unwrap();
        assert_eq!(next_diagram_name(dir.path(), "t1"), "t1-1");
        std::fs::write(dir.path().join("t1-1.fig.json"), "{}").unwrap();
        assert_eq!(next_diagram_name(dir.path(), "t1"), "t1-2");
    }

    #[test]
    fn thread_status_serde_round_trip() {
        for (variant, wire) in [
            (ThreadStatus::Pending, "\"pending\""),
            (ThreadStatus::Answered, "\"answered\""),
            (ThreadStatus::Error, "\"error\""),
        ] {
            assert_eq!(serde_json::to_string(&variant).unwrap(), wire);
            assert_eq!(serde_json::from_str::<ThreadStatus>(wire).unwrap(), variant);
        }
        assert!(serde_json::from_str::<ThreadStatus>("\"running\"").is_err());
    }
}
