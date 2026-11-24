use super::summary::{ConceptState, HistoryEntry, Progress};
use super::types::{
    Attempt, Contest, ExamExport, Item, NewOpts, PendingAttempt, PendingAuto, PendingItem,
    SubmitBody, SubmitItem,
};
use crate::fsutil::{self, FsError};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// encoding/json prints integral float64 values without a `.0`.
fn pending_number(value: f64) -> Value {
    if value.is_finite()
        && value.fract() == 0.0
        && value >= i64::MIN as f64
        && value <= i64::MAX as f64
    {
        json!(value as i64)
    } else {
        json!(value)
    }
}

pub struct Store {
    pub dir: PathBuf,
    pub course: String,
    pub primary: String,
}

impl Store {
    pub fn new(dir: PathBuf, course: String, primary: String) -> Self {
        Self {
            dir,
            course,
            primary,
        }
    }

    pub fn bank_path(&self) -> PathBuf {
        self.dir.join("bank.json")
    }

    pub fn progress_path(&self) -> PathBuf {
        self.dir.join("progress.json")
    }

    pub fn attempts_dir(&self) -> PathBuf {
        self.dir.join("attempts")
    }

    /// Go's `Store.ScansDir`, guarded by the same attempt-id rule as attempt paths.
    pub fn scans_dir(&self, aid: &str) -> Result<String, FsError> {
        if !valid_attempt_id(aid) {
            return Err(FsError::Invalid("bad attempt id".into()));
        }
        Ok(self
            .dir
            .join("scans")
            .join(aid)
            .to_string_lossy()
            .into_owned())
    }

    /// Go's `Store.Pending`: every submitted attempt with its raw pending items.
    pub fn pending(&self) -> Result<Vec<PendingAttempt>, FsError> {
        let course_root = self
            .dir
            .parent()
            .and_then(Path::parent)
            .unwrap_or(&self.dir);
        let mut out = Vec::new();
        for attempt in self.load_attempts()? {
            if attempt.status != "submitted" {
                continue;
            }
            let mut items = Vec::new();
            for item in &attempt.items {
                if !super::grading::needs_grade(item) {
                    continue;
                }
                let q = &item.q;
                let raw = |key: &str| q.get(key).cloned().unwrap_or(Value::Null);
                let diagram = q.get("diagram").filter(|value| !value.is_null()).cloned();
                let diagram_source = diagram
                    .as_ref()
                    .and_then(|value| value.get("src").and_then(Value::as_str))
                    .map(|src| crate::library::validate::resolve_diagram_source(course_root, src))
                    .unwrap_or_default();
                items.push(PendingItem {
                    n: item.n,
                    concept: item.concept_title.clone(),
                    concept_id: item.concept.clone(),
                    format: q
                        .get("format")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    diagram,
                    diagram_source,
                    prompt: raw("prompt"),
                    options: raw("options"),
                    key: raw("key"),
                    rubric: raw("rubric"),
                    model_answer: raw("model_answer"),
                    sources: item.sources.clone(),
                    answer: item.answer.clone(),
                    auto: item.auto.as_ref().map(|auto| PendingAuto {
                        pts: pending_number(auto.pts),
                        max: pending_number(auto.max),
                    }),
                    contest: item.contest.clone(),
                });
            }
            out.push(PendingAttempt {
                attempt: attempt.id.clone(),
                mode: attempt.mode.clone(),
                lang: attempt.lang.clone(),
                needs_transcription: attempt.needs_transcription,
                scans: self.scans_dir(&attempt.id)?,
                items,
            });
        }
        Ok(out)
    }

