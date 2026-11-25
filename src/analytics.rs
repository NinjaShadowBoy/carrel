//! Persistent analytics event log: `<config_dir>/jobs/analytics.jsonl`.
//!
//! Mirrors Go's jobs.Manager append-only event log, without rotation.

use crate::api::analytics::{AnalyticsEvent, event_from_job};
use crate::api::jobs::Job;
use std::collections::BTreeSet;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

const EVENT_FILE: &str = "analytics.jsonl";

/// One append-only JSONL file guarded by a local write lock.
#[derive(Debug)]
pub struct AnalyticsStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl AnalyticsStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            path: dir.into().join(EVENT_FILE),
            lock: Mutex::new(()),
        }
    }

    pub fn append(&self, event: &AnalyticsEvent) -> io::Result<()> {
        let mut line = serde_json::to_vec(event)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        line.push(b'\n');
        let _guard = self.lock.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        file.write_all(&line)
    }

    /// Reads all parseable, identified lines; truncated or malformed ones are skipped.
    pub fn read(&self) -> Vec<AnalyticsEvent> {
        let Ok(bytes) = std::fs::read(&self.path) else {
            return Vec::new();
        };
        let bytes = crate::fsutil::strip_bom(&bytes);
        String::from_utf8_lossy(bytes)
            .lines()
            .filter_map(|line| serde_json::from_str::<AnalyticsEvent>(line).ok())
            .filter(|event| !event.id.is_empty())
            .collect()
    }

    /// Go's `backfillLocked`: record finished or usage-bearing jobs that predate
    /// the event log, skipping anything already recorded by event id.
    pub fn backfill(&self, jobs: &[Job]) -> io::Result<()> {
        let mut seen: BTreeSet<String> = self.read().into_iter().map(|event| event.id).collect();
        for job in jobs {
            if job.finished.is_none() && job.usage.is_none() {
                continue;
            }
            let event = event_from_job(job);
            if event.id.is_empty() || !seen.insert(event.id.clone()) {
                continue;
            }
            self.append(&event)?;
        }
        Ok(())
    }
}

static STORE: OnceLock<AnalyticsStore> = OnceLock::new();

/// Explicit initialisation for startup code and tests.
pub fn init(dir: impl Into<PathBuf>) {
    let _ = STORE.set(AnalyticsStore::new(dir));
}

pub fn init_default() {
    init(crate::config::config_dir().join("jobs"));
}

/// Best-effort sink: a failed analytics write must never fail a job or request.
pub fn record(event: AnalyticsEvent) {
    let Some(store) = STORE.get() else {
        return;
    };
    if let Err(error) = store.append(&event) {
        tracing::warn!(error = %error, "analytics event write failed");
    }
}

pub fn events() -> Vec<AnalyticsEvent> {
    STORE.get().map(AnalyticsStore::read).unwrap_or_default()
}

/// Injected startup hook: callers pass whatever job snapshot they loaded. No
/// persisted job files are read here, so tests can supply jobs directly.
pub fn startup_backfill(store: &AnalyticsStore, jobs: &[Job]) -> io::Result<()> {
    store.backfill(jobs)
}
