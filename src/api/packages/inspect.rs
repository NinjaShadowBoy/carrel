//! Package checks, hash verification and import target discovery.

use super::{MANIFEST_NAME, MAX_BYTES, MAX_ENTRIES, PResult, PackageError, export, util};
use crate::app::AppState;
use crate::model::{ImportTarget, Inspected, PackageManifest};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::{Read, Seek};
use std::path::Path;
use zip::ZipArchive;

/// A verified package: every entry is in the manifest and matches its digest.
#[cfg(test)]
pub(crate) struct Package {
    #[allow(dead_code)]
    pub(crate) manifest: PackageManifest,
    pub(crate) entries: BTreeMap<String, Vec<u8>>,
}

pub(crate) type Meta = BTreeMap<String, (u64, bool)>; // name -> (uncompressed size, regular file)

pub(crate) fn inspect_reader<R: Read + Seek>(state: &AppState, reader: R) -> PResult<Inspected> {
    let manifest = verify_manifest_only(reader)?;
    let targets = targets(state, &manifest)?;
    Ok(Inspected { manifest, targets })
}

pub(crate) fn open_archive_and_manifest<R: Read + Seek>(
    reader: R,
) -> PResult<(ZipArchive<R>, PackageManifest, Meta)> {
    let mut archive = ZipArchive::new(reader)
        .map_err(|err| PackageError::BadPackage(format!("not a zip file ({err})")))?;
    if archive.len() > MAX_ENTRIES {
        return Err(PackageError::BadPackage(format!(
            "{} entries, the limit is {MAX_ENTRIES}",
            archive.len()
        )));
    }
    let mut meta: Meta = BTreeMap::new();
    let mut folded = HashSet::new();
    let mut total = 0u64;
    for index in 0..archive.len() {
        let file = archive
            .by_index(index)
            .map_err(|err| PackageError::BadPackage(format!("cannot read an entry ({err})")))?;
        let name = file.name()?.into_owned();
        util::check_name(&name)?;
        if !file.is_file() {
            return Err(PackageError::BadPackage(format!(
                "{name} is not a regular file"
            )));
        }
        if !folded.insert(name.to_ascii_lowercase()) {
            return Err(PackageError::BadPackage(format!("{name} appears twice")));
        }
        total = total.saturating_add(file.size());
        if total > MAX_BYTES {
            return Err(PackageError::BadPackage(format!(
                "the files add up to more than {} MB",
                MAX_BYTES >> 20
            )));
        }
        meta.insert(name, (file.size(), file.is_file()));
    }
    if !meta.contains_key(MANIFEST_NAME) {
        return Err(PackageError::BadPackage(format!(
            "{MANIFEST_NAME} is missing"
        )));
    }
    let mut manifest_bytes = Vec::new();
    {
        let file = archive
            .by_name(MANIFEST_NAME)
            .map_err(|_| PackageError::BadPackage(format!("{MANIFEST_NAME} is missing")))?;
        file.take(4 << 20)
            .read_to_end(&mut manifest_bytes)
            .map_err(|err| PackageError::BadPackage(format!("{MANIFEST_NAME}: {err}")))?;
    }
    let manifest: PackageManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|err| PackageError::BadPackage(format!("{MANIFEST_NAME}: {err}")))?;
    check_manifest(&manifest, &meta)?;
    Ok((archive, manifest, meta))
}

