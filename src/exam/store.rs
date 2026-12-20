use super::fsrs;
use super::summary::{ConceptState, HistoryEntry, Progress};
use super::types::{
    Attempt, AttemptStatus, Contest, ExamExport, GradingStatus, Item, NewOpts, PendingAttempt,
    PendingAuto, PendingItem, SubmitBody, SubmitItem,
};
use crate::fsutil::{self, FsError};
use crate::timeutil;
pub use crate::timeutil::now_iso;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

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
    pub bank_dir: PathBuf,
    pub course: String,
    pub primary: String,
}

impl Store {
    pub fn new(dir: PathBuf, course: String, primary: String) -> Self {
        Self {
            bank_dir: dir.clone(),
            dir,
            course,
            primary,
        }
    }

    pub fn bank_path(&self) -> PathBuf {
        self.bank_dir.join("bank.json")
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
            .bank_dir
            .parent()
            .and_then(Path::parent)
            .unwrap_or(&self.bank_dir);
        let mut out = Vec::new();
        for attempt in self.load_attempts()? {
            if attempt.status != AttemptStatus::Submitted {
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
                    exec: item.exec.clone(),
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
        self.save_scan_reader(aid, name, &mut std::io::Cursor::new(bytes))
    }

    /// Streaming variant of [`Self::save_scan`] that writes directly from a
    /// reader into an atomic temp file without reloading spilled uploads into RAM.
    pub fn save_scan_reader<R: std::io::Read>(
        &self,
        aid: &str,
        name: &str,
        reader: &mut R,
    ) -> Result<String, FsError> {
        if !valid_attempt_id(aid) || !fsutil::valid_name(name) {
            return Err(FsError::Invalid("bad scan name".into()));
        }
        fs::create_dir_all(&self.dir).map_err(|e| FsError::from_io(Some(&self.dir), e))?;
        let scans_dir = self.dir.join("scans").join(aid);
        fsutil::with_path_lock(&scans_dir, || {
            let extension = Path::new(name)
                .extension()
                .and_then(|part| part.to_str())
                .unwrap_or("");
            let stem = if extension.is_empty() {
                name.to_owned()
            } else {
                name[..name.len() - extension.len() - 1].to_owned()
            };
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
                candidate = if extension.is_empty() {
                    format!("{stem}-{suffix}")
                } else {
                    format!("{stem}-{suffix}.{extension}")
                };
                suffix += 1;
            };
            fsutil::write_atomic_from_reader(&path, reader)?;
            Ok(candidate)
        })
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
        let v: Value = serde_json::from_slice(fsutil::strip_bom(&bytes))?;
        Ok(v)
    }

    /// Append misconceptions to bank concepts by exact id, mirroring Go's
    /// `Store.AddMisconceptions`; returns how many entries were added.
    pub fn add_misconceptions(&self, entries: &[(String, String)]) -> Result<usize, FsError> {
        if entries.is_empty() {
            return Ok(0);
        }
        fsutil::with_path_lock(&self.bank_dir, || {
            let mut bank = self.load_bank()?;
            let now = now_iso();
            let mut added = 0;
            if let Some(concepts) = bank.get_mut("concepts").and_then(Value::as_array_mut) {
                for (concept_id, text) in entries {
                    let text = text.trim();
                    if text.is_empty() {
                        continue;
                    }
                    let folded = text.to_lowercase();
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
                                .is_some_and(|value| value.trim().to_lowercase() == folded)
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
            fsutil::write_atomic(&self.bank_path(), &bytes)?;
            Ok(added)
        })
    }

    pub fn attempt_path(&self, id: &str) -> Result<PathBuf, FsError> {
        if !valid_attempt_id(id) {
            return Err(FsError::Invalid("bad attempt id".into()));
        }
        Ok(self.attempts_dir().join(format!("{id}.json")))
    }

    pub fn list_scans(&self, aid: &str) -> Result<Vec<String>, FsError> {
        if !valid_attempt_id(aid) {
            return Err(FsError::Invalid("bad attempt id".into()));
        }
        let dir = self.dir.join("scans").join(aid);
        let mut files = Vec::new();
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|t| t.is_file()) {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if !name.starts_with('.') {
                        files.push(name);
                    }
                }
            }
        }
        files.sort();
        Ok(files)
    }

    pub fn scan_path(&self, aid: &str, file: &str) -> Result<PathBuf, FsError> {
        if !valid_attempt_id(aid) || !fsutil::valid_name(file) || file.starts_with('.') {
            return Err(FsError::Invalid("bad scan name".into()));
        }
        fsutil::safe_join(&self.dir, &format!("scans/{aid}/{file}"))
    }

    /// Save draft answers for an in-progress attempt without submitting.
    pub fn update_draft(&self, id: &str, body: SubmitBody) -> Result<Attempt, FsError> {
        self.with_attempts_lock(|| {
            let mut a = self.load_attempt(id)?;
            if a.status != AttemptStatus::InProgress {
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
            if !body.started.is_empty() && a.started.is_none() {
                a.started = Some(body.started.clone());
            }
            self.save_attempt_locked(&a)?;
            Ok(a)
        })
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
        let a: Attempt = serde_json::from_slice(fsutil::strip_bom(&bytes))?;
        Ok(a)
    }

    pub fn save_attempt(&self, a: &Attempt) -> Result<(), FsError> {
        self.with_attempts_lock(|| self.save_attempt_locked(a))
    }

    /// Hold the attempts-directory lock across a read-modify-write so no other request interleaves.
    pub(crate) fn with_attempts_lock<T>(&self, f: impl FnOnce() -> T) -> T {
        fsutil::with_path_lock(&self.attempts_dir(), f)
    }

    /// Caller holds the attempts-directory lock (so read-modify-write callers
    /// cannot be interleaved by another request).
    pub(crate) fn save_attempt_locked(&self, a: &Attempt) -> Result<(), FsError> {
        let path = self.attempt_path(&a.id)?;
        let bytes = serde_json::to_vec_pretty(a)?;
        fsutil::write_atomic(&path, &bytes)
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
            let a: Attempt = match serde_json::from_slice(fsutil::strip_bom(&bytes)) {
                Ok(attempt) => attempt,
                Err(err) => {
                    let backup = fsutil::backup_corrupt_file(&entry.path());
                    tracing::warn!(
                        path = %entry.path().display(),
                        backup = ?backup,
                        error = %err,
                        "corrupt exam attempt file backed up and skipped"
                    );
                    continue;
                }
            };
            out.push(a);
        }
        out.sort_by(|a, b| a.created.cmp(&b.created));
        Ok(out)
    }

