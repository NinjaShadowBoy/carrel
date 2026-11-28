//! Import a verified package into the library.

use super::inspect::{self, Package};
use super::{PResult, PackageError, root, util};
use crate::app::AppState;
use crate::model::{Added, FoundPdf, ImportResult, Validation};
use serde_json::{Map, Value, json};
use std::fs;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};

use super::Input;

/// Package conflicts are mapped to HTTP 409 by the transport layer.
pub(crate) const CONFLICT_PREFIX: &str = "conflict: ";

fn conflict(message: String) -> PackageError {
    PackageError::BadRequest(format!("{CONFLICT_PREFIX}{message}"))
}

pub(crate) fn import_reader<R: Read + Seek>(
    state: &AppState,
    input: &Input,
    reader: R,
) -> PResult<ImportResult> {
    let package = inspect::open_package(reader)?;
    let target = input.target.as_deref().unwrap_or("");
    if target.is_empty() || target == "new" {
        if package.manifest.kind != "course" {
            return Err(PackageError::BadRequest(format!(
                "a {} package needs an existing course",
                package.manifest.kind
            )));
        }
        let name = input
            .name
            .as_deref()
            .map(util::sanitize_name)
            .unwrap_or_else(|| util::sanitize_name(&package.manifest.course.title));
        let name = util::unique_folder(root(state), &name)?;
        return import_course(state, &name, &package, true);
    }
    if !util::valid_course_id(target) {
        return Err(PackageError::BadRequest(format!(
            "course id {target:?} is not valid"
        )));
    }
    let course_dir = util::jailed(root(state), target)?;
    match package.manifest.kind.as_str() {
        // A course package makes a plain library folder a course; it must never
        // overwrite the study files of a course that already exists.
        "course" => {
            if !course_dir.is_dir() {
                return Err(PackageError::BadRequest(format!(
                    "no folder {target:?} in the library"
                )));
            }
            if util::is_course_dir(&course_dir) {
                return Err(conflict(format!(
                    "{target} is already a course; import a lesson or an exam package into it"
                )));
            }
            import_course(state, target, &package, false)
        }
        "lesson" | "exam" => {
            if !util::is_course_dir(&course_dir) {
                return Err(PackageError::BadRequest(format!(
                    "{target} is not a course"
                )));
            }
            let restricted = util::restricted_folders(root(state));
            if restricted.contains(&target.to_ascii_lowercase()) {
                return Err(PackageError::BadRequest(
                    "restricted courses cannot be imported into".to_owned(),
                ));
            }
            if package.manifest.kind == "lesson" {
                import_lesson(&course_dir, &package, input.overwrite)
            } else {
                import_exam(&course_dir, &package)
            }
        }
        _ => Err(PackageError::BadPackage(format!(
            "unknown kind {:?}",
            package.manifest.kind
        ))),
    }
}

fn base_result(package: &Package, course: &str, created: bool) -> ImportResult {
    ImportResult {
        course: course.to_owned(),
        kind: package.manifest.kind.clone(),
        created,
        validation: Validation::default(),
        ..ImportResult::default()
    }
}

fn import_course(
    state: &AppState,
    name: &str,
    package: &Package,
    created: bool,
) -> PResult<ImportResult> {
    let root = root(state);
    let dir = util::jailed(root, name)?;
    fs::create_dir_all(&dir)?;
    let study = util::jailed(&dir, "study")?;
    fs::create_dir_all(&study)?;
    let restricted = util::restricted_folders(root).contains(&name.to_ascii_lowercase());
    let mut result = base_result(package, name, created);
    let mut course_json = None;
    for (zip_name, data) in &package.entries {
        let Some(rel) = zip_name.strip_prefix("study/") else {
            continue;
        };
        // App-owned files stay under the app's control, even if a package carries them.
        if app_owned(rel) {
            continue;
        }
        if rel == "course.json" {
            course_json = Some(restricted_course(data, restricted)?);
            continue;
        }
        let path = jailed_rel(&study, rel)?;
        util::write_atomic(&path, data)?;
    }
    // course.json last: its presence is what makes the folder a course.
    let data = course_json
        .ok_or_else(|| PackageError::BadPackage("study/course.json is missing".to_owned()))?;
    util::write_atomic(&jailed_rel(&study, "course.json")?, &data)?;
    result.validation = validate(&dir);
    result.missing_pdfs = missing_pdfs(&package.manifest.pdfs, &dir, &mut result.found_pdfs);
    tracing::info!(course = name, kind = "course", "package imported");
    Ok(result)
}