    /// Persist one scan under `study/exam/scans/<aid>`, matching Go's
    /// collision suffixes (`name.png`, `name-2.png`, ...). The caller holds no
    /// lock: this method serializes writes for the whole scan directory.
    pub fn save_scan(&self, aid: &str, name: &str, bytes: &[u8]) -> Result<String, FsError> {
        if !valid_attempt_id(aid) || !fsutil::valid_name(name) {
            return Err(FsError::Invalid("bad scan name".into()));
        }
        let scans_dir = self.dir.join("scans").join(aid);
        let _guard = lock_dir(&scans_dir);
        let mut candidate = name.to_owned();
        let mut suffix = 2;
        let path = loop {
            let relative = format!("scans/{aid}/{candidate}");
            let path = fsutil::safe_join(&self.dir, &relative)?;
            match fs::symlink_metadata(&path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => break path,
                Ok(_) => {}
                Err(error) => return Err(error.into()),
            }
            let extension = Path::new(&candidate)
                .extension()
                .and_then(|part| part.to_str())
                .unwrap_or("");
            let stem = if extension.is_empty() {
                candidate.clone()
            } else {
                candidate[..candidate.len() - extension.len() - 1].to_owned()
            };
            candidate = if extension.is_empty() {
                format!("{stem}-{suffix}")
            } else {
                format!("{stem}-{suffix}.{extension}")
            };
            suffix += 1;
        };
        write_bytes_atomic(&path, bytes)?;
        Ok(candidate)
    }

    pub fn has_bank(&self) -> bool {
        self.bank_path().is_file()
    }