    pub fn new_attempt(&self, opts: NewOpts) -> Result<Attempt, FsError> {
        self.with_attempts_lock(|| {
            let bank = self.load_bank()?;
            let progress = fsutil::read_json::<Value>(&self.progress_path())
                .ok()
                .flatten();
            let states = super::summary::states(progress.as_ref());
            let today = timeutil::today_date();
            let mut rng = Rng::from_os();
            self.new_attempt_at(opts, &bank, &states, &today, &mut rng)
        })
    }

    fn new_attempt_at(
        &self,
        opts: NewOpts,
        bank: &Value,
        states: &HashMap<String, ConceptState>,
        today: &str,
        rng: &mut Rng,
    ) -> Result<Attempt, FsError> {
        let all_concepts = bank
            .get("concepts")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if all_concepts.is_empty() {
            return Err(FsError::Invalid("the exam bank is empty".into()));
        }

        let kind = if opts.kind.is_empty() {
            "exam".to_owned()
        } else {
            opts.kind.clone()
        };
        let default_count = if kind == "sprint" { 5_i64 } else { 8_i64 };
        let count = if opts.count <= 0 {
            default_count
        } else {
            opts.count
        };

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

        let mut concepts: Vec<Value> = all_concepts
            .iter()
            .filter(|c| {
                let topic = c.get("topic").and_then(Value::as_str).unwrap_or("");
                topics_filter.is_empty() || topics_filter.contains(topic)
            })
            .cloned()
            .collect();

        if !opts.concepts.is_empty() && kind != "lesson" {
            let want: std::collections::HashSet<&str> =
                opts.concepts.iter().map(String::as_str).collect();
            concepts.retain(|c| {
                c.get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| want.contains(id))
            });
        }

        let closed_only = kind == "sprint" || opts.closed_only;
        if closed_only {
            concepts.retain(super::summary::has_pure_closed);
            if concepts.is_empty() {
                return Err(FsError::Invalid(
                    "no auto-gradable closed questions in the exam bank".into(),
                ));
            }
        }

        let mut relearn_src: Option<Attempt> = None;
        let chosen: Vec<Value> = match kind.as_str() {
            "relearn" => {
                if opts.from.trim().is_empty() {
                    return Err(FsError::Invalid(
                        "relearn needs from (the attempt id)".into(),
                    ));
                }
                let src = self.load_attempt(&opts.from)?;
                let weak: std::collections::HashSet<String> = src
                    .items
                    .iter()
                    .filter(|it| {
                        super::grading::item_done(it) && {
                            let pts = it.auto.as_ref().map_or(0.0, |a| a.pts)
                                + it.grading.as_ref().and_then(|g| g.pts).unwrap_or(0.0);
                            let ratio = if it.points == 0.0 {
                                0.0
                            } else {
                                pts / it.points
                            };
                            ratio < 0.8
                        }
                    })
                    .map(|it| it.concept.clone())
                    .collect();
                relearn_src = Some(src);
                let out: Vec<Value> = concepts
                    .into_iter()
                    .filter(|c| {
                        c.get("id")
                            .and_then(Value::as_str)
                            .is_some_and(|id| weak.contains(id))
                    })
                    .collect();
                if out.is_empty() {
                    return Err(FsError::Invalid(
                        "nothing to relearn: no graded item below 80% in that attempt".into(),
                    ));
                }
                out
            }
            "lesson" => {
                let mut seen = std::collections::HashSet::new();
                let mut out = Vec::new();
                for id in &opts.concepts {
                    if !seen.insert(id.as_str()) {
                        continue;
                    }
                    if let Some(c) = all_concepts
                        .iter()
                        .find(|c| c.get("id").and_then(Value::as_str) == Some(id.as_str()))
                        && (!closed_only || super::summary::has_pure_closed(c))
                    {
                        out.push(c.clone());
                    }
                }
                if out.is_empty() {
                    return Err(FsError::Invalid(
                        "none of the lesson's concepts are in the exam bank".into(),
                    ));
                }
                out
            }
            "exam" | "sprint" => {
                let mut shuffled = concepts;
                rng.shuffle(&mut shuffled);

                let mut due: Vec<(bool, String, Value)> = Vec::new();
                let mut fresh: Vec<(usize, f64, Value)> = Vec::new();
                let mut later: Vec<(i64, String, Value)> = Vec::new();
                let mut topic_rank: HashMap<String, usize> = HashMap::new();

                for c in shuffled {
                    let cid = c.get("id").and_then(Value::as_str).unwrap_or("");
                    match states.get(cid) {
                        None => {
                            let topic = c
                                .get("topic")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned();
                            let rank = topic_rank.entry(topic).or_insert(0);
                            let r = *rank;
                            *rank += 1;
                            fresh.push((r, rng.next_f64(), c));
                        }
                        Some(st) if !st.due.is_empty() && st.due.as_str() <= today => {
                            due.push((!st.confident_error, st.due.clone(), c));
                        }
                        Some(st) => {
                            later.push((st.box_index, st.due.clone(), c));
                        }
                    }
                }

                due.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
                fresh.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
                later.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

                let mut ordered: Vec<Value> = due
                    .into_iter()
                    .map(|(_, _, c)| c)
                    .chain(fresh.into_iter().map(|(_, _, c)| c))
                    .chain(later.into_iter().map(|(_, _, c)| c))
                    .collect();
                if ordered.is_empty() {
                    return Err(FsError::Invalid("no concepts available".into()));
                }
                if (count as usize) < ordered.len() {
                    ordered.truncate(count as usize);
                }
                ordered
            }
            other => {
                return Err(FsError::Invalid(format!("bad kind {other:?}")));
            }
        };

        let chosen = interleave(chosen);
        let mode = if opts.mode == "paper" {
            "paper".to_owned()
        } else {
            "screen".to_owned()
        };
        let lang = if ["fr", "en", "both"].contains(&opts.lang.as_str()) {
            opts.lang.clone()
        } else if self.primary.is_empty() {
            "en".to_owned()
        } else {
            self.primary.clone()
        };

        let mut prev_options: HashMap<String, Value> = HashMap::new();
        for past in self.load_attempts().unwrap_or_default() {
            for item in past.items {
                if !item.variant.is_empty()
                    && let Some(opts) = item.q.get("options").filter(|o| o.is_array())
                {
                    prev_options.insert(item.variant, opts.clone());
                }
            }
        }