/// Restricted folders stay restricted: the folder name decides it, not the package.
fn restricted_course(data: &[u8], restricted: bool) -> PResult<Vec<u8>> {
    if !restricted {
        return Ok(data.to_vec());
    }
    let value: Value = serde_json::from_slice(data)?;
    let mut obj = value
        .as_object()
        .cloned()
        .ok_or_else(|| PackageError::BadPackage("course.json is not an object".to_owned()))?;
    if obj.get("restricted").and_then(Value::as_bool) == Some(true) {
        return Ok(data.to_vec());
    }
    obj.insert("restricted".to_owned(), Value::Bool(true));
    Ok(serde_json::to_vec(&obj)?)
}

fn import_lesson(course_dir: &Path, package: &Package, overwrite: bool) -> PResult<ImportResult> {
    let lid = package.manifest.lesson.as_deref().unwrap_or("");
    let study = util::jailed(course_dir, "study")?;
    let destination = if overwrite {
        lid.to_owned()
    } else {
        let ids = inspect::syllabus_lesson_ids(course_dir);
        let taken = |id: &str| {
            ids.contains(id)
                || util::jailed(&study, &format!("lessons/{id}")).is_ok_and(|path| path.is_dir())
        };
        if !taken(lid) {
            lid.to_owned()
        } else {
            let base = format!("{lid}-shared");
            let mut free = base.clone();
            for i in 2..=10_000 {
                if !taken(&free) {
                    break;
                }
                free = format!("{base}-{i}");
            }
            free
        }
    };
    let renamed_from = (destination != lid).then(|| lid.to_owned());
    let mut result = base_result(package, &course_dir_leaf(course_dir)?, false);
    result.lesson = Some(destination.clone());
    result.renamed_from = renamed_from;

    for (name, data) in &package.entries {
        let rel = if let Some(rel) = name.strip_prefix("study/") {
            rel.to_owned()
        } else {
            continue;
        };
        let rel = if let Some(tail) = rel.strip_prefix(&format!("lessons/{lid}/")) {
            format!("lessons/{destination}/{tail}")
        } else {
            rel
        };
        if app_owned(&rel) {
            continue;
        }
        let path = jailed_rel(&study, &rel)?;
        if path.is_symlink() {
            return Err(PackageError::BadRequest(
                "the course holds a symlink where a lesson file should go".to_owned(),
            ));
        }
        let mut bytes = data.clone();
        if destination != lid && rel == format!("lessons/{destination}/lesson.json") {
            let mut doc: Value = serde_json::from_slice(&bytes)?;
            let obj = doc.as_object_mut().ok_or_else(|| {
                PackageError::BadPackage("lesson.json is not an object".to_owned())
            })?;
            obj.insert("id".to_owned(), Value::String(destination.clone()));
            bytes = serde_json::to_vec(&doc)?;
        }
        util::write_atomic(&path, &bytes)?;
    }
    let module = merge_syllabus(&study, lid, &destination, package)?;
    result.module = module.0;
    // Go's module_added has omitempty: a false value is absent from the JSON.
    result.module_added = module.1.filter(|added| *added);
    merge_glossary(&study, &destination, package, &mut result.added)?;
    merge_bank(&study, &destination, package, &mut result.added)?;
    result.validation = validate(course_dir);
    result.missing_pdfs = missing_pdfs(&package.manifest.pdfs, course_dir, &mut result.found_pdfs);
    tracing::info!(lesson = destination, "lesson package imported");
    Ok(result)
}

fn import_exam(course_dir: &Path, package: &Package) -> PResult<ImportResult> {
    let study = util::jailed(course_dir, "study")?;
    let mut result = base_result(package, &course_dir_leaf(course_dir)?, false);
    for (name, data) in &package.entries {
        let Some(rel) = name.strip_prefix("study/") else {
            continue;
        };
        if app_owned(rel) {
            continue;
        }
        let path = jailed_rel(&study, rel)?;
        if path.is_symlink() {
            return Err(PackageError::BadRequest(
                "the course holds a symlink where an exam file should go".to_owned(),
            ));
        }
        util::write_atomic(&path, data)?;
    }
    merge_bank(&study, "", package, &mut result.added)?;
    result.validation = validate(course_dir);
    result.missing_pdfs = missing_pdfs(&package.manifest.pdfs, course_dir, &mut result.found_pdfs);
    tracing::info!(kind = "exam", "exam package imported");
    Ok(result)
}

