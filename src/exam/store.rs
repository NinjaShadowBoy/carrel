use super::types::{Attempt, Item, NewOpts, SubmitBody};
use crate::fsutil::FsError;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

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
        let bytes = serde_json::to_vec_pretty(a)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, &bytes)?;
        fs::rename(&tmp, &path)?;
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

fn now_iso() -> String {
    // simple RFC3339-ish
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{}", secs)
}
