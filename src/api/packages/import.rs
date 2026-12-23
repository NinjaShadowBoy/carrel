//! Import a verified package into the library with bounded-RAM streaming extraction.

use super::inspect::{self, Meta};
use super::{Input, MANIFEST_NAME, PResult, PackageError, root, util};
use crate::app::AppState;
use crate::fsutil;
use crate::model::{Added, FoundPdf, ImportResult, PackageManifest, Validation};
use crate::search;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
use zip::ZipArchive;

/// Package conflicts are mapped to HTTP 409 by the transport layer.
pub(crate) const CONFLICT_PREFIX: &str = "conflict: ";
const MAX_SMALL_JSON: u64 = 16 << 20;

fn conflict(message: String) -> PackageError {
    PackageError::BadRequest(format!("{CONFLICT_PREFIX}{message}"))
}

pub(crate) fn import_reader<R: Read + Seek>(
    state: &AppState,
    input: &Input,
    reader: R,
) -> PResult<ImportResult> {
    let (mut archive, manifest, meta) = inspect::open_archive_and_manifest(reader)?;
    let wanted: BTreeMap<String, String> = manifest
        .files
        .iter()
        .map(|f| (f.path.clone(), f.sha256.clone()))
        .collect();
    let target = input.target.as_deref().unwrap_or("");
    if target.is_empty() || target == "new" {
        if manifest.kind != "course" {
            return Err(PackageError::BadRequest(format!(
                "a {} package needs an existing course",
                manifest.kind
            )));
        }
        let name = input
            .name
            .as_deref()
            .map(util::sanitize_name)
            .unwrap_or_else(|| util::sanitize_name(&manifest.course.title));
        let name = util::unique_folder(&root(state), &name)?;
        return import_course(state, &name, &mut archive, &manifest, &meta, &wanted, true);
    }
    if !util::valid_course_id(target) {
        return Err(PackageError::BadRequest(format!(
            "course id {target:?} is not valid"
        )));
    }
    let course_dir = util::jailed(&root(state), target)?;
    match manifest.kind.as_str() {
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
            import_course(
                state,
                target,
                &mut archive,
                &manifest,
                &meta,
                &wanted,
                false,
            )
        }
        "lesson" | "exam" => {
            if !util::is_course_dir(&course_dir) {
                return Err(PackageError::BadRequest(format!(
                    "{target} is not a course"
                )));
            }
            let restricted = util::restricted_folders(&root(state));
            if restricted.contains(&target.to_ascii_lowercase()) {
                return Err(PackageError::BadRequest(
                    "restricted courses cannot be imported into".to_owned(),
                ));
            }
            if manifest.kind == "lesson" {
                import_lesson(
                    &course_dir,
                    &mut archive,
                    &manifest,
                    &meta,
                    &wanted,
                    input.overwrite,
                )
            } else {
                import_exam(&course_dir, &mut archive, &manifest, &meta, &wanted)
            }
        }
        _ => Err(PackageError::BadPackage(format!(
            "unknown kind {:?}",
            manifest.kind
        ))),
    }
}

fn read_verified_bytes<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    name: &str,
    expected_size: u64,
    expected_sha: &str,
) -> PResult<Vec<u8>> {
    if expected_size > MAX_SMALL_JSON {
        return Err(PackageError::BadPackage(format!(
            "{name}: metadata file exceeds size limit"
        )));
    }
    let file = archive
        .by_name(name)
        .map_err(|err| PackageError::BadPackage(format!("{name}: {err}")))?;
    let mut data = Vec::with_capacity(expected_size.min(64 * 1024) as usize);
    file.take(expected_size.saturating_add(1))
        .read_to_end(&mut data)
        .map_err(|err| PackageError::BadPackage(format!("{name}: {err}")))?;
    if data.len() as u64 != expected_size {
        return Err(PackageError::BadPackage(format!(
            "{name}: {} bytes, the manifest says {expected_size}",
            data.len()
        )));
    }
    if !util::sha256_hex(&data).eq_ignore_ascii_case(expected_sha) {
        return Err(PackageError::BadPackage(format!(
            "{name}: sha256 does not match the manifest"
        )));
    }
    Ok(data)
}