/// Verify every entry's decompressed size and SHA-256 in one streaming O(1)-RAM pass,
/// returning only the verified manifest (used by `inspect` and `pending::list`).
pub(crate) fn verify_manifest_only<R: Read + Seek>(reader: R) -> PResult<PackageManifest> {
    let (mut archive, manifest, meta) = open_archive_and_manifest(reader)?;
    let wanted: BTreeMap<&str, &str> = manifest
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.sha256.as_str()))
        .collect();
    let mut buf = vec![0u8; 64 * 1024];
    for (name, (size, _)) in &meta {
        if name == MANIFEST_NAME {
            continue;
        }
        let file = archive
            .by_name(name)
            .map_err(|err| PackageError::BadPackage(format!("{name}: {err}")))?;
        let mut limited = file.take(size.saturating_add(1));
        let mut hash = Sha256::new();
        let mut count = 0u64;
        loop {
            let n = limited
                .read(&mut buf)
                .map_err(|err| PackageError::BadPackage(format!("{name}: {err}")))?;
            if n == 0 {
                break;
            }
            count = count.saturating_add(n as u64);
            hash.update(&buf[..n]);
        }
        if count != *size {
            return Err(PackageError::BadPackage(format!(
                "{name}: {count} bytes, the manifest says {size}"
            )));
        }
        let digest: String = hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let expected = wanted.get(name.as_str()).copied().unwrap_or("");
        if !digest.eq_ignore_ascii_case(expected) {
            return Err(PackageError::BadPackage(format!(
                "{name}: sha256 does not match the manifest"
            )));
        }
    }
    Ok(manifest)
}

/// Open, verify, and collect every non-manifest entry in a single decompression pass.
#[cfg(test)]
pub(crate) fn open_package<R: Read + Seek>(reader: R) -> PResult<Package> {
    let (mut archive, manifest, meta) = open_archive_and_manifest(reader)?;
    let entries = verify_and_collect(&mut archive, &manifest, &meta)?;
    Ok(Package { manifest, entries })
}

fn check_manifest(manifest: &PackageManifest, meta: &Meta) -> PResult<()> {
    if manifest.format != super::FORMAT {
        return Err(PackageError::BadPackage(format!(
            "format {} is not supported; this Carrel reads format {}",
            manifest.format,
            super::FORMAT
        )));
    }
    if !matches!(manifest.kind.as_str(), "course" | "lesson" | "exam") {
        return Err(PackageError::BadPackage(format!(
            "unknown kind {:?}",
            manifest.kind
        )));
    }
    if manifest.course.title.trim().is_empty() {
        return Err(PackageError::BadPackage(
            "the course has no title".to_owned(),
        ));
    }
    let lid = match manifest.kind.as_str() {
        "lesson" => {
            let Some(lid) = manifest.lesson.as_deref() else {
                return Err(PackageError::BadPackage(
                    "lesson id \"\" is not valid".to_owned(),
                ));
            };
            if !util::valid_lesson_id(lid) {
                return Err(PackageError::BadPackage(format!(
                    "lesson id {lid:?} is not valid"
                )));
            }
            lid
        }
        _ => {
            if manifest.lesson.is_some() {
                return Err(PackageError::BadPackage(
                    "only a lesson package names a lesson".to_owned(),
                ));
            }
            ""
        }
    };

    let mut listed = HashSet::new();
    for file in &manifest.files {
        util::check_name(&file.path)?;
        if !listed.insert(file.path.clone()) {
            return Err(PackageError::BadPackage(format!(
                "{} is listed twice",
                file.path
            )));
        }
        if !allowed_entry(&manifest.kind, lid, &file.path) {
            return Err(PackageError::BadPackage(format!(
                "{} is not part of a {} package",
                file.path, manifest.kind
            )));
        }
        let Some((size, _)) = meta.get(&file.path) else {
            return Err(PackageError::BadPackage(format!(
                "{} is listed but not in the package",
                file.path
            )));
        };
        if *size as i64 != file.size {
            return Err(PackageError::BadPackage(format!(
                "{}: {} bytes, the manifest says {}",
                file.path, size, file.size
            )));
        }
        if !util::valid_sha(&file.sha256) {
            return Err(PackageError::BadPackage(format!(
                "{}: sha256 is not a SHA-256 hex digest",
                file.path
            )));
        }
    }
    for name in meta.keys() {
        if name != MANIFEST_NAME && !listed.contains(name) {
            return Err(PackageError::BadPackage(format!(
                "{name} is in the package but not in the manifest"
            )));
        }
    }
    for pdf in &manifest.pdfs {
        if !util::valid_rel(&pdf.path) {
            return Err(PackageError::BadPackage(format!(
                "PDF path {:?} is not a relative path",
                pdf.path
            )));
        }
        if !util::valid_sha(&pdf.sha256) {
            return Err(PackageError::BadPackage(format!(
                "PDF {}: sha256 is not a SHA-256 hex digest",
                pdf.path
            )));
        }
    }
    let required: Vec<String> = match manifest.kind.as_str() {
        "course" => vec!["study/course.json".to_owned()],
        "lesson" => vec![
            format!("study/lessons/{lid}/lesson.json"),
            export::SHARED_FILES[0].to_owned(),
        ],
        _ => vec!["study/exam/bank.json".to_owned()],
    };
    for name in required {
        if !listed.contains(&name) {
            return Err(PackageError::BadPackage(format!("{name} is missing")));
        }
    }
    Ok(())
}