fn course_dir_leaf(dir: &Path) -> PResult<String> {
    dir.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned)
        .ok_or_else(|| PackageError::BadRequest("the course folder has no name".to_owned()))
}

/// Turn a manifest-validated relative path into an absolute path under a jailed base.
fn jailed_rel(base: &Path, rel: &str) -> PResult<PathBuf> {
    if !util::valid_rel(rel) {
        return Err(PackageError::BadPackage(format!(
            "bad relative path {rel:?}"
        )));
    }
    let segments: Vec<&str> = rel.split('/').collect();
    let mut path = base.to_path_buf();
    for (index, segment) in segments.iter().enumerate() {
        path = util::jailed(&path, segment)?;
        if index + 1 < segments.len() {
            fs::create_dir_all(&path)?;
        }
    }
    Ok(path)
}

fn merge_syllabus(
    study: &Path,
    _lid: &str,
    destination: &str,
    package: &Package,
) -> PResult<(Option<String>, Option<bool>)> {
    let path = util::jailed(study, "syllabus.json")?;
    let mut syllabus = util::read_object(&path)?.unwrap_or_default();
    let entry = package
        .entries
        .get(super::export::SHARED_FILES[0])
        .ok_or_else(|| PackageError::BadPackage("syllabus entry is missing".to_owned()))?;
    let entry: Value = serde_json::from_slice(entry)?;
    let module_id = entry
        .get("module")
        .and_then(Value::as_object)
        .map(|m| util::string_field(m, "id"))
        .unwrap_or_default();
    let lesson_entry = entry.get("lesson").cloned().unwrap_or(Value::Null);
    let mut module_added = false;
    let modules = syllabus
        .entry("modules")
        .or_insert_with(|| Value::Array(Vec::new()));
    let modules = modules.as_array_mut().ok_or_else(|| {
        PackageError::BadPackage("syllabus.json: modules is not an array".to_owned())
    })?;
    let mut found = modules.iter().position(|m| {
        m.as_object()
            .is_some_and(|m| util::string_field(m, "id") == module_id)
    });
    if found.is_none() {
        let mut module = Map::new();
        module.insert("id".to_owned(), Value::String(module_id.clone()));
        module.insert(
            "title".to_owned(),
            entry
                .get("module")
                .and_then(|m| m.get("title"))
                .cloned()
                .unwrap_or_else(|| Value::String(module_id.clone())),
        );
        module.insert("lessons".to_owned(), Value::Array(Vec::new()));
        modules.push(Value::Object(module));
        found = Some(modules.len() - 1);
        module_added = true;
    }
    let Some(module) = found.and_then(|index| modules.get_mut(index)) else {
        return Ok((Some(module_id), Some(module_added)));
    };
    let lessons = module
        .as_object_mut()
        .and_then(|m| m.get_mut("lessons"))
        .and_then(Value::as_array_mut);
    let Some(lessons) = lessons else {
        return Ok((Some(module_id), Some(module_added)));
    };
    let mut new_entry = lesson_entry;
    if let Some(obj) = new_entry.as_object_mut() {
        obj.insert("id".to_owned(), Value::String(destination.to_owned()));
    }
    let exists = lessons.iter().any(|l| {
        l.as_object()
            .is_some_and(|l| util::string_field(l, "id") == destination)
    });
    if !exists {
        lessons.push(new_entry);
    }
    util::write_object(&path, &syllabus)?;
    Ok((Some(module_id), Some(module_added)))
}

