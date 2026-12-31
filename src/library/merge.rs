//! Ordered, validated merges of glossary and exam-bank content.
//! Mirrors Go `internal/library/merge.go`.

use crate::{
    fsutil::{self, FsError},
    library::validate::validate_course,
    timeutil,
};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Number;
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::Path,
};

type OMap = IndexMap<String, Json>;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
enum Json {
    Null,
    Bool(bool),
    Number(Number),
    String(String),
    Array(Vec<Json>),
    Object(OMap),
}

impl Json {
    fn as_object(&self) -> Option<&OMap> {
        match self {
            Self::Object(map) => Some(map),
            _ => None,
        }
    }

    fn as_object_mut(&mut self) -> Option<&mut OMap> {
        match self {
            Self::Object(map) => Some(map),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[Json]> {
        match self {
            Self::Array(list) => Some(list),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s),
            _ => None,
        }
    }
}

fn parse_json(bytes: &[u8]) -> Result<Json, serde_json::Error> {
    serde_json::from_slice(fsutil::strip_bom(bytes))
}

fn to_bytes(value: &Json) -> Result<Vec<u8>, FsError> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn text_empty(value: Option<&Json>) -> bool {
    match value {
        None | Some(Json::Null) => true,
        Some(Json::String(s)) => s.is_empty(),
        Some(Json::Object(map)) => map
            .values()
            .all(|v| matches!(v, Json::String(s) if s.is_empty())),
        Some(_) => false,
    }
}

fn id_of(map: &OMap) -> String {
    map.get("id")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn array_from(map: &OMap, key: &str) -> Result<Vec<Json>, FsError> {
    match map.get(key) {
        None | Some(Json::Null) => Ok(Vec::new()),
        Some(Json::Array(list)) => Ok(list.to_vec()),
        Some(_) => Err(FsError::Invalid(format!("{key} must be an array"))),
    }
}

fn require_array(map: &OMap, key: &str, label: &str) -> Result<Vec<Json>, FsError> {
    match map.get(key) {
        Some(Json::Array(list)) => Ok(list.to_vec()),
        _ => Err(FsError::Invalid(format!(
            "{label} JSON must contain a {key} array"
        ))),
    }
}

fn only_string_array(value: Option<&Json>) -> bool {
    matches!(value, None | Some(Json::Null) | Some(Json::Array(_)))
        && value.is_none_or(|v| {
            v.as_array()
                .is_none_or(|list| list.iter().all(|item| matches!(item, Json::String(_))))
        })
}

fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, FsError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    }
}

fn stamp(map: &mut OMap, now: &str) {
    if map
        .get("created")
        .and_then(Json::as_str)
        .unwrap_or("")
        .is_empty()
    {
        map.insert("created".into(), Json::String(now.to_owned()));
    }
    map.insert("updated".into(), Json::String(now.to_owned()));
}

fn stamp_variants(variants: &mut [Json], now: &str) {
    for variant in variants {
        if let Some(map) = variant.as_object_mut() {
            stamp(map, now);
        }
    }
}

fn restore(path: &Path, old: Option<&[u8]>) -> Result<(), FsError> {
    match old {
        Some(bytes) => fsutil::write_atomic(path, bytes),
        None => fsutil::remove_if_exists(path),
    }
}

fn finish_merge(
    course_dir: &Path,
    path: &Path,
    old: Option<Vec<u8>>,
    mut root: OMap,
    added: usize,
    now: &str,
) -> Result<usize, FsError> {
    if added == 0 {
        return Ok(0);
    }
    stamp(&mut root, now);
    fsutil::write_atomic(path, &to_bytes(&Json::Object(root))?)?;
    let report = validate_course(course_dir);
    if !report.errors.is_empty() {
        let detail = report.errors.join("; ");
        if let Err(error) = restore(path, old.as_deref()) {
            return Err(FsError::Invalid(format!(
                "validation failed after merge: {detail}; restore failed: {error}"
            )));
        }
        return Err(FsError::Invalid(format!(
            "validation failed after merge: {detail}"
        )));
    }
    Ok(added)
}

