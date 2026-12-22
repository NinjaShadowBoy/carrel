//! Read-only access to a Carrel library folder.

pub mod exam_bank;
pub mod merge;
#[cfg(feature = "notebook")]
pub mod notebook_export;
pub mod validate;

use crate::fsutil::{self, FsError};
use crate::model::{Course, LessonDetail, Module, RefSheet, Syllabus, SyllabusLesson};
use crate::tutor;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub fn first_heading(text: &str) -> String {
    text.lines()
        .find_map(|line| line.trim().strip_prefix("# "))
        .unwrap_or("")
        .trim()
        .to_owned()
}

pub fn reference_sheets(study: &Path, primary: &str) -> Result<Vec<RefSheet>, FsError> {
    let dir = fsutil::safe_join(study, "reference")?;
    let mut by_slug: BTreeMap<String, RefSheet> = BTreeMap::new();
    let Ok(entries) = fs::read_dir(&dir) else {
        return Ok(Vec::new());
    };
    for entry in entries.filter_map(Result::ok) {
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((slug, lang)) = name.strip_suffix(".md").and_then(|stem| {
            let (slug, lang) = stem.rsplit_once('.')?;
            (lang == "fr" || lang == "en").then_some((slug, lang))
        }) else {
            continue;
        };
        let sheet = by_slug.entry(slug.to_owned()).or_insert_with(|| RefSheet {
            slug: slug.to_owned(),
            title: String::new(),
            langs: Vec::new(),
        });
        sheet.langs.push(lang.to_owned());
        let title = first_heading(&read_text(&entry.path()));
        if !title.is_empty() && (sheet.title.is_empty() || lang == primary) {
            sheet.title = title;
        }
    }
    let mut out: Vec<RefSheet> = by_slug.into_values().collect();
    for sheet in &mut out {
        sheet.langs.sort();
        if sheet.title.is_empty() {
            sheet.title = sheet.slug.clone();
        }
    }
    Ok(out)
}

pub struct Library {
    root: PathBuf,
    restricted: HashSet<String>,
}

fn read_json(path: &Path) -> Result<Option<Value>, FsError> {
    fsutil::read_json(path)
}

fn read_text(path: &Path) -> String {
    fsutil::read_text_or_empty(path)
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
    /// Empty placeholder library used when booting without an open library.
    pub fn empty(root: PathBuf) -> Self {
        Self {
            root,
            restricted: HashSet::new(),
        }
    }

    pub fn open(root: &Path) -> Result<Self, FsError> {
        let root = root.canonicalize()?;
        if !root.is_dir() {
            return Err(FsError::Invalid("library root is not a folder".into()));
        }
        let mut restricted = HashSet::new();
        let carrel_json = root.join("carrel.json");
        match crate::schema::load_checked_json(&carrel_json, false) {
            Ok(Some(Value::Object(doc))) => {
                if let Some(names) = doc.get("restricted_folders").and_then(Value::as_array) {
                    restricted.extend(
                        names
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_ascii_lowercase),
                    );
                }
            }
            Ok(_) => {}
            Err(err @ FsError::NewerSchema { .. }) => return Err(err),
            Err(FsError::CorruptedJson {
                path,
                backup,
                detail,
            }) => {
                tracing::warn!(
                    path = %path,
                    backup = ?backup,
                    error = %detail,
                    "corrupted carrel.json backed up; continuing with default library settings"
                );
            }
            Err(err) => return Err(err),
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
        let path = dir.join("study").join("course.json");
        let v = match crate::schema::load_checked_json(&path, false) {
            Ok(Some(v)) => v,
            Ok(None) => return Ok(None),
            Err(err @ FsError::NewerSchema { .. }) => return Err(err),
            Err(FsError::CorruptedJson {
                path: bad,
                backup,
                detail,
            }) => {
                tracing::warn!(
                    course = %id,
                    path = %bad,
                    backup = ?backup,
                    error = %detail,
                    "corrupted course.json backed up; recovering minimal course metadata"
                );
                json!({
                    "title": id,
                    "short": id,
                    "color": "#2e6bd6",
                    "languages": ["en"],
                    "primary_language": "en",
                    "mode": "materials",
                    "materials": []
                })
            }
            Err(err) => return Err(err),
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
        course.restricted |= self.restricted.contains(&id.to_ascii_lowercase());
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

    pub fn lesson(&self, id: &str, lid: &str) -> Result<Option<LessonDetail>, FsError> {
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
        let tutor = tutor::get(&tutor::key(&course, lid))?
            .filter(|session| tutor::fresh(session, provider, &stamp));
        Ok(Some(LessonDetail {
            meta,
            status,
            content: Value::Object(content),
            threads: threads_in(&dir),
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
        let detail = library.lesson("GDGE", "0001-intro").unwrap().unwrap();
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

    #[test]
    fn course_json_restricted_flag_is_preserved_without_carrel_json_entry() {
        let dir = tempfile::tempdir().unwrap();
        let study = dir.path().join("SEC").join("study");
        std::fs::create_dir_all(&study).unwrap();
        std::fs::write(dir.path().join("carrel.json"), r#"{"restricted":[]}"#).unwrap();
        std::fs::write(
            study.join("course.json"),
            r#"{"id":"SEC","title":"Security","restricted":true,"languages":["fr"],"primary_language":"fr"}"#,
        )
        .unwrap();

        let library = Library::open(dir.path()).unwrap();
        let courses = library.courses().unwrap();
        assert_eq!(courses.len(), 1);
        assert!(courses[0].restricted);
    }
}