/// Stream a single archive entry straight to a temp file in `dest`'s parent directory,
/// verifying exact size and SHA-256 before atomically renaming it into place.
fn extract_verified_to_file<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    name: &str,
    expected_size: u64,
    expected_sha: &str,
    dest: &Path,
) -> PResult<()> {
    let parent = dest.parent().ok_or_else(|| {
        PackageError::BadPackage(format!("{name}: destination has no parent folder"))
    })?;
    fs::create_dir_all(parent)?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    let mut hasher = Sha256::new();
    let mut count = 0u64;
    let mut buf = [0u8; 64 * 1024];
    {
        let file = archive
            .by_name(name)
            .map_err(|err| PackageError::BadPackage(format!("{name}: {err}")))?;
        let mut limited = file.take(expected_size.saturating_add(1));
        loop {
            let n = limited
                .read(&mut buf)
                .map_err(|err| PackageError::BadPackage(format!("{name}: {err}")))?;
            if n == 0 {
                break;
            }
            count = count.saturating_add(n as u64);
            if count > expected_size {
                return Err(PackageError::BadPackage(format!(
                    "{name}: {count} bytes, the manifest says {expected_size}"
                )));
            }
            tmp.write_all(&buf[..n])?;
            hasher.update(&buf[..n]);
        }
    }
    if count != expected_size {
        return Err(PackageError::BadPackage(format!(
            "{name}: {count} bytes, the manifest says {expected_size}"
        )));
    }
    let digest: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if !digest.eq_ignore_ascii_case(expected_sha) {
        return Err(PackageError::BadPackage(format!(
            "{name}: sha256 does not match the manifest"
        )));
    }
    tmp.as_file().sync_all()?;
    tmp.persist(dest)
        .map_err(|err| PackageError::Io(err.error))?;
    Ok(())
}

fn verify_skipped_entry<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    name: &str,
    expected_size: u64,
    expected_sha: &str,
) -> PResult<()> {
    let file = archive
        .by_name(name)
        .map_err(|err| PackageError::BadPackage(format!("{name}: {err}")))?;
    let mut limited = file.take(expected_size.saturating_add(1));
    let mut hasher = Sha256::new();
    let mut count = 0u64;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = limited
            .read(&mut buf)
            .map_err(|err| PackageError::BadPackage(format!("{name}: {err}")))?;
        if n == 0 {
            break;
        }
        count = count.saturating_add(n as u64);
        hasher.update(&buf[..n]);
    }
    if count != expected_size {
        return Err(PackageError::BadPackage(format!(
            "{name}: {count} bytes, the manifest says {expected_size}"
        )));
    }
    let digest: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if !digest.eq_ignore_ascii_case(expected_sha) {
        return Err(PackageError::BadPackage(format!(
            "{name}: sha256 does not match the manifest"
        )));
    }
    Ok(())
}

fn base_result(manifest: &PackageManifest, course: &str, created: bool) -> ImportResult {
    ImportResult {
        course: course.to_owned(),
        kind: manifest.kind.clone(),
        created,
        validation: Validation::default(),
        ..ImportResult::default()
    }
}

