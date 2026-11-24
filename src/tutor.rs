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
use serde_json::Value;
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

static STORE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn store_lock() -> Result<MutexGuard<'static, ()>, FsError> {
    STORE_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .map_err(|_| FsError::Invalid("tutor store lock poisoned".into()))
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
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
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
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_file_name(format!("{STORE_FILE}.tmp"));
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Go's `tutorKey`: the owner keeps the legacy key, guests append `|learner`.
pub fn key(course_dir: &Path, lid: &str, learner: &str) -> String {
    let base = format!("{}|{lid}", course_dir.to_string_lossy().to_lowercase());
    if learner.is_empty() {
        base
    } else {
        format!("{base}|{learner}")
    }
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