fn bootstrap_bank(course_dir: &Path) -> Result<OMap, FsError> {
    let course_path = fsutil::safe_join(course_dir, "study/course.json")?;
    parse_json(&fs::read(course_path)?)
        .map_err(|error| FsError::Invalid(format!("study/course.json: {error}")))?;
    let id = course_dir
        .canonicalize()?
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_owned();
    if !fsutil::valid_name(&id) {
        return Err(FsError::Invalid("invalid course folder name".into()));
    }
    let mut root = OMap::default();
    root.insert("course".into(), Json::String(id));
    root.insert("version".into(), Json::Number(Number::from(1)));
    root.insert("topics".into(), Json::Array(Vec::new()));
    root.insert("concepts".into(), Json::Array(Vec::new()));
    Ok(root)
}

/// Bank topics are the syllabus modules, so a module without a topic gets one.
/// Without this the first concepts of a course, or of a new module, could never
/// be added: validation refuses a bank that misses a module.
fn add_module_topics(course_dir: &Path, root: &mut OMap) -> Result<(), FsError> {
    let path = fsutil::safe_join(course_dir, "study/syllabus.json")?;
    let Some(bytes) = read_optional(&path)? else {
        return Ok(());
    };
    let syllabus = parse_json(&bytes)
        .map_err(|error| FsError::Invalid(format!("study/syllabus.json: {error}")))?;
    let Some(syllabus) = syllabus.as_object() else {
        return Ok(());
    };
    let mut topics = array_from(root, "topics")?;
    let mut known: HashSet<String> = topics
        .iter()
        .filter_map(Json::as_object)
        .map(id_of)
        .collect();
    for module in array_from(syllabus, "modules")? {
        let Some(module) = module.as_object() else {
            continue;
        };
        let id = id_of(module);
        if id.is_empty() || !known.insert(id.clone()) {
            continue;
        }
        let title = module
            .get("title")
            .filter(|title| !text_empty(Some(title)))
            .cloned()
            .unwrap_or_else(|| Json::String(id.clone()));
        let mut topic = OMap::default();
        topic.insert("id".into(), Json::String(id));
        topic.insert("title".into(), title);
        topics.push(Json::Object(topic));
    }
    root.insert("topics".into(), Json::Array(topics));
    Ok(())
}

fn check_term_input(items: &[Json]) -> Result<(), FsError> {
    for item in items {
        let Some(map) = item.as_object() else {
            return Err(FsError::Invalid("term must be an object".into()));
        };
        if id_of(map).is_empty() || text_empty(map.get("term")) || text_empty(map.get("definition"))
        {
            return Err(FsError::Invalid(
                "each term needs an id, term, and definition".into(),
            ));
        }
        if !only_string_array(map.get("lessons")) {
            return Err(FsError::Invalid(
                "terms JSON: lessons must be an array of strings".into(),
            ));
        }
    }
    Ok(())
}

fn check_concept_input(items: &[Json]) -> Result<(), FsError> {
    for item in items {
        let Some(map) = item.as_object() else {
            return Err(FsError::Invalid("concept must be an object".into()));
        };
        let id = id_of(map);
        if id.is_empty() {
            return Err(FsError::Invalid("concept has no id".into()));
        }
        if !only_string_array(map.get("lessons")) {
            return Err(FsError::Invalid(
                "concepts JSON: lessons must be an array of strings".into(),
            ));
        }
        let variants = array_from(map, "variants")?;
        let mut seen = HashSet::new();
        for variant in &variants {
            let Some(vm) = variant.as_object() else {
                return Err(FsError::Invalid(format!(
                    "variant in concept \"{id}\" must be an object"
                )));
            };
            let vid = id_of(vm);
            if vid.is_empty() {
                return Err(FsError::Invalid(format!(
                    "variant in concept \"{id}\" has no id"
                )));
            }
            if !seen.insert(vid.clone()) {
                return Err(FsError::Invalid(format!(
                    "duplicate variant id \"{vid}\" in concept \"{id}\" input"
                )));
            }
        }
    }
    Ok(())
}