    pub fn load_bank(&self) -> Result<Value, FsError> {
        let bytes = match fs::read(self.bank_path()) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(FsError::Invalid("exam bank does not exist".into()));
            }
            Err(e) => return Err(e.into()),
        };
        let v: Value = serde_json::from_slice(&bytes)?;
        Ok(v)
    }

    /// Append misconceptions to bank concepts by exact id, mirroring Go's
    /// `Store.AddMisconceptions`; returns how many entries were added.
    pub fn add_misconceptions(&self, entries: &[(String, String)]) -> Result<usize, FsError> {
        if entries.is_empty() {
            return Ok(0);
        }
        let _guard = lock_dir(&self.dir);
        let mut bank = self.load_bank()?;
        let now = now_iso();
        let mut added = 0;
        if let Some(concepts) = bank.get_mut("concepts").and_then(Value::as_array_mut) {
            for (concept_id, text) in entries {
                let text = text.trim();
                if text.is_empty() {
                    continue;
                }
                for concept in concepts.iter_mut() {
                    if concept.get("id").and_then(Value::as_str) != Some(concept_id.as_str()) {
                        continue;
                    }
                    let list = concept
                        .get("misconceptions")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    if list.iter().any(|existing| {
                        existing
                            .as_str()
                            .is_some_and(|value| value.trim().eq_ignore_ascii_case(text))
                    }) {
                        continue;
                    }
                    let mut list = list;
                    list.push(Value::String(text.to_owned()));
                    concept["misconceptions"] = Value::Array(list);
                    stamp(concept, &now);
                    added += 1;
                }
            }
        }
        if added == 0 {
            return Ok(0);
        }
        stamp(&mut bank, &now);
        let bytes = serde_json::to_vec_pretty(&bank)?;
        write_bytes_atomic(&self.bank_path(), &bytes)?;
        Ok(added)
    }

    fn attempt_path(&self, id: &str) -> Result<PathBuf, FsError> {
        if !valid_attempt_id(id) {
            return Err(FsError::Invalid("bad attempt id".into()));
        }
        Ok(self.attempts_dir().join(format!("{id}.json")))
    }

    pub fn load_attempt(&self, id: &str) -> Result<Attempt, FsError> {
        let path = self.attempt_path(id)?;
        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(FsError::Invalid("attempt does not exist".into()));
            }
            Err(e) => return Err(e.into()),
        };
        let a: Attempt = serde_json::from_slice(&bytes)?;
        Ok(a)
    }

    pub fn save_attempt(&self, a: &Attempt) -> Result<(), FsError> {
        let _guard = lock_dir(&self.attempts_dir());
        self.save_attempt_locked(a)
    }

    /// Caller holds the attempts-directory lock (so read-modify-write callers
    /// cannot be interleaved by another request).
    fn save_attempt_locked(&self, a: &Attempt) -> Result<(), FsError> {
        let path = self.attempt_path(&a.id)?;
        let bytes = serde_json::to_vec_pretty(a)?;
        write_bytes_atomic(&path, &bytes)
    }

    pub fn load_attempts(&self) -> Result<Vec<Attempt>, FsError> {
        let dir = self.attempts_dir();
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };
        let mut out = Vec::new();
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_dir() || !name.ends_with(".json") || name.starts_with('.') {
                continue;
            }
            let bytes = fs::read(entry.path())?;
            let a: Attempt = serde_json::from_slice(&bytes)?;
            out.push(a);
        }
        out.sort_by(|a, b| a.created.cmp(&b.created));
        Ok(out)
    }

    pub fn new_attempt(&self, opts: NewOpts) -> Result<Attempt, FsError> {
        let _guard = lock_dir(&self.attempts_dir());
        let bank = self.load_bank()?;
        let concepts = bank
            .get("concepts")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if concepts.is_empty() {
            return Err(FsError::Invalid("the exam bank is empty".into()));
        }
        let topics_filter: std::collections::HashSet<String> = if opts.topics.is_empty() {
            bank.get("topics")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|t| t.get("id").and_then(Value::as_str).map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            opts.topics.iter().cloned().collect()
        };

        let mut chosen: Vec<Value> = Vec::new();
        for c in &concepts {
            let topic = c.get("topic").and_then(Value::as_str).unwrap_or("");
            if !topics_filter.is_empty() && !topics_filter.contains(topic) {
                continue;
            }
            if !opts.concepts.is_empty()
                && !opts
                    .concepts
                    .iter()
                    .any(|id| id == c.get("id").and_then(Value::as_str).unwrap_or(""))
            {
                let kind = if opts.kind.is_empty() {
                    "exam"
                } else {
                    &opts.kind
                };
                if kind != "lesson" {
                    continue;
                }
            }
            chosen.push(c.clone());
        }
        if opts.concepts.iter().any(|_| true) {
            let kind = if opts.kind.is_empty() {
                "exam"
            } else {
                &opts.kind
            };
            if kind == "lesson" {
                let mut filtered = Vec::new();
                for id in &opts.concepts {
                    if let Some(c) = concepts
                        .iter()
                        .find(|c| c.get("id").and_then(Value::as_str) == Some(id))
                    {
                        filtered.push(c.clone());
                    }
                }
                if !filtered.is_empty() {
                    chosen = filtered;
                }
            }
        }
        if chosen.is_empty() {
            return Err(FsError::Invalid("no concepts available".into()));
        }
        let count = if opts.count <= 0 {
            chosen.len() as i64
        } else {
            opts.count
        };
        if count < chosen.len() as i64 {
            chosen.truncate(count as usize);
        }

        let kind = if opts.kind.is_empty() {
            "exam".to_owned()
        } else {
            opts.kind.clone()
        };
        let mode = if opts.mode == "paper" {
            "paper".to_owned()
        } else {
            "screen".to_owned()
        };
        let lang = if ["fr", "en", "both"].contains(&opts.lang.as_str()) {
            opts.lang.clone()
        } else {
            if self.primary.is_empty() {
                "en".to_owned()
            } else {
                self.primary.clone()
            }
        };

        let mut items: Vec<Item> = Vec::new();
        let mut total_min = 0.0_f64;
        for (i, c) in chosen.iter().enumerate() {
            let variants = c
                .get("variants")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if variants.is_empty() {
                continue;
            }
            let v = variants[0].clone();
            let points = v
                .get("choice_points")
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
                + v.get("rubric")
                    .and_then(Value::as_array)
                    .map(|r| {
                        r.iter()
                            .filter_map(|p| p.get("pts").and_then(Value::as_f64))
                            .sum()
                    })
                    .unwrap_or(0.0);
            let minutes = v.get("minutes").and_then(Value::as_f64).unwrap_or(3.0);
            total_min += minutes;
            let sources = c
                .get("sources")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            items.push(Item {
                n: (i + 1) as i64,
                concept: c.get("id").and_then(Value::as_str).unwrap_or("").to_owned(),
                concept_title: c.get("title").cloned().unwrap_or(Value::Null),
                topic: c
                    .get("topic")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                variant: v.get("id").and_then(Value::as_str).unwrap_or("").to_owned(),
                points,
                sources,
                q: v,
                answer: Value::Null,
                auto: None,
                grading: None,
                contest: None,
            });
        }

        let minutes = if opts.minutes > 0.0 {
            opts.minutes as i64
        } else {
            (total_min.max(5.0)) as i64
        };

        let id = new_attempt_id();
        let created = now_iso();
        let attempt = Attempt {
            id,
            course: self.course.clone(),
            mode,
            kind,
            status: "in_progress".to_owned(),
            created,
            started: None,
            finished: None,
            limit_min: minutes,
            bank_version: bank.get("version").cloned().unwrap_or(Value::Null),
            lang,
            needs_transcription: false,
            items,
            score: None,
        };
        self.save_attempt_locked(&attempt)?;
        Ok(attempt)
    }

    pub fn start(&self, id: &str) -> Result<Attempt, FsError> {
        let _guard = lock_dir(&self.attempts_dir());
        let mut a = self.load_attempt(id)?;
        if a.started.is_none() {
            a.started = Some(now_iso());
        }
        // idempotent status
        if a.status.is_empty() {
            a.status = "in_progress".to_owned();
        }
        self.save_attempt_locked(&a)?;
        Ok(a)
    }

    pub fn submit(&self, id: &str, body: SubmitBody) -> Result<Attempt, FsError> {
        let _guard = lock_dir(&self.attempts_dir());
        let mut a = self.load_attempt(id)?;
        if a.status != "in_progress" {
            return Err(FsError::Invalid("attempt already submitted".into()));
        }
        let mut answers = std::collections::BTreeMap::new();
        for x in &body.items {
            answers.insert(x.n, x.answer.clone());
        }
        for it in &mut a.items {
            if let Some(ans) = answers.get(&it.n) {
                it.answer = ans.clone();
            }
        }
        let now = now_iso();
        a.finished = Some(now);
        if !body.started.is_empty() {
            a.started = Some(body.started.clone());
        }
        a.status = "submitted".to_owned();
        self.save_attempt_locked(&a)?;
        Ok(a)
    }

    pub fn abandon(&self, id: &str) -> Result<(), FsError> {
        let _guard = lock_dir(&self.attempts_dir());
        let a = self.load_attempt(id)?;
        if a.status == "in_progress" {
            let path = self.attempt_path(id)?;
            let _ = fs::remove_file(path);
        }
        Ok(())
    }

    pub fn contest(&self, id: &str, n: i64, note: &str) -> Result<Attempt, FsError> {
        let _guard = lock_dir(&self.attempts_dir());
        let mut a = self.load_attempt(id)?;
        if a.status == "in_progress" {
            return Err(FsError::Invalid("attempt not submitted yet".into()));
        }
        let Some(item) = a.items.iter_mut().find(|it| it.n == n) else {
            return Err(FsError::Invalid(format!("no item {n}")));
        };
        item.contest = Some(Contest {
            note: note.to_owned(),
            at: now_iso(),
            resolution: String::new(),
        });
        a.status = "submitted".to_owned();
        self.save_attempt_locked(&a)?;
        Ok(a)
    }

    pub fn grade_locally(&self, id: &str) -> Result<(Attempt, i64), FsError> {
        let _guard = lock_dir(&self.attempts_dir());
        let mut a = self.load_attempt(id)?;
        if a.status == "in_progress" {
            return Err(FsError::Invalid("attempt not submitted yet".into()));
        }
        let graded = super::grading::grade_locally(&mut a, &now_iso());
        // A provider error must not discard closed credit already earned.
        self.save_attempt_locked(&a)?;
        Ok((a, graded?))
    }

    pub fn export(&self) -> Result<ExamExport, FsError> {
        let progress = match fs::read(self.progress_path()) {
            Ok(bytes) => serde_json::from_str::<Value>(
                String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}'),
            )
            .unwrap_or(Value::Null),
            Err(_) => Value::Null,
        };
        Ok(ExamExport {
            course: self.course.clone(),
            exported: now_iso(),
            progress,
            attempts: self.load_attempts()?,
        })
    }

    pub fn import(&self, data: &ExamExport) -> Result<i64, FsError> {
        let _guard = lock_dir(&self.attempts_dir());
        let mut added = 0;
        for attempt in &data.attempts {
            if self.attempt_path(&attempt.id)?.exists() {
                continue;
            }
            self.save_attempt_locked(attempt)?;
            added += 1;
        }
        // Go's Import always recomputes progress.json from the attempts.
        self.recompute()?;
        Ok(added)
    }

    /// Rebuild progress.json from completed attempts, as Go's `Recompute` does.
    pub fn recompute(&self) -> Result<Value, FsError> {
        const INTERVALS: [i64; 6] = [1, 2, 5, 12, 30, 60];
        let mut concepts: HashMap<String, ConceptState> = HashMap::new();
        for attempt in self.load_attempts()? {
            if attempt.status == "in_progress" {
                continue;
            }
            let when = attempt
                .finished
                .as_deref()
                .filter(|value| !value.is_empty())
                .unwrap_or(&attempt.created);
            let Some(day) = parse_day(when) else {
                continue;
            };
            for item in &attempt.items {
                if !super::grading::item_done(item) {
                    continue;
                }
                let points = item.auto.as_ref().map_or(0.0, |auto| auto.pts)
                    + item
                        .grading
                        .as_ref()
                        .and_then(|grading| grading.pts)
                        .unwrap_or(0.0);
                let ratio = if item.points == 0.0 {
                    0.0
                } else {
                    points / item.points
                };
                let state = concepts.entry(item.concept.clone()).or_default();
                state.seen += 1;
                let confidence = item
                    .answer
                    .get("confidence")
                    .cloned()
                    .unwrap_or(Value::Null);
                let time_ms = item.answer.get("time_ms").cloned().unwrap_or(Value::Null);
                let interval = if ratio >= 0.8 {
                    state.box_index = (state.box_index + 1).min(INTERVALS.len() as i64 - 1);
                    state.confident_error = false;
                    INTERVALS[state.box_index as usize]
                } else if ratio >= 0.5 {
                    1
                } else {
                    state.box_index = 0;
                    state.lapses += 1;
                    if confidence.as_str() == Some("sure") {
                        state.confident_error = true;
                    }
                    1
                };
                state.due = format_day(day + interval);
                state.history.push(HistoryEntry {
                    date: format_day(day),
                    attempt: attempt.id.clone(),
                    variant: item.variant.clone(),
                    format: item
                        .q
                        .get("format")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    r: round3(ratio),
                    confidence,
                    time_ms,
                });
            }
        }
        let progress = Progress::new(self.course.clone(), now_iso(), concepts);
        let bytes = serde_json::to_vec_pretty(&progress)?;
        let path = self.progress_path();
        let _guard = lock_dir(&self.dir);
        write_bytes_atomic(&path, &bytes)?;
        Ok(json!({
            "course": progress.course,
            "updated": progress.updated,
            "concepts": progress.concepts,
        }))
    }

    pub fn summary_value(&self, lessons: &HashMap<String, Vec<String>>) -> Result<Value, FsError> {
        let bank = self.load_bank()?;
        let progress = match fs::read(self.progress_path()) {
            Ok(bytes) => serde_json::from_slice::<Value>(&bytes).ok(),
            Err(_) => None,
        };
        let attempts = self.load_attempts()?;
        let today: String = now_iso().chars().take(10).collect();
        Ok(serde_json::to_value(super::summary::build_summary(
            &self.course,
            &bank,
            progress.as_ref(),
            &attempts,
            lessons,
            &today,
        ))?)
    }
}