fn import_course<R: Read + Seek>(
    state: &AppState,
    name: &str,
    archive: &mut ZipArchive<R>,
    manifest: &PackageManifest,
    meta: &Meta,
    wanted: &BTreeMap<String, String>,
    created: bool,
) -> PResult<ImportResult> {
    let root = &root(state);
    let dir = util::jailed(root, name)?;
    fs::create_dir_all(&dir)?;
    let study = util::jailed(&dir, "study")?;
    fs::create_dir_all(&study)?;
    let restricted = util::restricted_folders(root).contains(&name.to_ascii_lowercase());
    let mut result = base_result(manifest, name, created);
    let mut course_json = None;

    for (zip_name, (size, _)) in meta {
        if zip_name == MANIFEST_NAME {
            continue;
        }
        let expected_sha = wanted.get(zip_name).map(String::as_str).unwrap_or("");
        let Some(rel) = zip_name.strip_prefix("study/") else {
            verify_skipped_entry(archive, zip_name, *size, expected_sha)?;
            continue;
        };
        if app_owned(rel) {
            verify_skipped_entry(archive, zip_name, *size, expected_sha)?;
            continue;
        }
        if rel == "course.json" {
            let data = read_verified_bytes(archive, zip_name, *size, expected_sha)?;
            course_json = Some(restricted_course(&data, restricted)?);
            continue;
        }
        let path = jailed_rel(&study, rel)?;
        extract_verified_to_file(archive, zip_name, *size, expected_sha, &path)?;
    }

    // course.json last: its presence is what makes the folder a course.
    let data = course_json
        .ok_or_else(|| PackageError::BadPackage("study/course.json is missing".to_owned()))?;
    util::write_atomic(&jailed_rel(&study, "course.json")?, &data)?;
    search::invalidate(&dir);
    result.validation = validate(&dir);
    result.missing_pdfs = missing_pdfs(&manifest.pdfs, &dir, &mut result.found_pdfs);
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

fn import_lesson<R: Read + Seek>(
    course_dir: &Path,
    archive: &mut ZipArchive<R>,
    manifest: &PackageManifest,
    meta: &Meta,
    wanted: &BTreeMap<String, String>,
    overwrite: bool,
) -> PResult<ImportResult> {
    let lid = manifest.lesson.as_deref().unwrap_or("");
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
    let mut result = base_result(manifest, &course_dir_leaf(course_dir)?, false);
    result.lesson = Some(destination.clone());
    result.renamed_from = renamed_from;

    let mut shared: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (zip_name, (size, _)) in meta {
        if zip_name == MANIFEST_NAME {
            continue;
        }
        let expected_sha = wanted.get(zip_name).map(String::as_str).unwrap_or("");
        if super::export::SHARED_FILES.contains(&zip_name.as_str()) {
            let data = read_verified_bytes(archive, zip_name, *size, expected_sha)?;
            shared.insert(zip_name.clone(), data);
            continue;
        }
        let Some(rel) = zip_name.strip_prefix("study/") else {
            verify_skipped_entry(archive, zip_name, *size, expected_sha)?;
            continue;
        };
        let rel = if let Some(tail) = rel.strip_prefix(&format!("lessons/{lid}/")) {
            format!("lessons/{destination}/{tail}")
        } else {
            rel.to_owned()
        };
        if app_owned(&rel) {
            verify_skipped_entry(archive, zip_name, *size, expected_sha)?;
            continue;
        }
        let path = jailed_rel(&study, &rel)?;
        if path.is_symlink() {
            return Err(PackageError::BadRequest(
                "the course holds a symlink where a lesson file should go".to_owned(),
            ));
        }
        if destination != lid && rel == format!("lessons/{destination}/lesson.json") {
            let data = read_verified_bytes(archive, zip_name, *size, expected_sha)?;
            let mut doc: Value = serde_json::from_slice(&data)?;
            let obj = doc.as_object_mut().ok_or_else(|| {
                PackageError::BadPackage("lesson.json is not an object".to_owned())
            })?;
            obj.insert("id".to_owned(), Value::String(destination.clone()));
            util::write_atomic(&path, &serde_json::to_vec(&doc)?)?;
        } else {
            extract_verified_to_file(archive, zip_name, *size, expected_sha, &path)?;
        }
    }

    let module = merge_syllabus(&study, &destination, &shared)?;
    result.module = module.0;
    result.module_added = module.1.filter(|added| *added);
    merge_glossary(&study, &destination, &shared, &mut result.added)?;
    merge_bank(&study, lid, &destination, &shared, &mut result.added)?;
    search::invalidate(course_dir);
    result.validation = validate(course_dir);
    result.missing_pdfs = missing_pdfs(&manifest.pdfs, course_dir, &mut result.found_pdfs);
    tracing::info!(lesson = destination, "lesson package imported");
    Ok(result)
}

fn import_exam<R: Read + Seek>(
    course_dir: &Path,
    archive: &mut ZipArchive<R>,
    manifest: &PackageManifest,
    meta: &Meta,
    wanted: &BTreeMap<String, String>,
) -> PResult<ImportResult> {
    let study = util::jailed(course_dir, "study")?;
    let mut result = base_result(manifest, &course_dir_leaf(course_dir)?, false);
    let mut shared: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (zip_name, (size, _)) in meta {
        if zip_name == MANIFEST_NAME {
            continue;
        }
        let expected_sha = wanted.get(zip_name).map(String::as_str).unwrap_or("");
        if super::export::SHARED_FILES.contains(&zip_name.as_str()) {
            let data = read_verified_bytes(archive, zip_name, *size, expected_sha)?;
            shared.insert(zip_name.clone(), data);
            continue;
        }
        let Some(rel) = zip_name.strip_prefix("study/") else {
            verify_skipped_entry(archive, zip_name, *size, expected_sha)?;
            continue;
        };
        if app_owned(rel) {
            verify_skipped_entry(archive, zip_name, *size, expected_sha)?;
            continue;
        }
        let path = jailed_rel(&study, rel)?;
        if path.is_symlink() {
            return Err(PackageError::BadRequest(
                "the course holds a symlink where an exam file should go".to_owned(),
            ));
        }
        extract_verified_to_file(archive, zip_name, *size, expected_sha, &path)?;
    }
    merge_bank(&study, "", "", &shared, &mut result.added)?;
    search::invalidate(course_dir);
    result.validation = validate(course_dir);
    result.missing_pdfs = missing_pdfs(&manifest.pdfs, course_dir, &mut result.found_pdfs);
    tracing::info!(kind = "exam", "exam package imported");
    Ok(result)
}

fn course_dir_leaf(dir: &Path) -> PResult<String> {
    dir.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned)
        .ok_or_else(|| PackageError::BadRequest("the course folder has no name".to_owned()))
}