        let mut used_formats: HashMap<String, usize> = HashMap::new();
        let mut items: Vec<Item> = Vec::new();
        let mut total_min = 0.0_f64;
        for c in &chosen {
            let mut variants: Vec<Value> = c
                .get("variants")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if closed_only {
                variants.retain(super::summary::is_pure_closed);
            }
            if variants.is_empty() {
                continue;
            }
            let cid = c.get("id").and_then(Value::as_str).unwrap_or("");
            let base_state = states.get(cid);
            let relearn_state = if let Some(src) = &relearn_src {
                let failed_variant = src
                    .items
                    .iter()
                    .find(|it| it.concept == cid)
                    .map(|it| it.variant.clone())
                    .unwrap_or_default();
                let mut cloned = base_state.cloned().unwrap_or_default();
                if !failed_variant.is_empty() {
                    cloned.history.push(HistoryEntry {
                        variant: failed_variant,
                        r: 0.0,
                        ..HistoryEntry::default()
                    });
                }
                Some(cloned)
            } else {
                None
            };
            let st_ref = relearn_state.as_ref().or(base_state);
            let Some(mut v) = pick_variant(&variants, st_ref, &used_formats, rng) else {
                continue;
            };
            let vid = v.get("id").and_then(Value::as_str).unwrap_or("").to_owned();
            shuffle_variant_options(&mut v, prev_options.get(&vid), rng);
            let fmt = v
                .get("format")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            *used_formats.entry(fmt).or_insert(0) += 1;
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
                n: (items.len() + 1) as i64,
                concept: cid.to_owned(),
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
                exec: None,
                grading: None,
                contest: None,
            });
        }

        let minutes = if opts.minutes > 0.0 {
            opts.minutes as i64
        } else if kind == "sprint" {
            5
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
            status: AttemptStatus::InProgress,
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
        self.with_attempts_lock(|| {
            let mut a = self.load_attempt(id)?;
            if a.status != AttemptStatus::InProgress {
                return Err(FsError::Invalid("attempt already submitted".into()));
            }
            if a.started.is_none() {
                a.started = Some(now_iso());
            }
            self.save_attempt_locked(&a)?;
            Ok(a)
        })
    }

    pub fn submit(&self, id: &str, body: SubmitBody) -> Result<Attempt, FsError> {
        self.with_attempts_lock(|| {
            let mut a = self.load_attempt(id)?;
            if a.status != AttemptStatus::InProgress {
                return Err(FsError::Invalid("attempt already submitted".into()));
            }
            let mut answers = std::collections::BTreeMap::new();
            for x in &body.items {
                answers.insert(x.n, x.answer.clone());
            }
            let is_paper = a.mode == "paper";
            for it in &mut a.items {
                if let Some(ans) = answers.get(&it.n) {
                    it.answer = ans.clone();
                }
                if is_paper {
                    it.auto = None;
                } else {
                    super::grading::auto_grade_item(it);
                }
                if super::grading::needs_rubric(it) {
                    it.grading = Some(super::types::Grading {
                        status: GradingStatus::Pending,
                        ..super::types::Grading::default()
                    });
                }
            }
            let now = now_iso();
            a.finished = Some(now);
            if !body.started.is_empty() {
                a.started = Some(body.started.clone());
            }
            if is_paper {
                a.needs_transcription = true;
            }
            a.status = AttemptStatus::Submitted;
            super::grading::finalize(&mut a);
            self.save_attempt_locked(&a)?;
            self.recompute()?;
            Ok(a)
        })
    }

    /// Persist post-submit sandbox test results without holding any lock across
    /// container execution. Updates `item.exec` / `item.auto`, finalizes, and
    /// recomputes progress.
    pub fn apply_exec_results(
        &self,
        id: &str,
        results: Vec<(i64, crate::sandbox::ExecResult)>,
    ) -> Result<Attempt, FsError> {
        self.with_attempts_lock(|| {
            let mut a = self.load_attempt(id)?;
            if a.status == AttemptStatus::InProgress {
                return Err(FsError::Invalid("attempt not submitted yet".into()));
            }
            for (n, exec) in results {
                if let Some(it) = a.items.iter_mut().find(|it| it.n == n) {
                    super::grading::apply_exec_result(it, exec);
                }
            }
            super::grading::finalize(&mut a);
            self.save_attempt_locked(&a)?;
            self.recompute()?;
            Ok(a)
        })
    }

    pub fn abandon(&self, id: &str) -> Result<(), FsError> {
        self.with_attempts_lock(|| {
            let a = self.load_attempt(id)?;
            if a.status == AttemptStatus::InProgress {
                let path = self.attempt_path(id)?;
                let _ = fsutil::remove_if_exists(&path);
                let scans_dir = self.dir.join("scans").join(id);
                if scans_dir.is_dir() {
                    let _ = fsutil::remove_dir_all_retry(&scans_dir);
                }
            }
            Ok(())
        })
    }

    pub fn contest(&self, id: &str, n: i64, note: &str) -> Result<Attempt, FsError> {
        self.with_attempts_lock(|| {
            let mut a = self.load_attempt(id)?;
            if a.status == AttemptStatus::InProgress {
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
            a.status = AttemptStatus::Submitted;
            self.save_attempt_locked(&a)?;
            Ok(a)
        })
    }

    pub fn grade_locally(&self, id: &str) -> Result<(Attempt, i64), FsError> {
        self.with_attempts_lock(|| {
            let mut a = self.load_attempt(id)?;
            if a.status == AttemptStatus::InProgress {
                return Err(FsError::Invalid("attempt not submitted yet".into()));
            }
            let graded = super::grading::grade_locally(&mut a, &now_iso());
            // A provider error must not discard closed credit already earned.
            self.save_attempt_locked(&a)?;
            self.recompute()?;
            Ok((a, graded?))
        })
    }

    pub fn pending_for(&self, id: &str) -> Result<Option<PendingAttempt>, FsError> {
        Ok(self.pending()?.into_iter().find(|pa| pa.attempt == id))
    }

    pub fn mark_grading_error(&self, id: &str, msg: &str) -> Result<Attempt, FsError> {
        self.with_attempts_lock(|| {
            let mut a = self.load_attempt(id)?;
            if a.status == AttemptStatus::InProgress {
                return Err(FsError::Invalid("attempt not submitted yet".into()));
            }
            for it in &mut a.items {
                if super::grading::needs_grade(it) && super::grading::needs_rubric(it) {
                    it.grading = Some(super::types::Grading {
                        status: GradingStatus::Error,
                        error: Some(msg.to_owned()),
                        ..super::types::Grading::default()
                    });
                }
            }
            super::grading::finalize(&mut a);
            self.save_attempt_locked(&a)?;
            Ok(a)
        })
    }

    pub fn export(&self) -> Result<ExamExport, FsError> {
        let progress = fsutil::read_json::<Value>(&self.progress_path())
            .ok()
            .flatten()
            .unwrap_or(Value::Null);
        // Exclude in-progress attempts: their items still carry rubric/key/
        // model_answer, and exporting them would leak answers mid-exam
        // (AGENTS.md rule 6). Learners can export after submitting.
        let attempts = self
            .load_attempts()?
            .into_iter()
            .filter(|a| a.status != AttemptStatus::InProgress)
            .collect();
        Ok(ExamExport {
            course: self.course.clone(),
            exported: now_iso(),
            progress,
            attempts,
        })
    }

    pub fn import(&self, data: &ExamExport) -> Result<i64, FsError> {
        self.with_attempts_lock(|| {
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
        })
    }

    /// Read optional `exam_date` (YYYY-MM-DD) from the course's `study/course.json`.
    fn course_exam_day(&self) -> Option<i64> {
        let course_json = self.bank_dir.parent()?.join("course.json");
        let meta = fsutil::read_json::<Value>(&course_json).ok()??;
        let date = meta.get("exam_date").and_then(Value::as_str)?;
        parse_day(date)
    }

    /// Rebuild progress.json from completed attempts using FSRS-5 scheduling.
    pub fn recompute(&self) -> Result<Value, FsError> {
        let exam_day = self.course_exam_day();
        let mut concepts: HashMap<String, ConceptState> = HashMap::new();
        let mut last_days: HashMap<String, i64> = HashMap::new();
        for attempt in self.load_attempts()? {
            if attempt.status == AttemptStatus::InProgress {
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
                let conf_num = fsrs::parse_confidence(&confidence);
                let time_ms = item.answer.get("time_ms").cloned().unwrap_or(Value::Null);
                let elapsed_days = last_days
                    .get(&item.concept)
                    .map_or(0.0, |prev| (day - prev).max(0) as f64);
                let rating = fsrs::rating_from_exam(ratio, conf_num);
                let result = fsrs::review(
                    state.stability,
                    state.difficulty,
                    state.reps,
                    elapsed_days,
                    rating,
                    day,
                    exam_day,
                );
                state.stability = result.stability;
                state.difficulty = result.difficulty;
                state.reps = result.reps;
                state.box_index = result.box_index;
                if ratio >= 0.8 {
                    state.confident_error = false;
                } else if ratio < 0.5 {
                    state.lapses += 1;
                    if conf_num >= 3 {
                        state.confident_error = true;
                    }
                }
                last_days.insert(item.concept.clone(), day);
                state.due = format_day(day + result.interval);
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
        fsutil::with_path_lock(&self.dir, || fsutil::write_atomic(&path, &bytes))?;
        Ok(json!({
            "course": progress.course,
            "updated": progress.updated,
            "concepts": progress.concepts,
        }))
    }

    pub fn summary_value(&self, lessons: &HashMap<String, Vec<String>>) -> Result<Value, FsError> {
        let bank = self.load_bank()?;
        let progress = fsutil::read_json::<Value>(&self.progress_path())
            .ok()
            .flatten();
        let attempts = self.load_attempts()?;
        let today = timeutil::today_date();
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

fn parse_day(value: &str) -> Option<i64> {
    value
        .get(..10)
        .and_then(timeutil::parse_date)
        .map(timeutil::days_from_date)
}

fn format_day(days: i64) -> String {
    timeutil::date_from_days(days)
        .map(timeutil::format_date)
        .unwrap_or_default()
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

struct Rng(u64);

impl Rng {
    fn from_os() -> Self {
        let mut buf = [0_u8; 8];
        if getrandom::fill(&mut buf).is_ok() {
            let seed = u64::from_le_bytes(buf);
            if seed != 0 {
                return Self(seed);
            }
        }
        Self::from_clock()
    }

    fn from_clock() -> Self {
        use std::time::{SystemTime, UNIX_EPOCH};
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9e37_79b9_7f4a_7c15);
        Self(seed.max(1))
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x.max(1);
        x
    }

    fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / ((1_u64 << 53) as f64))
    }

    fn next_usize(&mut self, upper: usize) -> usize {
        if upper <= 1 {
            return 0;
        }
        let n = upper as u64;
        let threshold = n.wrapping_neg() % n;
        loop {
            let product = u128::from(self.next_u64()) * u128::from(n);
            if (product as u64) >= threshold {
                return (product >> 64) as usize;
            }
        }
    }

    fn shuffle<T>(&mut self, slice: &mut [T]) {
        for i in (1..slice.len()).rev() {
            let j = self.next_usize(i + 1);
            slice.swap(i, j);
        }
    }
}

/// Randomly permute options on `mcq`, `pick_false`, `multi`, and `justify_options`
/// items and remap `key` so correctness is tied to the option element/subset rather
/// than its bank letter. Avoids repeating the bank order and (when available) the
/// previous attempt's option order for the same variant.
fn shuffle_variant_options(v: &mut Value, prev_options: Option<&Value>, rng: &mut Rng) {
    let Some(obj) = v.as_object_mut() else {
        return;
    };
    let fmt = obj
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if !matches!(
        fmt.as_str(),
        "mcq" | "pick_false" | "multi" | "justify_options"
    ) {
        return;
    }
    let Some(old_opts) = obj.get("options").and_then(Value::as_array).cloned() else {
        return;
    };
    let n = old_opts.len();
    if n < 2 {
        return;
    }
    // Skip if every option value is identical (no distinct permutation exists).
    if old_opts.iter().all(|o| o == &old_opts[0]) {
        return;
    }

    // Validate `key` before mutating anything so malformed items stay untouched.
    let key_val = obj.get("key").cloned();
    match fmt.as_str() {
        "mcq" | "pick_false" => {
            let Some(idx) = key_val
                .as_ref()
                .and_then(Value::as_u64)
                .and_then(|u| usize::try_from(u).ok())
            else {
                return;
            };
            if idx >= n {
                return;
            }
        }
        "multi" => {
            let Some(keys) = key_val.as_ref().and_then(Value::as_array) else {
                return;
            };
            if !keys.iter().all(|k| {
                k.as_u64()
                    .and_then(|u| usize::try_from(u).ok())
                    .is_some_and(|i| i < n)
            }) {
                return;
            }
        }
        "justify_options" => {
            let Some(keys) = key_val.as_ref().and_then(Value::as_array) else {
                return;
            };
            if keys.len() != n || !keys.iter().all(Value::is_boolean) {
                return;
            }
        }
        _ => return,
    }

    let apply_perm = |perm: &[usize]| -> Vec<Value> {
        perm.iter()
            .map(|&old_idx| old_opts[old_idx].clone())
            .collect()
    };
    let prev_slice = prev_options.and_then(Value::as_array);
    let matches_prev = |candidate: &[Value]| prev_slice.is_some_and(|p| p.as_slice() == candidate);
    let matches_bank = |candidate: &[Value]| candidate == old_opts.as_slice();

    let mut perm: Vec<usize> = (0..n).collect();
    let mut chosen: Option<Vec<usize>> = None;
    for _ in 0..16 {
        rng.shuffle(&mut perm);
        let cand = apply_perm(&perm);
        if !matches_prev(&cand) && !matches_bank(&cand) {
            chosen = Some(perm.clone());
            break;
        }
    }
    let perm = chosen.unwrap_or_else(|| {
        // Fallback (e.g. n == 2 where only 2 permutations exist): prioritize
        // differing from the previous attempt's order, otherwise bank order.
        let base: Vec<usize> = (0..n).collect();
        for shift in 1..n {
            let mut p = base.clone();
            p.rotate_left(shift);
            let cand = apply_perm(&p);
            if !matches_prev(&cand) && (n == 2 || !matches_bank(&cand)) {
                return p;
            }
        }
        for shift in 1..n {
            let mut p = base.clone();
            p.rotate_left(shift);
            let cand = apply_perm(&p);
            if !matches_prev(&cand) {
                return p;
            }
        }
        let mut p = base;
        p.rotate_left(1);
        p
    });

    let new_opts = apply_perm(&perm);
    let mut old_to_new = vec![0_usize; n];
    for (new_idx, &old_idx) in perm.iter().enumerate() {
        old_to_new[old_idx] = new_idx;
    }

    let new_key = match fmt.as_str() {
        "mcq" | "pick_false" => {
            let old_idx = key_val.as_ref().and_then(Value::as_u64).unwrap_or(0) as usize;
            Value::from(old_to_new[old_idx])
        }
        "multi" => {
            let mut mapped: Vec<usize> = key_val
                .as_ref()
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|k| k.as_u64().map(|u| old_to_new[u as usize]))
                        .collect()
                })
                .unwrap_or_default();
            mapped.sort_unstable();
            mapped.dedup();
            Value::Array(mapped.into_iter().map(Value::from).collect())
        }
        "justify_options" => {
            let old_keys = key_val
                .as_ref()
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            Value::Array(
                perm.iter()
                    .map(|&old_idx| old_keys[old_idx].clone())
                    .collect(),
            )
        }
        _ => return,
    };

    obj.insert("options".to_owned(), Value::Array(new_opts));
    obj.insert("key".to_owned(), new_key);
}