fn stamp(object: &mut Value, now: &str) {
    let Some(map) = object.as_object_mut() else {
        return;
    };
    if map
        .get("created")
        .and_then(Value::as_str)
        .unwrap_or("")
        .is_empty()
    {
        map.insert("created".to_owned(), Value::String(now.to_owned()));
    }
    map.insert("updated".to_owned(), Value::String(now.to_owned()));
}

fn valid_attempt_id(id: &str) -> bool {
    if id.is_empty() || id.len() > 100 {
        return false;
    }
    id.chars().all(|c| c == '-' || c.is_ascii_alphanumeric())
}

fn new_attempt_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("att-{}", nanos)
}

pub(crate) fn now_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86400) as i64;
    let rem = (secs % 86400) as u32;
    let (y, m, d) = civil_from_days(days);
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", y, m, d, hh, mm, ss)
}

fn civil_from_days(z: i64) -> (i32, u32, u32) {
    // Howard Hinnant's days-from-civil inverse (std-only, no deps).
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    (year as i32, month as u32, day as u32)
}

fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = y as i64;
    let m = m as i64;
    let d = d as i64;
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub(crate) fn parse_day(value: &str) -> Option<i64> {
    let date = value.get(..10)?;
    let year: i32 = date.get(0..4)?.parse().ok()?;
    let month: u32 = date.get(5..7)?.parse().ok()?;
    let day: u32 = date.get(8..10)?.parse().ok()?;
    Some(days_from_civil(year, month, day))
}