/// Add glossary terms and lesson links, keeping existing key order.
pub fn add_glossary_terms(course_dir: &Path, input: &[u8]) -> Result<usize, FsError> {
    let decoded = parse_json(input).map_err(|e| FsError::Invalid(format!("terms JSON: {e}")))?;
    let incoming = decoded
        .as_object()
        .ok_or_else(|| FsError::Invalid("terms JSON must contain a terms array".into()))?;
    let additions = require_array(incoming, "terms", "terms")?;
    check_term_input(&additions)?;
    let path = fsutil::safe_join(course_dir, "study/glossary.json")?;
    fsutil::with_path_lock(&path, || merge_glossary(course_dir, &path, &additions))
}

fn merge_glossary(course_dir: &Path, path: &Path, additions: &[Json]) -> Result<usize, FsError> {
    let now = timeutil::now_iso();
    let old = read_optional(path)?;
    let mut root = match old.as_deref() {
        Some(bytes) if !bytes.is_empty() => {
            let decoded = parse_json(bytes)?;
            decoded
                .as_object()
                .cloned()
                .ok_or_else(|| FsError::Invalid("glossary.json is not an object".into()))?
        }
        _ => OMap::default(),
    };
    let mut terms = array_from(&root, "terms")?;
    let mut existing = HashMap::new();
    for (index, item) in terms.iter().enumerate() {
        let Some(map) = item.as_object() else {
            continue;
        };
        let id = id_of(map);
        if id.is_empty() {
            continue;
        }
        if existing.insert(id.clone(), index).is_some() {
            return Err(FsError::Invalid(format!(
                "duplicate glossary term id \"{id}\" in glossary"
            )));
        }
    }

    let mut input_ids = HashSet::new();
    let mut added = 0;
    for item in additions {
        let Some(map) = item.as_object() else {
            return Err(FsError::Invalid("term must be an object".into()));
        };
        let id = id_of(map);
        if id.is_empty() {
            return Err(FsError::Invalid("term has no id".into()));
        }
        if !input_ids.insert(id.clone()) {
            return Err(FsError::Invalid(format!(
                "duplicate glossary term id \"{id}\" in input"
            )));
        }
        if let Some(&index) = existing.get(&id) {
            let target = terms[index]
                .as_object_mut()
                .ok_or_else(|| FsError::Invalid("term must be an object".into()))?;
            let mut lessons = array_from(target, "lessons")?;
            let mut seen: HashSet<String> = lessons
                .iter()
                .filter_map(Json::as_str)
                .map(str::to_owned)
                .collect();
            let mut lesson_added = false;
            for lesson in array_from(map, "lessons")? {
                if let Some(s) = lesson.as_str()
                    && seen.insert(s.to_owned())
                {
                    lessons.push(Json::String(s.to_owned()));
                    lesson_added = true;
                }
            }
            if lesson_added {
                target.insert("lessons".into(), Json::Array(lessons));
                added += 1;
            }
            stamp(target, &now);
        } else {
            let mut item = item.clone();
            if let Some(map) = item.as_object_mut() {
                stamp(map, &now);
            }
            existing.insert(id, terms.len());
            terms.push(item);
            added += 1;
        }
    }
    root.insert("terms".into(), Json::Array(terms));
    finish_merge(course_dir, path, old, root, added, &now)
}

/// Add exam-bank concepts and variants, keeping existing key order.
pub fn add_bank_concepts(course_dir: &Path, input: &[u8]) -> Result<usize, FsError> {
    let decoded = parse_json(input).map_err(|e| FsError::Invalid(format!("concepts JSON: {e}")))?;
    let incoming = decoded
        .as_object()
        .ok_or_else(|| FsError::Invalid("concepts JSON must contain a concepts array".into()))?;
    let additions = require_array(incoming, "concepts", "concepts")?;
    if additions.is_empty() {
        return Ok(0);
    }
    check_concept_input(&additions)?;
    let path = fsutil::safe_join(course_dir, "study/exam/bank.json")?;
    fsutil::with_path_lock(&path, || merge_bank(course_dir, &path, &additions))
}