fn merge_glossary(
    study: &Path,
    destination: &str,
    package: &Package,
    added: &mut Added,
) -> PResult<()> {
    let path = util::jailed(study, "glossary.json")?;
    let mut glossary = util::read_object(&path)?.unwrap_or_default();
    let terms = package
        .entries
        .get(super::export::SHARED_FILES[1])
        .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok())
        .and_then(|doc| doc.get("terms").and_then(Value::as_array).cloned())
        .unwrap_or_default();
    let dest = glossary
        .entry("terms")
        .or_insert_with(|| Value::Array(Vec::new()));
    let dest = dest.as_array_mut().ok_or_else(|| {
        PackageError::BadPackage("glossary.json: terms is not an array".to_owned())
    })?;
    for mut term in terms {
        let id = term
            .as_object()
            .map(|t| util::string_field(t, "id"))
            .unwrap_or_default();
        if id.is_empty() {
            continue;
        }
        match dest.iter_mut().find(|t| {
            t.as_object()
                .is_some_and(|t| util::string_field(t, "id") == id)
        }) {
            Some(existing) => {
                if let Some(obj) = existing.as_object_mut() {
                    let lessons = obj
                        .entry("lessons")
                        .or_insert_with(|| Value::Array(Vec::new()));
                    if let Some(lessons) = lessons.as_array_mut()
                        && !lessons.iter().any(|l| l.as_str() == Some(destination))
                    {
                        lessons.push(Value::String(destination.to_owned()));
                    }
                }
            }
            None => {
                if let Some(obj) = term.as_object_mut() {
                    obj.insert("lessons".to_owned(), json!([destination]));
                }
                added.terms += 1;
                dest.push(term);
            }
        }
    }
    util::write_object(&path, &glossary)
}

fn merge_bank(
    study: &Path,
    destination: &str,
    package: &Package,
    added: &mut Added,
) -> PResult<()> {
    let path = util::jailed(study, "exam").and_then(|dir| util::jailed(&dir, "bank.json"))?;
    let mut bank = util::read_object(&path)?.unwrap_or_default();
    let part = package
        .entries
        .get(super::export::SHARED_FILES[2])
        .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok())
        .filter(|doc| destination.is_empty() || doc.get("concepts").is_some());
    let Some(part) = part else {
        return Ok(());
    };
    for (kind, field) in [("topics", "topics"), ("concepts", "concepts")] {
        let incoming = part
            .get(field)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let dest = bank
            .entry(field)
            .or_insert_with(|| Value::Array(Vec::new()));
        let dest = dest.as_array_mut().ok_or_else(|| {
            PackageError::BadPackage(format!("bank.json: {field} is not an array"))
        })?;
        let mut count = 0;
        for value in incoming {
            let id = value
                .as_object()
                .map(|v| util::string_field(v, "id"))
                .unwrap_or_default();
            if id.is_empty() {
                continue;
            }
            match dest.iter_mut().find(|v| {
                v.as_object()
                    .is_some_and(|v| util::string_field(v, "id") == id)
            }) {
                Some(existing) => {
                    if let (Some(existing), Some(incoming)) =
                        (existing.as_object_mut(), value.as_object())
                    {
                        let lessons = existing
                            .entry("lessons")
                            .or_insert_with(|| Value::Array(Vec::new()));
                        if let Some(lessons) = lessons.as_array_mut() {
                            for lesson in incoming
                                .get("lessons")
                                .and_then(Value::as_array)
                                .into_iter()
                                .flatten()
                            {
                                let lid = lesson.as_str().unwrap_or("");
                                if !lid.is_empty()
                                    && !lessons.iter().any(|l| l.as_str() == Some(lid))
                                {
                                    lessons.push(Value::String(lid.to_owned()));
                                }
                            }
                        }
                    }
                }
                None => {
                    count += 1;
                    dest.push(value);
                }
            }
        }
        match kind {
            "topics" => added.topics += count,
            _ => added.concepts += count,
        }
    }
    util::write_object(&path, &bank)
}

fn validate(course_dir: &Path) -> Validation {
    crate::library::validate::validate_course(course_dir)
}

fn missing_pdfs(
    pdfs: &[crate::model::PackagePdf],
    course_dir: &Path,
    found: &mut Vec<FoundPdf>,
) -> Vec<crate::model::PackagePdf> {
    let mut missing = Vec::new();
    for pdf in pdfs {
        let Ok(path) = jailed_rel(course_dir, &pdf.path) else {
            missing.push(pdf.clone());
            continue;
        };
        match fs::read(&path) {
            Ok(data) if util::sha256_hex(&data).eq_ignore_ascii_case(&pdf.sha256) => {
                found.push(FoundPdf {
                    path: pdf.path.clone(),
                    sha256: pdf.sha256.clone(),
                    found_at: pdf.path.clone(),
                });
            }
            _ => missing.push(pdf.clone()),
        }
    }
    missing
}

fn app_owned(rel: &str) -> bool {
    rel == "materials.json"
        || rel == "digest/index.json"
        || rel.contains("/progress.json")
        || rel.contains("/threads.json")
        || rel.contains("/attempts/")
}
