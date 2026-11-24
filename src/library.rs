//! Read-only access to a Carrel library folder.

#[path = "library/validate.rs"]
pub mod validate;

// Nested so every integration test that includes this file also gets the store.
#[path = "tutor.rs"]
pub mod tutor;

// Nested for the same reason: search depends on fsutil only, never on digest.
#[path = "search.rs"]
pub mod search;

use crate::fsutil::{self, FsError};
use crate::model::{Course, LessonDetail, Module, Syllabus, SyllabusLesson};
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub struct Library {
    root: PathBuf,
    restricted: HashSet<String>,
}

fn read_json(path: &Path) -> Result<Option<Value>, FsError> {
    match fs::read(path) {
        Ok(bytes) => {
            let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
            Ok(Some(serde_json::from_slice(bytes)?))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn read_text(path: &Path) -> String {
    fs::read_to_string(path)
        .map(|s| s.trim_start_matches('\u{feff}').to_owned())
        .unwrap_or_default()
}

fn progress_in(dir: &Path) -> Value {
    match read_json(&dir.join("progress.json")) {
        Ok(Some(v)) if v.is_object() => v,
        _ => json!({"status": "new", "quiz": {}}),
    }
}

fn threads_in(dir: &Path) -> Vec<Value> {
    match read_json(&dir.join("threads.json")) {
        Ok(Some(Value::Object(o))) => o
            .get("threads")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
        Ok(Some(Value::Array(a))) => a,
        _ => Vec::new(),
    }
}

impl Library {
    pub fn open(root: &Path) -> Result<Self, FsError> {
        let root = root.canonicalize()?;
        if !root.is_dir() {
            return Err(FsError::Invalid("library root is not a folder".into()));
        }
        let mut restricted = HashSet::new();
        if let Some(Value::Object(doc)) = read_json(&root.join("carrel.json"))?
            && let Some(names) = doc.get("restricted_folders").and_then(Value::as_array)
        {
            restricted.extend(
                names
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_ascii_lowercase),
            );
        }
        Ok(Self { root, restricted })
    }

    pub fn courses(&self) -> Result<Vec<Course>, FsError> {
        let mut out = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !entry.path().is_dir() {
                continue;
            }
            let Ok(dir) = fsutil::safe_join(&self.root, &name) else {
                continue;
            };
            if !dir.join("study").join("course.json").is_file() {
                continue;
            }
            if let Some(course) = self.read_course(&dir, &name)? {
                out.push(course);
            }
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(out)
    }

    pub fn course(&self, id: &str) -> Result<Option<Course>, FsError> {
        let Some(dir) = self.course_dir(id)? else {
            return Ok(None);
        };
        self.read_course(&dir, id)
    }

    fn read_course(&self, dir: &Path, id: &str) -> Result<Option<Course>, FsError> {
        let Some(v) = read_json(&dir.join("study").join("course.json"))? else {
            return Ok(None);
        };
        let mut course: Course = serde_json::from_value(v)?;
        course.id = id.to_owned();
        if course.primary_language.is_empty() {
            course.primary_language = course
                .languages
                .first()
                .cloned()
                .unwrap_or_else(|| "en".into());
        }
        course.restricted = self.restricted.contains(&id.to_ascii_lowercase());
        Ok(Some(course))
    }

    pub fn concept_count(&self, id: &str) -> Result<i64, FsError> {
        if !fsutil::valid_name(id) {
            return Err(FsError::Invalid("invalid course id".into()));
        }
        let dir = fsutil::safe_join(&self.root, id)?;
        let bank_path = dir.join("study").join("exam").join("bank.json");
        match read_json(&bank_path)? {
            Some(v) => Ok(v
                .get("concepts")
                .and_then(Value::as_array)
                .map(|a| a.len() as i64)
                .unwrap_or(0)),
            None => Ok(0),
        }
    }

    pub fn syllabus(&self, id: &str) -> Result<Syllabus, FsError> {
        if !fsutil::valid_name(id) {
            return Err(FsError::Invalid("invalid course id".into()));
        }
        let dir = fsutil::safe_join(&self.root, id)?;
        let study = dir.join("study");
        let mut syllabus: Syllabus = match read_json(&study.join("syllabus.json"))? {
            Some(v) => serde_json::from_value(v)?,
            None => Syllabus::default(),
        };
        let skipped: HashSet<String> = match read_json(&study.join("skipped.json")).ok().flatten() {
            Some(v) => v
                .get("lessons")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            None => HashSet::new(),
        };
        let mut known = HashSet::new();
        for module in &mut syllabus.modules {
            for lesson in &mut module.lessons {
                known.insert(lesson.id.clone());
                let (status, langs) = self.lesson_status(&study, &lesson.id);
                lesson.status = status;
                lesson.langs = langs;
                if skipped.contains(&lesson.id) {
                    lesson.skipped = Some(true);
                }
            }
        }
        // Go's MergedSyllabus appends on-disk lesson folders absent from
        // syllabus.json as a trailing "other" module.
        let lessons_dir = study.join("lessons");
        let mut ids: Vec<String> = fs::read_dir(&lessons_dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| fsutil::valid_name(name) && !name.starts_with('.'))
            .collect();
        ids.sort();
        let mut other = Vec::new();
        for lid in ids {
            if known.contains(&lid) {
                continue;
            }
            let meta = read_json(&lessons_dir.join(&lid).join("lesson.json"))
                .ok()
                .flatten();
            let title = meta
                .as_ref()
                .and_then(|m| m.get("title"))
                .filter(|t| !validate::text_empty(Some(t)) && (t.is_string() || t.is_object()))
                .cloned()
                .unwrap_or_else(|| json!(lid));
            let concepts = meta
                .as_ref()
                .and_then(|m| m.get("concepts"))
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let (status, langs) = self.lesson_status(&study, &lid);
            other.push(SyllabusLesson {
                id: lid,
                title,
                concepts,
                status,
                langs,
                ..Default::default()
            });
        }
        if !other.is_empty() {
            syllabus.modules.push(Module {
                id: "other".into(),
                title: json!({"en": "Other", "fr": "Autres"}),
                lessons: other,
            });
        }
        Ok(syllabus)
    }

    #[allow(dead_code)] // exposed for the API slice; not called by the binary yet
    pub fn progress(&self, id: &str, lid: &str) -> Value {
        let dir = self
            .course_dir(id)
            .ok()
            .flatten()
            .and_then(|course| self.lesson_dir(&course, lid).ok().flatten());
        dir.as_deref()
            .map(progress_in)
            .unwrap_or_else(|| json!({"status": "new", "quiz": {}}))
    }

    #[allow(dead_code)] // exposed for the API slice; not called by the binary yet
    pub fn threads(&self, id: &str, lid: &str) -> Vec<Value> {
        let dir = self
            .course_dir(id)
            .ok()
            .flatten()
            .and_then(|course| self.lesson_dir(&course, lid).ok().flatten());
        dir.as_deref().map(threads_in).unwrap_or_default()
    }

    pub fn lesson(
        &self,
        id: &str,
        lid: &str,
        learner: &str,
    ) -> Result<Option<LessonDetail>, FsError> {
        let Some(course) = self.course_dir(id)? else {
            return Ok(None);
        };
        let Some(dir) = self.lesson_dir(&course, lid)? else {
            return Ok(None);
        };
        if !dir.is_dir() {
            return Ok(None);
        }
        let meta = match read_json(&dir.join("lesson.json"))? {
            Some(v) if v.is_object() => v,
            _ => json!({}),
        };
        let mut content = Map::new();
        for lang in ["fr", "en"] {
            let path = dir.join(format!("lesson.{lang}.md"));
            if path.is_file() {
                content.insert(lang.into(), Value::String(read_text(&path)));
            }
        }
        let (status, _) = self.lesson_status(&course.join("study"), lid);
        let settings = crate::config::Config::load().settings;
        let provider = settings
            .get("provider")
            .and_then(Value::as_str)
            .unwrap_or("");
        let stamp = tutor::lesson_stamp(&dir);
        let tutor = tutor::get(&tutor::key(&course, lid, learner))?
            .filter(|session| tutor::fresh(session, provider, &stamp));
        // Guests' threads live with their progress, outside the library.
        let threads_dir = if learner.is_empty() {
            dir.clone()
        } else {
            if !fsutil::valid_name(learner) {
                return Err(FsError::Invalid("invalid learner".into()));
            }
            crate::config::config_dir()
                .join("guests")
                .join(learner)
                .join(id)
                .join("lessons")
                .join(lid)
        };
        Ok(Some(LessonDetail {
            meta,
            status,
            content: Value::Object(content),
            threads: threads_in(&threads_dir),
            progress: progress_in(&dir),
            concepts: Vec::new(),
            tutor,
            problems: None,
        }))
    }

    pub fn course_dir(&self, id: &str) -> Result<Option<PathBuf>, FsError> {
        if !fsutil::valid_name(id) || id.starts_with('.') {
            return Ok(None);
        }
        let dir = fsutil::safe_join(&self.root, id)?;
        if !dir.join("study").join("course.json").is_file() {
            return Ok(None);
        }
        Ok(Some(dir))
    }

    fn lesson_dir(&self, course: &Path, lid: &str) -> Result<Option<PathBuf>, FsError> {
        if !fsutil::valid_name(lid) || lid.starts_with('.') {
            return Ok(None);
        }
        Ok(Some(fsutil::safe_join(
            &course.join("study").join("lessons"),
            lid,
        )?))
    }

    /// Go derives lesson status from available translations and progress.json.
    fn lesson_status(&self, study: &Path, lid: &str) -> (String, Vec<String>) {
        let mut langs = Vec::new();
        if !fsutil::valid_name(lid) {
            return ("planned".into(), langs);
        }
        let Ok(dir) = fsutil::safe_join(&study.join("lessons"), lid) else {
            return ("planned".into(), langs);
        };
        for lang in ["fr", "en"] {
            if dir.join(format!("lesson.{lang}.md")).is_file() {
                langs.push(lang.into());
            }
        }
        if langs.is_empty() {
            return ("planned".into(), langs);
        }
        match progress_in(&dir).get("status").and_then(Value::as_str) {
            Some(s @ ("reading" | "done")) => (s.into(), langs),
            _ => ("ready".into(), langs),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CourseCard;

    #[test]
    fn reads_mini_course() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("carrel.json"),
            r#"{"restricted_folders":["SEC"]}"#,
        )
        .unwrap();
        let study = dir.path().join("GDGE").join("study");
        let lesson = study.join("lessons").join("0001-intro");
        std::fs::create_dir_all(&lesson).unwrap();
        std::fs::write(
            study.join("course.json"),
            r#"{"title":"Bases","languages":["fr"],"created":"2026-01-01"}"#,
        )
        .unwrap();
        std::fs::write(
            study.join("syllabus.json"),
            r#"{"modules":[{"id":"m1","title":{"fr":"Module"},"lessons":[{"id":"0001-intro","title":"Intro","concepts":["c1"]}]}]}"#,
        )
        .unwrap();
        std::fs::write(lesson.join("lesson.fr.md"), "# Intro").unwrap();
        std::fs::write(lesson.join("lesson.json"), r#"{"id":"0001-intro"}"#).unwrap();

        let library = Library::open(dir.path()).unwrap();
        let courses = library.courses().unwrap();
        assert_eq!(courses.len(), 1);
        assert_eq!(courses[0].id, "GDGE");
        assert_eq!(courses[0].primary_language, "fr");
        let syllabus = library.syllabus("GDGE").unwrap();
        assert_eq!(syllabus.modules[0].lessons[0].status, "ready");
        let detail = library.lesson("GDGE", "0001-intro", "").unwrap().unwrap();
        assert_eq!(detail.status, "ready");
        assert_eq!(detail.content["fr"], "# Intro");
        let card = serde_json::to_value(CourseCard {
            course: courses[0].clone(),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(card["id"], "GDGE");
        assert_eq!(card["stats"]["lessons_planned"], 0);
    }
}