fn merge_bank(course_dir: &Path, path: &Path, additions: &[Json]) -> Result<usize, FsError> {
    let now = timeutil::now_iso();
    let old = read_optional(path)?;
    let mut root = match old.as_deref() {
        Some(bytes) if !bytes.is_empty() => {
            let decoded = parse_json(bytes)?;
            decoded
                .as_object()
                .cloned()
                .ok_or_else(|| FsError::Invalid("bank.json is not an object".into()))?
        }
        _ => bootstrap_bank(course_dir)?,
    };
    let mut concepts = array_from(&root, "concepts")?;
    let mut by_id = HashMap::new();
    for (index, item) in concepts.iter().enumerate() {
        let Some(map) = item.as_object() else {
            continue;
        };
        let id = id_of(map);
        if !id.is_empty() {
            by_id.insert(id, index);
        }
    }

    let mut input_ids = HashSet::new();
    let mut added = 0;
    for item in additions {
        let Some(map) = item.as_object() else {
            return Err(FsError::Invalid("concept must be an object".into()));
        };
        let id = id_of(map);
        if id.is_empty() {
            return Err(FsError::Invalid("concept has no id".into()));
        }
        if !input_ids.insert(id.clone()) {
            return Err(FsError::Invalid(format!(
                "duplicate concept id \"{id}\" in input"
            )));
        }
        let input_variants = array_from(map, "variants")?;
        if let Some(&index) = by_id.get(&id) {
            let target = concepts[index]
                .as_object_mut()
                .ok_or_else(|| FsError::Invalid("concept must be an object".into()))?;
            let mut variants = array_from(target, "variants")?;
            let mut seen: HashSet<String> = variants
                .iter()
                .filter_map(|v| v.as_object())
                .map(id_of)
                .filter(|vid| !vid.is_empty())
                .collect();
            for variant in &input_variants {
                let Some(vm) = variant.as_object() else {
                    return Err(FsError::Invalid(format!(
                        "variant in concept \"{id}\" must be an object"
                    )));
                };
                let vid = id_of(vm);
                if vid.is_empty() {
                    return Err(FsError::Invalid(format!(
                        "variant in concept \"{id}\" has no id"
                    )));
                }
                if !seen.insert(vid.clone()) {
                    return Err(FsError::Invalid(format!(
                        "duplicate variant id \"{vid}\" in concept \"{id}\""
                    )));
                }
                variants.push(variant.clone());
            }
            stamp_variants(&mut variants, &now);
            target.insert("variants".into(), Json::Array(variants));

            let mut lessons = array_from(target, "lessons")?;
            let mut seen_lessons: HashSet<String> = lessons
                .iter()
                .filter_map(Json::as_str)
                .map(str::to_owned)
                .collect();
            let mut lesson_added = false;
            for lesson in array_from(map, "lessons")? {
                if let Some(s) = lesson.as_str()
                    && seen_lessons.insert(s.to_owned())
                {
                    lessons.push(Json::String(s.to_owned()));
                    lesson_added = true;
                }
            }
            if !lessons.is_empty() {
                target.insert("lessons".into(), Json::Array(lessons));
            }
            stamp(target, &now);
            added += input_variants.len() + usize::from(lesson_added);
        } else {
            let mut item = item.clone();
            if let Some(map) = item.as_object_mut() {
                let mut variants = array_from(map, "variants")?;
                stamp_variants(&mut variants, &now);
                map.insert("variants".into(), Json::Array(variants));
                stamp(map, &now);
            }
            by_id.insert(id, concepts.len());
            concepts.push(item);
            added += input_variants.len().max(1);
        }
    }
    root.insert("concepts".into(), Json::Array(concepts));
    add_module_topics(course_dir, &mut root)?;
    finish_merge(course_dir, path, old, root, added, &now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::validate::validate_course;
    use std::fs;
    use std::path::PathBuf;
    use tempfile::TempDir;

    const STAMP: &str = "2026-01-01T00:00:00Z";

    fn course() -> TempDir {
        let dir = tempfile::tempdir().unwrap();
        let study = dir.path().join("Course").join("study");
        fs::create_dir_all(study.join("exam")).unwrap();
        fs::write(
            study.join("course.json"),
            format!(
                r#"{{"title":"Bases","languages":["fr"],"primary_language":"fr","mode":"materials","created":"{STAMP}"}}"#
            ),
        )
        .unwrap();
        fs::write(
            study.join("syllabus.json"),
            format!(r#"{{"created":"{STAMP}","modules":[]}}"#),
        )
        .unwrap();
        dir
    }

    fn course_dir(dir: &TempDir) -> PathBuf {
        dir.path().join("Course")
    }

    fn glossary_path(dir: &TempDir) -> PathBuf {
        course_dir(dir).join("study").join("glossary.json")
    }

    fn bank_path(dir: &TempDir) -> PathBuf {
        course_dir(dir).join("study").join("exam").join("bank.json")
    }

    fn term(id: &str, lessons: &[&str]) -> String {
        let lessons = lessons
            .iter()
            .map(|l| format!("\"{l}\""))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            r#"{{"id":"{id}","term":"terme {id}","definition":"définition {id}","lessons":[{lessons}]}}"#
        )
    }

    fn glossary_with(items: &str) -> String {
        format!(r#"{{"terms":[{items}],"created":"{STAMP}","updated":"{STAMP}"}}"#)
    }

    fn term_input(items: &str) -> Vec<u8> {
        format!(r#"{{"terms":[{items}]}}"#).into_bytes()
    }

    fn variant(id: &str, format: &str) -> String {
        if format == "mcq" {
            format!(
                r#"{{"id":"{id}","format":"mcq","prompt":"Question ?","model_answer":"A","options":["A","B"],"key":0,"choice_points":1}}"#
            )
        } else {
            format!(
                r#"{{"id":"{id}","format":"open","prompt":"Question ?","model_answer":"A","rubric":[{{"id":"r{i}","pts":1,"point":"Point"}}]}}"#,
                i = id.chars().last().unwrap_or('0')
            )
        }
    }

    fn concept(id: &str, variants: &str, lessons: &[&str]) -> String {
        let lessons = lessons
            .iter()
            .map(|l| format!("\"{l}\""))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            r#"{{"id":"{id}","topic":"m1","title":"Concept","sources":["source"],"lessons":[{lessons}],"variants":[{variants}]}}"#
        )
    }

    fn concept_input(items: &str) -> Vec<u8> {
        format!(r#"{{"concepts":[{items}]}}"#).into_bytes()
    }

    fn bank_with(items: &str) -> String {
        format!(
            r#"{{"course":"Course","version":1,"created":"{STAMP}","updated":"{STAMP}","topics":[{{"id":"m1","title":"Module"}}],"concepts":[{items}]}}"#
        )
    }

    fn valid_variants() -> String {
        format!("{},{}", variant("v1", "mcq"), variant("v2", "open"))
    }

    #[test]
    fn first_glossary_add_counts_one_and_stamps() {
        let dir = course();
        let count = add_glossary_terms(&course_dir(&dir), &term_input(&term("t1", &[]))).unwrap();
        assert_eq!(count, 1);
        let doc: serde_json::Value =
            serde_json::from_slice(&fs::read(glossary_path(&dir)).unwrap()).unwrap();
        assert_eq!(doc["terms"].as_array().unwrap().len(), 1);
        assert_eq!(doc["terms"][0]["id"], "t1");
        assert!(doc["created"].as_str().unwrap().ends_with('Z'));
        assert!(doc["terms"][0]["updated"].as_str().unwrap().ends_with('Z'));
        assert!(validate_course(&course_dir(&dir)).errors.is_empty());
    }

    #[test]
    fn second_glossary_add_counts_only_new_lessons_and_preserves_links() {
        let dir = course();
        let existing = format!(
            r#"{{"id":"t1","term":"terme t1","definition":"définition t1","lessons":["l1"],"created":"{STAMP}","updated":"{STAMP}"}}"#
        );
        fs::write(glossary_path(&dir), glossary_with(&existing)).unwrap();
        let count =
            add_glossary_terms(&course_dir(&dir), &term_input(&term("t1", &["l1", "l2"]))).unwrap();
        assert_eq!(count, 1);
        let doc: serde_json::Value =
            serde_json::from_slice(&fs::read(glossary_path(&dir)).unwrap()).unwrap();
        let lessons = doc["terms"][0]["lessons"].as_array().unwrap();
        assert_eq!(lessons.len(), 2);
        assert_eq!(lessons[0], "l1");
        assert_eq!(lessons[1], "l2");
        assert_eq!(doc["terms"][0]["created"], STAMP);

        let before = fs::read(glossary_path(&dir)).unwrap();
        let count =
            add_glossary_terms(&course_dir(&dir), &term_input(&term("t1", &["l2"]))).unwrap();
        assert_eq!(count, 0);
        assert_eq!(fs::read(glossary_path(&dir)).unwrap(), before);
    }

    #[test]
    fn duplicate_glossary_input_id_errors_without_writing() {
        let dir = course();
        let path = glossary_path(&dir);
        fs::write(&path, glossary_with(&term("old", &[]))).unwrap();
        let before = fs::read(&path).unwrap();
        let input = term_input(&format!("{},{}", term("same", &[]), term("same", &[])));
        let error = add_glossary_terms(&course_dir(&dir), &input).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate glossary term id \"same\" in input")
        );
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn ordered_keys_survive_a_merge() {
        let dir = course();
        let existing = term("old", &[]);
        fs::write(
            glossary_path(&dir),
            format!(
                r#"{{"updated":"{STAMP}","terms":[{existing}],"created":"{STAMP}","extra":1}}"#
            ),
        )
        .unwrap();
        add_glossary_terms(&course_dir(&dir), &term_input(&term("new", &[]))).unwrap();
        let text = fs::read_to_string(glossary_path(&dir)).unwrap();
        assert!(text.find("\"updated\"").unwrap() < text.find("\"terms\"").unwrap());
        assert!(text.find("\"terms\"").unwrap() < text.find("\"created\"").unwrap());
    }

    #[test]
    fn bank_new_concept_counts_variants() {
        let dir = course();
        fs::write(bank_path(&dir), bank_with("")).unwrap();
        let count = add_bank_concepts(
            &course_dir(&dir),
            &concept_input(&concept("c1", &valid_variants(), &["l1"])),
        )
        .unwrap();
        assert_eq!(count, 2);
        let doc: serde_json::Value =
            serde_json::from_slice(&fs::read(bank_path(&dir)).unwrap()).unwrap();
        assert_eq!(doc["concepts"].as_array().unwrap().len(), 1);
        assert_eq!(doc["concepts"][0]["id"], "c1");
    }

    #[test]
    fn first_concepts_of_a_course_bring_its_modules_as_topics() {
        let dir = course();
        fs::write(
            course_dir(&dir).join("study/syllabus.json"),
            format!(
                r#"{{"created":"{STAMP}","modules":[{{"id":"m1","title":"Module","lessons":[]}},{{"id":"m2","title":{{"fr":"Suite"}},"lessons":[]}}]}}"#
            ),
        )
        .unwrap();
        add_bank_concepts(
            &course_dir(&dir),
            &concept_input(&concept("c1", &valid_variants(), &["l1"])),
        )
        .unwrap();
        let doc: serde_json::Value =
            serde_json::from_slice(&fs::read(bank_path(&dir)).unwrap()).unwrap();
        assert_eq!(doc["topics"][0]["title"], "Module");
        assert_eq!(doc["topics"][1]["id"], "m2");
        assert_eq!(doc["concepts"][0]["topic"], "m1");
    }

    #[test]
    fn missing_bank_bootstrap_has_full_shape_and_validates() {
        let dir = course();
        let root = bootstrap_bank(&course_dir(&dir)).unwrap();
        let doc: serde_json::Value =
            serde_json::from_slice(&to_bytes(&Json::Object(root)).unwrap()).unwrap();
        assert_eq!(doc["course"], "Course");
        assert_eq!(doc["version"], 1);
        assert!(doc["topics"].as_array().unwrap().is_empty());
        assert!(doc["concepts"].as_array().unwrap().is_empty());
        fs::write(
            bank_path(&dir),
            to_bytes(&Json::Object(bootstrap_bank(&course_dir(&dir)).unwrap())).unwrap(),
        )
        .unwrap();
        let report = validate_course(&course_dir(&dir));
        assert!(report.errors.is_empty(), "{:?}", report.errors);
    }

    #[test]
    fn bank_existing_concept_counts_variants_and_new_lessons() {
        let dir = course();
        let existing = concept("c1", &valid_variants(), &["l1"]);
        fs::write(bank_path(&dir), bank_with(&existing)).unwrap();
        let count = add_bank_concepts(
            &course_dir(&dir),
            &concept_input(&concept("c1", &variant("v3", "open"), &["l1", "l2"])),
        )
        .unwrap();
        assert_eq!(count, 2);
        let doc: serde_json::Value =
            serde_json::from_slice(&fs::read(bank_path(&dir)).unwrap()).unwrap();
        let first = &doc["concepts"][0];
        assert_eq!(first["variants"].as_array().unwrap().len(), 3);
        assert_eq!(first["lessons"].as_array().unwrap().len(), 2);
        assert!(
            first["variants"][2]["updated"]
                .as_str()
                .unwrap()
                .ends_with('Z')
        );
    }

    #[test]
    fn duplicate_variant_ids_error_without_writing() {
        let dir = course();
        let path = bank_path(&dir);
        fs::write(&path, bank_with(&concept("c1", &valid_variants(), &[]))).unwrap();
        let before = fs::read(&path).unwrap();
        let input = concept_input(&concept(
            "c1",
            &format!("{},{}", variant("dup", "mcq"), variant("dup", "open")),
            &[],
        ));
        let error = add_bank_concepts(&course_dir(&dir), &input).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate variant id \"dup\" in concept \"c1\" input")
        );
        assert_eq!(fs::read(&path).unwrap(), before);

        let input = concept_input(&concept("c1", &variant("v1", "mcq"), &[]));
        let error = add_bank_concepts(&course_dir(&dir), &input).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate variant id \"v1\" in concept \"c1\"")
        );
    }

    #[test]
    fn duplicate_concept_input_id_errors_without_writing() {
        let dir = course();
        let path = bank_path(&dir);
        fs::write(&path, bank_with("")).unwrap();
        let before = fs::read(&path).unwrap();
        let input = concept_input(&format!(
            "{},{}",
            concept("same", &valid_variants(), &[]),
            concept("same", &valid_variants(), &[])
        ));
        let error = add_bank_concepts(&course_dir(&dir), &input).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate concept id \"same\" in input")
        );
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn invalid_merge_rolls_back_existing_file_and_removes_new_file() {
        let dir = course();
        let path = bank_path(&dir);
        fs::write(&path, bank_with(&concept("c1", &valid_variants(), &[]))).unwrap();
        let before = fs::read(&path).unwrap();
        let invalid = concept_input(&concept(
            "bad",
            &format!("{},{}", variant("b1", "bad"), variant("b2", "open")),
            &[],
        ));
        let error = add_bank_concepts(&course_dir(&dir), &invalid).unwrap_err();
        assert!(error.to_string().contains("validation failed after merge"));
        assert_eq!(fs::read(&path).unwrap(), before);

        fs::remove_file(&path).unwrap();
        let error = add_bank_concepts(&course_dir(&dir), &invalid).unwrap_err();
        assert!(error.to_string().contains("validation failed after merge"));
        assert!(!path.exists());
    }

    #[test]
    fn null_arrays_are_hard_errors_and_empty_concepts_is_a_noop() {
        let dir = course();
        let error = add_glossary_terms(&course_dir(&dir), b"{\"terms\":null}").unwrap_err();
        assert_eq!(error.to_string(), "terms JSON must contain a terms array");
        let error = add_bank_concepts(&course_dir(&dir), b"{\"concepts\":null}").unwrap_err();
        assert_eq!(
            error.to_string(),
            "concepts JSON must contain a concepts array"
        );
        assert!(!glossary_path(&dir).exists());
        assert!(!bank_path(&dir).exists());

        assert_eq!(
            add_bank_concepts(&course_dir(&dir), b"{\"concepts\":[]}").unwrap(),
            0
        );
        assert!(!bank_path(&dir).exists());
    }
}