/// Turn a manifest-validated relative path into an absolute path under a jailed base,
/// creating missing intermediate directories for writes.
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

/// Read-only path resolution under a jailed base; never creates directories.
fn jailed_rel_ro(base: &Path, rel: &str) -> PResult<PathBuf> {
    if !util::valid_rel(rel) {
        return Err(PackageError::BadPackage(format!(
            "bad relative path {rel:?}"
        )));
    }
    let mut path = base.to_path_buf();
    for segment in rel.split('/') {
        path = util::jailed(&path, segment)?;
    }
    Ok(path)
}

fn merge_syllabus(
    study: &Path,
    destination: &str,
    shared: &BTreeMap<String, Vec<u8>>,
) -> PResult<(Option<String>, Option<bool>)> {
    let path = util::jailed(study, "syllabus.json")?;
    let entry = shared
        .get(super::export::SHARED_FILES[0])
        .ok_or_else(|| PackageError::BadPackage("syllabus entry is missing".to_owned()))?;
    let entry: Value = serde_json::from_slice(entry)?;
    fsutil::with_path_lock(&path, || -> PResult<(Option<String>, Option<bool>)> {
        let mut syllabus = util::read_object(&path)?.unwrap_or_default();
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
    })
}

fn merge_glossary(
    study: &Path,
    destination: &str,
    shared: &BTreeMap<String, Vec<u8>>,
    added: &mut Added,
) -> PResult<()> {
    let path = util::jailed(study, "glossary.json")?;
    let terms = shared
        .get(super::export::SHARED_FILES[1])
        .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok())
        .and_then(|doc| doc.get("terms").and_then(Value::as_array).cloned())
        .unwrap_or_default();
    fsutil::with_path_lock(&path, || -> PResult<()> {
        let mut glossary = util::read_object(&path)?.unwrap_or_default();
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
    })
}

fn rewrite_incoming_lessons(value: &mut Value, original_lid: &str, destination: &str) {
    if destination.is_empty() || original_lid == destination {
        return;
    }
    if let Some(obj) = value.as_object_mut()
        && let Some(lessons) = obj.get_mut("lessons").and_then(Value::as_array_mut)
    {
        for item in lessons.iter_mut() {
            if item.as_str() == Some(original_lid) {
                *item = Value::String(destination.to_owned());
            }
        }
    }
}

fn merge_bank(
    study: &Path,
    original_lid: &str,
    destination: &str,
    shared: &BTreeMap<String, Vec<u8>>,
    added: &mut Added,
) -> PResult<()> {
    let path = util::jailed(study, "exam").and_then(|dir| util::jailed(&dir, "bank.json"))?;
    let part = shared
        .get(super::export::SHARED_FILES[2])
        .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok())
        .filter(|doc| destination.is_empty() || doc.get("concepts").is_some());
    let Some(part) = part else {
        return Ok(());
    };
    fsutil::with_path_lock(&path, || -> PResult<()> {
        let mut bank = util::read_object(&path)?.unwrap_or_default();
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
            for mut value in incoming {
                let id = value
                    .as_object()
                    .map(|v| util::string_field(v, "id"))
                    .unwrap_or_default();
                if id.is_empty() {
                    continue;
                }
                if kind == "concepts" {
                    rewrite_incoming_lessons(&mut value, original_lid, destination);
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
                                if kind == "concepts"
                                    && !destination.is_empty()
                                    && !lessons.iter().any(|l| l.as_str() == Some(destination))
                                {
                                    lessons.push(Value::String(destination.to_owned()));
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
    })
}

fn validate(course_dir: &Path) -> Validation {
    crate::library::validate::validate_course(course_dir)
}

fn sha256_file_hex(path: &Path) -> Option<String> {
    let (hex, _) = fsutil::sha256_file(path).ok()?;
    Some(hex)
}

fn missing_pdfs(
    pdfs: &[crate::model::PackagePdf],
    course_dir: &Path,
    found: &mut Vec<FoundPdf>,
) -> Vec<crate::model::PackagePdf> {
    let mut missing = Vec::new();
    for pdf in pdfs {
        let Ok(path) = jailed_rel_ro(course_dir, &pdf.path) else {
            missing.push(pdf.clone());
            continue;
        };
        if path.is_file()
            && sha256_file_hex(&path).is_some_and(|hex| hex.eq_ignore_ascii_case(&pdf.sha256))
        {
            found.push(FoundPdf {
                path: pdf.path.clone(),
                sha256: pdf.sha256.clone(),
                found_at: pdf.path.clone(),
            });
        } else {
            missing.push(pdf.clone());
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