fn allowed_entry(kind: &str, lid: &str, name: &str) -> bool {
    if let Some(rel) = name.strip_prefix("study/") {
        return export::allowed(kind, lid, rel);
    }
    kind == "lesson" && export::SHARED_FILES.contains(&name)
}

#[cfg(test)]
fn verify_and_collect<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    manifest: &PackageManifest,
    meta: &Meta,
) -> PResult<BTreeMap<String, Vec<u8>>> {
    let wanted: BTreeMap<&str, &str> = manifest
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.sha256.as_str()))
        .collect();
    let mut entries = BTreeMap::new();
    for (name, (size, _)) in meta {
        if name == MANIFEST_NAME {
            continue;
        }
        let file = archive
            .by_name(name)
            .map_err(|err| PackageError::BadPackage(format!("{name}: {err}")))?;
        let mut data = Vec::new();
        file.take(size.saturating_add(1))
            .read_to_end(&mut data)
            .map_err(|err| PackageError::BadPackage(format!("{name}: {err}")))?;
        if data.len() as u64 != *size {
            return Err(PackageError::BadPackage(format!(
                "{name}: {} bytes, the manifest says {size}",
                data.len()
            )));
        }
        let expected = wanted.get(name.as_str()).copied().unwrap_or("");
        if !util::sha256_hex(&data).eq_ignore_ascii_case(expected) {
            return Err(PackageError::BadPackage(format!(
                "{name}: sha256 does not match the manifest"
            )));
        }
        entries.insert(name.clone(), data);
    }
    Ok(entries)
}

fn targets(state: &AppState, manifest: &PackageManifest) -> PResult<Vec<ImportTarget>> {
    let root = &super::root(state);
    let mut out = Vec::new();
    if manifest.kind == "course" {
        out.push(ImportTarget {
            target: "new".to_owned(),
            name: Some(util::unique_folder(
                root,
                &util::sanitize_name(&manifest.course.title),
            )?),
            possible: true,
            reason: None,
            lesson: None,
        });
    } else {
        out.push(ImportTarget {
            target: "new".to_owned(),
            name: None,
            possible: false,
            reason: Some(format!(
                "a {} package needs an existing course",
                manifest.kind
            )),
            lesson: None,
        });
    }

    let restricted = util::restricted_folders(root);
    let mut dirs: Vec<(String, std::path::PathBuf)> = Vec::new();
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if util::skip_dir(&name) || restricted.contains(&name.to_ascii_lowercase()) {
            continue;
        }
        dirs.push((name.clone(), util::jailed(root, &name)?));
    }
    dirs.sort_by(|a, b| a.0.cmp(&b.0));

    for (name, dir) in dirs {
        let course = util::is_course_dir(&dir);
        let possible = (manifest.kind == "course") != course;
        let mut target = ImportTarget {
            target: name,
            name: None,
            possible,
            reason: None,
            lesson: None,
        };
        match manifest.kind.as_str() {
            "course" if course => {
                target.reason =
                    Some("already a course; import a lesson or an exam package into it".to_owned());
            }
            "lesson" if course => {
                let lesson = manifest.lesson.clone().unwrap_or_default();
                let ids = syllabus_lesson_ids(&dir);
                let taken =
                    |id: &str| ids.contains(id) || dir.join("study/lessons").join(id).is_dir();
                if !taken(&lesson) {
                    target.lesson = Some(lesson);
                } else {
                    let base = format!("{lesson}-shared");
                    let mut free = base.clone();
                    for i in 2..=10_000 {
                        if !taken(&free) {
                            break;
                        }
                        free = format!("{base}-{i}");
                    }
                    target.lesson = Some(free.clone());
                    target.reason = Some(format!(
                        "the lesson id is taken; it will be imported as {free}"
                    ));
                }
            }
            _ => {
                if !course {
                    target.reason =
                        Some("not a course yet; a course package makes it one".to_owned());
                }
            }
        }
        out.push(target);
    }
    Ok(out)
}

