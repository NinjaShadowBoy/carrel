//! Structured JSONL activity log: `<config_dir>/logs/carrel.jsonl`.
//!
//! Mirrors Go's `internal/diag` rotating file: RFC3339 UTC entries, 5 MB cap and
//! three backups. The in-memory debug ring stays in `api::system`; this module
//! is an additive sink and never changes the `/api/debug/logs` response.

use crate::api::system_routes::system::scrub;
use crate::timeutil::now_iso;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub const DEFAULT_MAX_BYTES: u64 = 5 * 1024 * 1024;
pub const DEFAULT_MAX_BACKUPS: usize = 3;
const LOG_FILE: &str = "carrel.jsonl";

/// One JSONL record; optional fields are omitted rather than emitted as null.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub time: String,
    pub level: String,
    pub msg: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attrs: Option<BTreeMap<String, String>>,
}

impl Entry {
    #[allow(dead_code)] // used by the JSONL contract tests
    pub fn new(level: impl Into<String>, msg: impl Into<String>) -> Self {
        Self {
            time: now_iso(),
            level: level.into(),
            msg: msg.into(),
            component: None,
            request_id: None,
            attrs: None,
        }
    }

    /// Redacts sensitive keys and scrubs text before the line reaches disk.
    fn redacted(mut self) -> Self {
        let home = crate::fsutil::home_dir_string();
        self.msg = clean(&self.msg, &home);
        if let Some(component) = self.component.as_mut() {
            *component = clean(component, &home);
        }
        if let Some(request_id) = self.request_id.as_mut() {
            *request_id = clean(request_id, &home);
        }
        if let Some(attrs) = self.attrs.as_mut() {
            for (key, value) in attrs.iter_mut() {
                *value = if is_sensitive_key(key) {
                    "[REDACTED]".to_owned()
                } else {
                    clean(value, &home)
                };
            }
        }
        self
    }
}

fn is_sensitive_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    [
        "token",
        "secret",
        "password",
        "cookie",
        "authorization",
        "pairing",
        "answer",
    ]
    .iter()
    .any(|part| key.contains(part))
}

/// Masks well-known credential labels in free text before the path scrub.
pub(crate) fn clean(text: &str, home: &str) -> String {
    let mut value = text.to_owned();
    for label in [
        "bearer ",
        "authorization:",
        "cookie:",
        "set-cookie:",
        "token=",
        "password=",
    ] {
        value = mask_labelled(&value, label);
    }
    scrub(&value, home, "")
}

fn mask_labelled(text: &str, label: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut searched = lower.as_str();
    while let Some(position) = searched.find(label) {
        let end = position + label.len();
        out.push_str(&rest[..end]);
        let after = &rest[end..];
        let spaces = after.len() - after.trim_start().len();
        out.push_str(&after[..spaces]);
        let secret = after[spaces..]
            .split(|c: char| c.is_whitespace() || c == '"' || c == '\'')
            .next()
            .unwrap_or("");
        out.push_str("[REDACTED]");
        rest = &after[spaces + secret.len()..];
        searched = &searched[end + spaces + secret.len()..];
    }
    out.push_str(rest);
    out
}

fn default_log_dir() -> PathBuf {
    crate::config::config_dir().join("logs")
}

fn backup(path: &Path, index: usize) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(format!(".{index}"));
    PathBuf::from(name)
}

/// Appends newline-delimited entries, rotating before an oversized line lands.
#[derive(Debug)]
pub struct JsonlLogger {
    dir: PathBuf,
    max_bytes: u64,
    max_backups: usize,
    lock: Mutex<()>,
}

impl JsonlLogger {
    pub fn new(dir: impl Into<PathBuf>, max_bytes: u64, max_backups: usize) -> Self {
        Self {
            dir: dir.into(),
            max_bytes: max_bytes.max(1),
            max_backups: max_backups.max(1),
            lock: Mutex::new(()),
        }
    }

    pub fn path(&self) -> PathBuf {
        self.dir.join(LOG_FILE)
    }

    pub fn append(&self, entry: Entry) -> io::Result<()> {
        let mut line = serde_json::to_vec(&entry.redacted())
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        line.push(b'\n');
        let _guard = self.lock.lock().unwrap_or_else(|error| error.into_inner());
        std::fs::create_dir_all(&self.dir)?;
        let path = self.path();
        let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
        if file.metadata()?.len() > 0
            && file.metadata()?.len().saturating_add(line.len() as u64) >= self.max_bytes
        {
            drop(file);
            self.rotate(&path)?;
            file = OpenOptions::new().create(true).append(true).open(&path)?;
        }
        file.write_all(&line)
    }

    fn rotate(&self, path: &Path) -> io::Result<()> {
        let _ = std::fs::remove_file(backup(path, self.max_backups));
        for index in (1..self.max_backups).rev() {
            let source = backup(path, index);
            let destination = backup(path, index + 1);
            let _ = std::fs::remove_file(&destination);
            if source.exists() {
                std::fs::rename(source, destination)?;
            }
        }
        let first = backup(path, 1);
        let _ = std::fs::remove_file(&first);
        if path.exists() {
            std::fs::rename(path, first)?;
        }
        Ok(())
    }
}

/// Reads all parseable lines; truncated or malformed lines are skipped.
#[allow(dead_code)] // used by the JSONL contract tests
pub fn read_entries(path: &Path) -> Vec<Entry> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    String::from_utf8_lossy(crate::fsutil::strip_bom(&bytes))
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

static LOGGER: OnceLock<JsonlLogger> = OnceLock::new();

/// Explicit initialisation for startup code and tests.
pub fn init(dir: impl Into<PathBuf>) {
    let _ = LOGGER.set(JsonlLogger::new(
        dir,
        DEFAULT_MAX_BYTES,
        DEFAULT_MAX_BACKUPS,
    ));
}

pub fn init_default() {
    init(default_log_dir());
}

/// Configured JSONL path, or "" when file logging was never initialised.
/// When `CARREL_CONFIG_DIR` is injected (tests), prefer that path so the result
/// stays deterministic even if the process-wide OnceLock was claimed earlier.
pub fn log_file() -> String {
    if std::env::var_os("CARREL_CONFIG_DIR").is_some_and(|value| !value.is_empty()) {
        return default_log_dir()
            .join(LOG_FILE)
            .to_string_lossy()
            .into_owned();
    }
    LOGGER
        .get()
        .map(|logger| logger.path().to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Enables file logging when the config dir is explicitly injected, so tests
/// never write to the user's real config folder. Production startup calls
/// `init_default`.
pub fn init_from_env() {
    if std::env::var_os("CARREL_CONFIG_DIR").is_some_and(|value| !value.is_empty()) {
        init_default();
    }
}

/// Best-effort sink: a failed diagnostic write must never fail a request.
pub fn log(entry: Entry) {
    init_from_env();
    let Some(logger) = LOGGER.get() else {
        return;
    };
    if let Err(error) = logger.append(entry) {
        tracing::warn!(error = %error, sink = "jsonl", "jsonl log write failed");
    }
}