fn format_day(days: i64) -> String {
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

pub(crate) fn parse_iso_seconds(value: &str) -> Option<i64> {
    let day = parse_day(value)?;
    let time = value.get(11..19)?;
    let hour: i64 = time.get(0..2)?.parse().ok()?;
    let minute: i64 = time.get(3..5)?.parse().ok()?;
    let second: i64 = time.get(6..8)?.parse().ok()?;
    Some(day * 86_400 + hour * 3600 + minute * 60 + second)
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

fn dir_lock(dir: &Path) -> &'static Mutex<()> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, &'static Mutex<()>>>> = OnceLock::new();
    let map = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    // One tiny leaked Mutex per directory keeps the guard's lifetime simple.
    guard
        .entry(dir.to_path_buf())
        .or_insert_with(|| Box::leak(Box::new(Mutex::new(()))))
}

fn lock_dir(dir: &Path) -> MutexGuard<'static, ()> {
    dir_lock(dir).lock().unwrap_or_else(|e| e.into_inner())
}

/// Atomic temp+rename write; callers must hold the directory lock.
fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), FsError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let name = path
        .file_name()
        .map(|part| part.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file.json".to_owned());
    let tmp = path.with_file_name(format!("{name}.{nanos}.tmp"));
    if let Err(e) = fs::write(&tmp, bytes) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    use std::thread;

    fn to_epoch(s: &str) -> i64 {
        let y: i32 = s[0..4].parse().unwrap();
        let mo: u32 = s[5..7].parse().unwrap();
        let da: u32 = s[8..10].parse().unwrap();
        let hh: u32 = s[11..13].parse().unwrap();
        let mm: u32 = s[14..16].parse().unwrap();
        let ss: u32 = s[17..19].parse().unwrap();
        days_from_civil(y, mo, da) * 86400 + hh as i64 * 3600 + mm as i64 * 60 + ss as i64
    }

    #[test]
    fn concurrent_contests_do_not_clobber_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let exam = dir.path().join("exam");
        std::fs::create_dir_all(exam.join("attempts")).unwrap();
        std::fs::write(
            exam.join("bank.json"),
            r#"{"course":"C","version":1,"topics":[],"concepts":[
                {"id":"c1","topic":"m1","title":"C1","sources":[],"variants":[{"id":"c1.a","format":"mcq","key":1,"choice_points":1}]},
                {"id":"c2","topic":"m1","title":"C2","sources":[],"variants":[{"id":"c2.a","format":"mcq","key":1,"choice_points":1}]}]}"#,
        )
        .unwrap();
        let store = Arc::new(Store::new(exam, "C".to_owned(), "en".to_owned()));
        let attempt = store.new_attempt(NewOpts::default()).unwrap();
        store
            .submit(
                &attempt.id,
                SubmitBody {
                    items: vec![
                        SubmitItem {
                            n: 1,
                            answer: json!({"choice": 1}),
                        },
                        SubmitItem {
                            n: 2,
                            answer: json!({"choice": 1}),
                        },
                    ],
                    started: String::new(),
                },
            )
            .unwrap();

        let barrier = Arc::new(Barrier::new(2));
        let workers: Vec<_> = [(1_i64, "first"), (2, "second")]
            .into_iter()
            .map(|(n, note)| {
                let store = Arc::clone(&store);
                let barrier = Arc::clone(&barrier);
                let aid = attempt.id.clone();
                thread::spawn(move || {
                    barrier.wait();
                    store.contest(&aid, n, note).unwrap();
                })
            })
            .collect();
        for worker in workers {
            worker.join().unwrap();
        }

        let saved = store.load_attempt(&attempt.id).unwrap();
        assert_eq!(
            saved.items[0]
                .contest
                .as_ref()
                .map(|contest| contest.note.as_str()),
            Some("first")
        );
        assert_eq!(
            saved.items[1]
                .contest
                .as_ref()
                .map(|contest| contest.note.as_str()),
            Some("second")
        );
    }

    #[test]
    fn now_iso_rfc3339_shape() {
        let s = now_iso();
        assert_eq!(s.len(), 20);
        assert!(s.ends_with('Z'));
        let b = s.as_bytes();
        assert_eq!(b[4], b'-');
        assert_eq!(b[7], b'-');
        assert_eq!(b[10], b'T');
        assert_eq!(b[13], b':');
        assert_eq!(b[16], b':');
        s[0..4].parse::<u32>().unwrap();
        s[5..7].parse::<u32>().unwrap();
        s[8..10].parse::<u32>().unwrap();
        s[11..13].parse::<u32>().unwrap();
        s[14..16].parse::<u32>().unwrap();
        s[17..19].parse::<u32>().unwrap();

        let a = now_iso();
        let c = now_iso();
        let diff = to_epoch(&c) - to_epoch(&a);
        assert!(diff == 0 || diff == 1, "diff={diff}");
    }

    #[test]
    fn add_misconceptions_dedupes_case_insensitively_and_stamps() {
        let dir = tempfile::tempdir().unwrap();
        let exam = dir.path().join("exam");
        std::fs::create_dir_all(&exam).unwrap();
        std::fs::write(
            exam.join("bank.json"),
            r#"{"course":"C","version":1,"concepts":[{"id":"c1","title":"C1","misconceptions":["Already known"]},{"id":"c2","title":"C2"}]}"#,
        )
        .unwrap();
        let store = Store::new(exam.clone(), "C".to_owned(), "en".to_owned());
        let added = store
            .add_misconceptions(&[
                ("c1".to_owned(), "  ALREADY KNOWN  ".to_owned()),
                ("c1".to_owned(), "  New confusion  ".to_owned()),
                ("missing".to_owned(), "ignored".to_owned()),
            ])
            .unwrap();
        assert_eq!(added, 1);

        let bank: Value =
            serde_json::from_slice(&std::fs::read(exam.join("bank.json")).unwrap()).unwrap();
        assert_eq!(
            bank["concepts"][0]["misconceptions"],
            json!(["Already known", "New confusion"])
        );
        assert!(bank["concepts"][0]["created"].as_str().unwrap().len() == 20);
        assert!(bank["concepts"][0]["updated"].as_str().unwrap().len() == 20);
        assert!(bank["created"].as_str().unwrap().len() == 20);
        assert!(bank["updated"].as_str().unwrap().len() == 20);
        assert!(bank["concepts"][1].get("misconceptions").is_none());
    }
}