pub(crate) fn syllabus_lesson_ids(course_dir: &Path) -> BTreeSet<String> {
    let Ok(Some(syllabus)) = util::read_object(&course_dir.join("study").join("syllabus.json"))
    else {
        return BTreeSet::new();
    };
    let mut out = BTreeSet::new();
    if let Some(modules) = syllabus.get("modules").and_then(Value::as_array) {
        for module in modules.iter().filter_map(Value::as_object) {
            if let Some(lessons) = module.get("lessons").and_then(Value::as_array) {
                for lesson in lessons.iter().filter_map(Value::as_object) {
                    let id = util::string_field(lesson, "id");
                    if !id.is_empty() {
                        out.insert(id);
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;

    fn make_zip(manifest_json: &str, entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut cursor);
            let opts = SimpleFileOptions::default();
            writer.start_file(MANIFEST_NAME, opts).unwrap();
            writer.write_all(manifest_json.as_bytes()).unwrap();
            for (name, data) in entries {
                writer.start_file(*name, opts).unwrap();
                writer.write_all(data).unwrap();
            }
            writer.finish().unwrap();
        }
        cursor.into_inner()
    }

    #[test]
    fn verify_manifest_only_and_open_package_validate_digests_and_sizes() {
        let course_json = br#"{"title":"Demo","languages":["en"],"primary_language":"en"}"#;
        let good_sha = util::sha256_hex(course_json);
        let good_manifest = serde_json::json!({
            "format": super::super::FORMAT,
            "kind": "course",
            "created": "2026-11-28T00:00:00Z",
            "carrel_version": "0.1.0",
            "course": { "title": "Demo", "languages": ["en"], "primary_language": "en" },
            "files": [{ "path": "study/course.json", "size": course_json.len(), "sha256": good_sha }],
            "pdfs": []
        })
        .to_string();

        let good_zip = make_zip(&good_manifest, &[("study/course.json", course_json)]);
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("demo.carrel");
        std::fs::write(&zip_path, &good_zip).unwrap();

        let m = verify_manifest_only(std::fs::File::open(&zip_path).unwrap()).unwrap();
        assert_eq!(m.course.title, "Demo");
        let pkg = open_package(std::fs::File::open(&zip_path).unwrap()).unwrap();
        assert_eq!(pkg.entries.get("study/course.json").unwrap(), course_json);
        assert!(!pkg.entries.contains_key(MANIFEST_NAME));

        // Corrupt digest rejected by both paths with exact error message.
        let bad_sha = "0".repeat(64);
        let bad_sha_manifest = good_manifest.replace(&good_sha, &bad_sha);
        let bad_sha_zip = make_zip(&bad_sha_manifest, &[("study/course.json", course_json)]);
        let err1 = verify_manifest_only(Cursor::new(&bad_sha_zip))
            .unwrap_err()
            .to_string();
        let err2 = open_package(Cursor::new(&bad_sha_zip))
            .err()
            .unwrap()
            .to_string();
        assert_eq!(
            err1,
            "bad package: study/course.json: sha256 does not match the manifest"
        );
        assert_eq!(err2, err1);

        // Size mismatch rejected with exact error message.
        let bad_size_manifest = good_manifest.replace(
            &format!("\"size\":{}", course_json.len()),
            &format!("\"size\":{}", course_json.len() + 5),
        );
        let bad_size_zip = make_zip(&bad_size_manifest, &[("study/course.json", course_json)]);
        let err3 = verify_manifest_only(Cursor::new(&bad_size_zip))
            .unwrap_err()
            .to_string();
        assert!(
            err3.contains("the manifest says"),
            "unexpected size error: {err3}"
        );
    }
}