fn interleave(chosen: Vec<Value>) -> Vec<Value> {
    let mut order: Vec<String> = Vec::new();
    let mut buckets: HashMap<String, std::collections::VecDeque<Value>> = HashMap::new();
    for c in chosen {
        let topic = c
            .get("topic")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        if !buckets.contains_key(&topic) {
            order.push(topic.clone());
        }
        buckets.entry(topic).or_default().push_back(c);
    }
    let mut out = Vec::new();
    loop {
        let mut progressed = false;
        for t in &order {
            if let Some(item) = buckets.get_mut(t).and_then(|q| q.pop_front()) {
                out.push(item);
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }
    out
}

fn pick_variant(
    variants: &[Value],
    state: Option<&ConceptState>,
    used_formats: &HashMap<String, usize>,
    rng: &mut Rng,
) -> Option<Value> {
    let (hist, box_idx) = match state {
        Some(st) => (st.history.as_slice(), st.box_index),
        None => (&[][..], 0_i64),
    };
    let last = hist.last();
    let target = (1 + box_idx / 2) as f64;
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for h in hist {
        *seen.entry(h.variant.as_str()).or_insert(0) += 1;
    }
    let mut best: Option<&Value> = None;
    let mut best_cost = f64::INFINITY;
    for v in variants {
        let vid = v.get("id").and_then(Value::as_str).unwrap_or("");
        let fmt = v.get("format").and_then(Value::as_str).unwrap_or("");
        let level = v
            .get("level")
            .and_then(Value::as_f64)
            .filter(|l| *l > 0.0)
            .unwrap_or(1.0);
        let mut cost = 10.0 * (level - target).abs()
            + 5.0 * seen.get(vid).copied().unwrap_or(0) as f64
            + 3.0 * used_formats.get(fmt).copied().unwrap_or(0) as f64;
        if let Some(last_entry) = last {
            if !vid.is_empty() && vid == last_entry.variant {
                cost += 100.0;
            }
            if last_entry.r < 0.8 && !fmt.is_empty() && fmt == last_entry.format {
                cost += 50.0;
            }
        }
        cost += rng.next_f64();
        if cost < best_cost {
            best_cost = cost;
            best = Some(v);
        }
    }
    best.cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};
    use std::thread;

    fn to_epoch(s: &str) -> i64 {
        timeutil::parse_rfc3339_secs(s).unwrap()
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

    #[test]
    fn load_attempts_backs_up_corrupt_file_and_abandon_removes_scans() {
        let dir = tempfile::tempdir().unwrap();
        let exam = dir.path().join("exam");
        let attempts = exam.join("attempts");
        std::fs::create_dir_all(&attempts).unwrap();
        std::fs::write(
            exam.join("bank.json"),
            r#"{"course":"C","version":1,"topics":[{"id":"t1"}],"concepts":[{"id":"c1","topic":"t1","title":"C1","questions":[{"id":"q1","type":"mcq","prompt":{"en":"P"},"options":["a","b"],"key":"a"}]}]}"#,
        )
        .unwrap();

        let store = Store::new(exam.clone(), "C".to_owned(), "en".to_owned());
        let attempt = store
            .new_attempt(NewOpts {
                count: 1,
                mode: "paper".to_owned(),
                ..NewOpts::default()
            })
            .unwrap();
        let scan_dir = exam.join("scans").join(&attempt.id);
        std::fs::create_dir_all(&scan_dir).unwrap();
        std::fs::write(scan_dir.join("page1.png"), b"png").unwrap();

        // Corrupt sibling attempt file must be backed up and skipped.
        let corrupt = attempts.join("bad.json");
        std::fs::write(&corrupt, b"{broken").unwrap();
        let loaded = store.load_attempts().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, attempt.id);
        let backups: Vec<_> = std::fs::read_dir(attempts.join(".carrel-backups"))
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            backups
                .iter()
                .any(|name| name.starts_with("bad.json.corrupt-") && name.ends_with(".bak")),
            "expected corrupt backup in {backups:?}"
        );

        store.abandon(&attempt.id).unwrap();
        assert!(!scan_dir.exists());
    }

    #[test]
    fn attempt_status_allowlist_strips_secrets_and_guards_transitions() {
        use super::super::grade::{GradeOutput, apply_grades};
        use super::super::types::public_attempt;

        // Serde round-trips & invalid status rejection.
        for (variant, wire) in [
            (AttemptStatus::InProgress, "\"in_progress\""),
            (AttemptStatus::Submitted, "\"submitted\""),
            (AttemptStatus::Graded, "\"graded\""),
        ] {
            assert_eq!(serde_json::to_string(&variant).unwrap(), wire);
            assert_eq!(
                serde_json::from_str::<AttemptStatus>(wire).unwrap(),
                variant
            );
        }
        assert!(serde_json::from_str::<AttemptStatus>("\"unknown\"").is_err());
        assert!(serde_json::from_str::<AttemptStatus>("\"\"").is_err());

        for (variant, wire) in [
            (GradingStatus::Pending, "\"pending\""),
            (GradingStatus::Graded, "\"graded\""),
            (GradingStatus::Error, "\"error\""),
        ] {
            assert_eq!(serde_json::to_string(&variant).unwrap(), wire);
            assert_eq!(
                serde_json::from_str::<GradingStatus>(wire).unwrap(),
                variant
            );
        }
        assert!(serde_json::from_str::<GradingStatus>("\"bogus\"").is_err());

        // Import rejects unknown attempt statuses cleanly at deserialization.
        let bad_export = r#"{"course":"C","attempts":[{"id":"att-bad","status":"mystery"}]}"#;
        assert!(serde_json::from_str::<ExamExport>(bad_export).is_err());

        let dir = tempfile::tempdir().unwrap();
        let exam = dir.path().join("exam");
        std::fs::create_dir_all(exam.join("attempts")).unwrap();
        std::fs::write(
            exam.join("bank.json"),
            r#"{"course":"C","version":1,"topics":[{"id":"t1"}],"concepts":[{"id":"c1","topic":"t1","title":"C1","sources":["s1"],"variants":[{"id":"c1.a","format":"open","key":"secret","rubric":[{"id":"r1","pts":2}],"model_answer":"ans","explanation":"exp","solution_diagram":"diag"}]}]}"#,
        )
        .unwrap();
        let store = Store::new(exam, "C".to_owned(), "en".to_owned());
        let attempt = store.new_attempt(NewOpts::default()).unwrap();

        // Allowlist: InProgress strips all secret fields and sources.
        let redacted = public_attempt(&attempt);
        let q = &redacted["items"][0]["q"];
        for field in super::super::types::SECRET_FIELDS {
            assert!(q.get(*field).is_none(), "secret {field} leaked");
        }
        assert_eq!(redacted["items"][0]["sources"], json!([]));

        // Reject InProgress in apply_grades and mark_grading_error.
        assert!(apply_grades(&store, &attempt.id, &GradeOutput::default()).is_err());
        assert!(store.mark_grading_error(&attempt.id, "boom").is_err());

        // start() succeeds on InProgress, then rejects Submitted and Graded.
        store.start(&attempt.id).unwrap();
        let submitted = store
            .submit(
                &attempt.id,
                SubmitBody {
                    items: vec![],
                    started: String::new(),
                },
            )
            .unwrap();
        assert_eq!(submitted.status, AttemptStatus::Submitted);
        assert!(store.start(&attempt.id).is_err());

        // Submitted exposes secrets via allowlist.
        let shown = public_attempt(&submitted);
        assert_eq!(shown["items"][0]["q"]["key"], "secret");

        // Mark graded and confirm start() rejects Graded too.
        let mut graded = submitted;
        graded.status = AttemptStatus::Graded;
        store.save_attempt(&graded).unwrap();
        assert!(store.start(&graded.id).is_err());
        assert_eq!(public_attempt(&graded)["items"][0]["q"]["key"], "secret");
    }

    #[test]
    fn code_write_strips_tests_and_matcher_and_sets_has_text() {
        use super::super::types::{Question, SECRET_FIELDS, public_attempt};

        let raw = json!({
            "id": "c1.code",
            "format": "code_write",
            "prompt": "Write add(a, b)",
            "language": "python",
            "filename": "add.py",
            "starter_code": "def add(a, b):\n    pass\n",
            "env": "python3",
            "sample_tests": ["assert add(1, 2) == 3"],
            "tests": ["assert add(-1, 5) == 4"],
            "oracle": "def add(a, b):\n    return a + b\n",
            "matcher": {"kind": "exact_output", "expected": "4", "trim": true, "ignore_case": false},
            "choice_points": 2
        });
        let q: Question = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(q.format, "code_write");
        assert_eq!(q.language.as_deref(), Some("python"));
        assert_eq!(q.filename.as_deref(), Some("add.py"));
        assert!(q.matcher.is_some());
        assert!(q.oracle.is_some());
        assert!(SECRET_FIELDS.contains(&"tests"));
        assert!(SECRET_FIELDS.contains(&"oracle"));
        assert!(SECRET_FIELDS.contains(&"matcher"));

        let attempt = Attempt {
            id: "att-1".to_owned(),
            course: "C".to_owned(),
            status: AttemptStatus::InProgress,
            items: vec![Item {
                n: 1,
                points: 2.0,
                q: raw,
                ..Item::default()
            }],
            ..Attempt::default()
        };
        let pub_view = public_attempt(&attempt);
        let pub_q = &pub_view["items"][0]["q"];
        assert!(pub_q.get("tests").is_none(), "tests must be stripped");
        assert!(pub_q.get("oracle").is_none(), "oracle must be stripped");
        assert!(pub_q.get("matcher").is_none(), "matcher must be stripped");
        assert_eq!(
            pub_q["has_text"], true,
            "rubric-free code_write must still render code editor"
        );
        assert_eq!(pub_q["language"], "python");
        assert_eq!(pub_q["sample_tests"], json!(["assert add(1, 2) == 3"]));
    }

    #[test]
    fn recompute_uses_fsrs5_and_caps_due_before_exam_date() {
        let dir = tempfile::tempdir().unwrap();
        let study = dir.path().join("study");
        let exam = study.join("exam");
        std::fs::create_dir_all(exam.join("attempts")).unwrap();
        // Set exam_date 5 days after the review date so Easy (S0 ~ 15.69d) gets capped.
        std::fs::write(
            study.join("course.json"),
            r#"{"id":"C","primary_language":"en","exam_date":"2026-05-06"}"#,
        )
        .unwrap();
        std::fs::write(
            exam.join("attempts").join("a1.json"),
            r#"{
                "id":"a1","course":"C","mode":"screen","kind":"exam","status":"graded",
                "created":"2026-05-01T10:00:00Z","finished":"2026-05-01T10:05:00Z",
                "limit_min":5,"bank_version":1,
                "items":[{"n":1,"concept":"c1","concept_title":"C1","topic":"m1",
                    "variant":"c1.a","points":2.0,"sources":[],
                    "q":{"format":"mcq","choice_points":2},"answer":{"confidence":"sure"},
                    "auto":{"pts":2.0,"max":2.0}}]
            }"#,
        )
        .unwrap();

        let store = Store::new(exam, "C".to_owned(), "en".to_owned());
        let progress = store.recompute().unwrap();
        let c1 = &progress["concepts"]["c1"];
        assert_eq!(c1["reps"], 1);
        assert!(c1["stability"].as_f64().unwrap() > 10.0);
        assert!(c1["difficulty"].as_f64().unwrap() >= 1.0);
        assert!(c1["difficulty"].as_f64().unwrap() <= 10.0);
        assert_eq!(c1["box"], 3);
        // Capped to 2026-05-05 (1 day before exam_date 2026-05-06), not 2026-05-17.
        assert_eq!(c1["due"], "2026-05-05");
    }

    #[test]
    fn legacy_progress_without_fsrs_fields_migrates_from_box() {
        let bank = json!({
            "topics": [{"id": "m1", "title": "M1"}],
            "concepts": [{
                "id": "c1", "topic": "m1", "title": "C1",
                "variants": [{"id": "c1.a", "format": "short", "choice_points": 2,
                    "matcher": {"kind": "numeric_tol", "expected": 5.0}}]
            }]
        });
        let legacy_progress = json!({
            "course": "C",
            "concepts": {
                "c1": {"box": 3, "lapses": 1, "seen": 4, "confident_error": false, "due": "2026-06-01"}
            }
        });
        let summary = super::super::summary::build_summary(
            "C",
            &bank,
            Some(&legacy_progress),
            &[],
            &HashMap::new(),
            "2026-05-01",
        );
        let val = serde_json::to_value(summary).unwrap();
        assert_eq!(val["closed_concepts"], 1);
        assert_eq!(val["concepts"][0]["box"], 3);
        // Also ensure ConceptState deserializes legacy JSON and fills stability/difficulty.
        let parsed: ConceptState = serde_json::from_value(json!({"box": 3, "seen": 4})).unwrap();
        assert_eq!(parsed.box_index, 3);
        assert_eq!(parsed.stability, 0.0);
        assert_eq!(parsed.reps, 0);
    }

    #[test]
    fn sprint_prioritizes_overdue_and_confident_errors_over_future_concepts() {
        let dir = tempfile::tempdir().unwrap();
        let exam = dir.path().join("exam");
        std::fs::create_dir_all(exam.join("attempts")).unwrap();
        let bank = json!({
            "course": "K8S",
            "version": 1,
            "topics": [{"id": "t1", "title": "T1"}, {"id": "t2", "title": "T2"}],
            "concepts": [
                {"id": "future-1", "topic": "t1", "title": "F1", "variants": [{"id": "f1.a", "format": "mcq", "key": 0, "choice_points": 1}]},
                {"id": "future-2", "topic": "t1", "title": "F2", "variants": [{"id": "f2.a", "format": "mcq", "key": 0, "choice_points": 1}]},
                {"id": "open-due", "topic": "t1", "title": "Open", "variants": [{"id": "o.a", "format": "short", "rubric": [{"id": "r1", "pts": 2}]}]},
                {"id": "due-old", "topic": "t1", "title": "DueOld", "variants": [
                    {"id": "do.a", "format": "mcq", "key": 0, "choice_points": 1},
                    {"id": "do.b", "format": "multi", "key": [0], "choice_points": 2}
                ]},
                {"id": "due-ce", "topic": "t2", "title": "DueCE", "variants": [{"id": "dc.a", "format": "mcq", "key": 0, "choice_points": 1}]},
                {"id": "brand-new", "topic": "t2", "title": "New", "variants": [{"id": "bn.a", "format": "mcq", "key": 0, "choice_points": 1}]}
            ]
        });
        let progress = json!({
            "course": "K8S",
            "concepts": {
                "future-1": {"box": 5, "due": "2027-04-26", "seen": 4, "stability": 120.0},
                "future-2": {"box": 2, "due": "2026-12-26", "seen": 3, "stability": 6.0},
                "open-due": {"box": 0, "due": "2026-11-01", "seen": 1, "stability": 0.4},
                "due-old": {
                    "box": 1, "due": "2026-11-17", "seen": 2, "stability": 2.0,
                    "history": [{"date": "2026-11-15", "variant": "do.a", "format": "mcq", "r": 0.0}]
                },
                "due-ce": {"box": 0, "due": "2026-12-01", "seen": 1, "confident_error": true, "stability": 0.4}
            }
        });
        let states = super::super::summary::states(Some(&progress));
        let store = Store::new(exam, "K8S".to_owned(), "en".to_owned());
        let mut rng = Rng(42);
        let attempt = store
            .new_attempt_at(
                NewOpts {
                    kind: "sprint".into(),
                    count: 3,
                    ..NewOpts::default()
                },
                &bank,
                &states,
                "2026-12-19",
                &mut rng,
            )
            .unwrap();

        let ids: Vec<&str> = attempt.items.iter().map(|it| it.concept.as_str()).collect();
        assert_eq!(attempt.limit_min, 5);
        assert!(
            ids.contains(&"due-ce"),
            "expected confident error due-ce in {ids:?}"
        );
        assert!(
            ids.contains(&"due-old"),
            "expected overdue due-old in {ids:?}"
        );
        assert!(
            ids.contains(&"brand-new"),
            "expected new concept in {ids:?}"
        );
        assert!(
            !ids.contains(&"future-1"),
            "must not repeat future concept: {ids:?}"
        );
        assert!(
            !ids.contains(&"open-due"),
            "sprint must skip open-only concept: {ids:?}"
        );

        // Variant rotation: due-old saw do.a last with r=0.0, so sprint must pick do.b (multi).
        let due_old_item = attempt
            .items
            .iter()
            .find(|it| it.concept == "due-old")
            .unwrap();
        assert_eq!(due_old_item.variant, "do.b");
    }

    #[test]
    fn shuffle_variant_options_remaps_keys_and_avoids_repeat_order() {
        let mut rng = Rng(7);

        // mcq: key element stays attached to the same option text
        let mut mcq = json!({
            "format": "mcq",
            "options": ["alpha", "beta", "gamma", "delta"],
            "key": 2
        });
        let bank_opts = mcq["options"].clone();
        shuffle_variant_options(&mut mcq, None, &mut rng);
        assert_ne!(mcq["options"], bank_opts);
        let k = mcq["key"].as_u64().unwrap() as usize;
        assert_eq!(mcq["options"][k], "gamma");

        // Second draw avoids previous attempt's option order too.
        let prev_opts = mcq["options"].clone();
        shuffle_variant_options(&mut mcq, Some(&prev_opts), &mut rng);
        assert_ne!(mcq["options"], prev_opts);
        let k2 = mcq["key"].as_u64().unwrap() as usize;
        assert_eq!(mcq["options"][k2], "gamma");

        // multi: key subset stays attached to the exact same subset of texts, sorted ascending
        let mut multi = json!({
            "format": "multi",
            "options": ["a", "b", "c", "d"],
            "key": [0, 3]
        });
        let multi_bank = multi["options"].clone();
        shuffle_variant_options(&mut multi, None, &mut rng);
        assert_ne!(multi["options"], multi_bank);
        let mut chosen_texts: Vec<&str> = multi["key"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| {
                multi["options"][i.as_u64().unwrap() as usize]
                    .as_str()
                    .unwrap()
            })
            .collect();
        chosen_texts.sort();
        assert_eq!(chosen_texts, vec!["a", "d"]);
        let key_indices: Vec<u64> = multi["key"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect();
        assert!(key_indices.windows(2).all(|w| w[0] < w[1]));

        // justify_options: boolean key stays aligned with each statement
        let mut tf = json!({
            "format": "justify_options",
            "options": ["true-1", "false-1", "true-2"],
            "key": [true, false, true]
        });
        shuffle_variant_options(&mut tf, None, &mut rng);
        for (opt, key_b) in tf["options"]
            .as_array()
            .unwrap()
            .iter()
            .zip(tf["key"].as_array().unwrap().iter())
        {
            assert_eq!(
                opt.as_str().unwrap().starts_with("true"),
                key_b.as_bool().unwrap()
            );
        }

        // 2-option mcq alternates away from previous order
        let mut two = json!({"format": "mcq", "options": ["x", "y"], "key": 0});
        shuffle_variant_options(&mut two, None, &mut rng);
        assert_eq!(two["options"], json!(["y", "x"]));
        assert_eq!(two["key"], 1);
        let two_prev = two["options"].clone();
        shuffle_variant_options(&mut two, Some(&two_prev), &mut rng);
        assert_eq!(two["options"], json!(["x", "y"]));
        assert_eq!(two["key"], 0);

        // malformed out-of-bounds key left untouched
        let mut bad = json!({"format": "mcq", "options": ["x", "y"], "key": 5});
        shuffle_variant_options(&mut bad, None, &mut rng);
        assert_eq!(bad["options"], json!(["x", "y"]));
        assert_eq!(bad["key"], 5);
    }

    #[test]
    fn relearn_selects_only_weak_concepts_and_avoids_failed_variant() {
        let dir = tempfile::tempdir().unwrap();
        let exam = dir.path().join("exam");
        std::fs::create_dir_all(exam.join("attempts")).unwrap();
        let bank = json!({
            "course": "C",
            "version": 1,
            "topics": [{"id": "t1", "title": "T1"}],
            "concepts": [
                {"id": "c1", "topic": "t1", "title": "C1", "variants": [
                    {"id": "c1.a", "format": "mcq", "key": 1, "choice_points": 1},
                    {"id": "c1.b", "format": "multi", "key": [0], "choice_points": 1}
                ]},
                {"id": "c2", "topic": "t1", "title": "C2", "variants": [
                    {"id": "c2.a", "format": "mcq", "key": 1, "choice_points": 1}
                ]}
            ]
        });
        std::fs::write(exam.join("bank.json"), serde_json::to_vec(&bank).unwrap()).unwrap();
        let store = Store::new(exam, "C".to_owned(), "en".to_owned());
        let first = store.new_attempt(NewOpts::default()).unwrap();
        let c1_n = first.items.iter().find(|i| i.concept == "c1").unwrap().n;
        let c2_n = first.items.iter().find(|i| i.concept == "c2").unwrap().n;
        store
            .submit(
                &first.id,
                SubmitBody {
                    items: vec![
                        SubmitItem {
                            n: c1_n,
                            answer: json!({"choice": 0}), // wrong
                        },
                        SubmitItem {
                            n: c2_n,
                            answer: json!({"choice": 1}), // right
                        },
                    ],
                    started: String::new(),
                },
            )
            .unwrap();

        let retry = store
            .new_attempt(NewOpts {
                kind: "relearn".into(),
                from: first.id.clone(),
                ..NewOpts::default()
            })
            .unwrap();
        assert_eq!(retry.items.len(), 1);
        assert_eq!(retry.items[0].concept, "c1");
        let failed_vid = &first
            .items
            .iter()
            .find(|i| i.concept == "c1")
            .unwrap()
            .variant;
        assert_ne!(&retry.items[0].variant, failed_vid);
    }
}
