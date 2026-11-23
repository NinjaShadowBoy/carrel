use super::types::{Attempt, Contest, ExamExport, Item, NewOpts, SubmitBody};
use crate::fsutil::FsError;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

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

    pub fn attempts_dir(&self) -> PathBuf {
        self.dir.join("attempts")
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
        let path = self.attempt_path(&a.id)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let dir = path
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        // Mirror Go's fsutil.Lock(dir): one mutex per directory, held for the
        // whole atomic write.
        let lock = dir_lock(&dir);
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());

        let bytes = serde_json::to_vec_pretty(a)?;
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = path.with_file_name(format!(
            "{}.{}.tmp",
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| format!("{}.json", a.id)),
            nanos
        ));
        // Unique temp name avoids concurrent clobbers; clean up on failure.
        if let Err(e) = fs::write(&tmp, &bytes) {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
        if let Err(e) = fs::rename(&tmp, &path) {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
        Ok(())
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
        self.save_attempt(&attempt)?;
        Ok(attempt)
    }

    pub fn start(&self, id: &str) -> Result<Attempt, FsError> {
        let mut a = self.load_attempt(id)?;
        if a.started.is_none() {
            a.started = Some(now_iso());
        }
        // idempotent status
        if a.status.is_empty() {
            a.status = "in_progress".to_owned();
        }
        self.save_attempt(&a)?;
        Ok(a)
    }

    pub fn submit(&self, id: &str, body: SubmitBody) -> Result<Attempt, FsError> {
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
        self.save_attempt(&a)?;
        Ok(a)
    }

    pub fn abandon(&self, id: &str) -> Result<(), FsError> {
        let a = self.load_attempt(id)?;
        if a.status == "in_progress" {
            let path = self.attempt_path(id)?;
            let _ = fs::remove_file(path);
        }
        Ok(())
    }

    pub fn contest(&self, id: &str, n: i64, note: &str) -> Result<Attempt, FsError> {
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
        self.save_attempt(&a)?;
        Ok(a)
    }

    pub fn grade_locally(&self, id: &str) -> Result<(Attempt, i64), FsError> {
        let mut a = self.load_attempt(id)?;
        if a.status == "in_progress" {
            return Err(FsError::Invalid("attempt not submitted yet".into()));
        }
        let graded = super::grading::grade_locally(&mut a, &now_iso())?;
        self.save_attempt(&a)?;
        Ok((a, graded))
    }

    pub fn export(&self) -> Result<ExamExport, FsError> {
        let progress = match fs::read(self.dir.join("progress.json")) {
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
        let mut added = 0;
        for attempt in &data.attempts {
            if self.attempt_path(&attempt.id)?.exists() {
                continue;
            }
            self.save_attempt(attempt)?;
            added += 1;
        }
        Ok(added)
    }

    pub fn summary_value(&self) -> Result<Value, FsError> {
        let attempts = self.load_attempts()?;
        Ok(super::summary::build_summary(&attempts))
    }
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

fn dir_lock(dir: &Path) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let map = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .entry(dir.to_path_buf())
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
