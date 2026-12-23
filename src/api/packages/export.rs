//! Build real `.carrel` zip packages from a course folder.

use super::{MANIFEST_NAME, PResult, PackageError, util};
use crate::app::AppState;
use crate::model::{PackageCourseInfo, PackageFile, PackageManifest, PackagePdf};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use tempfile::NamedTempFile;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const COURSE_FILES: [&str; 7] = [
    "course.json",
    "mission.md",
    "syllabus.json",
    "glossary.json",
    "resources.md",
    "materials.json",
    "exam/bank.json",
];
pub(crate) const SHARED_FILES: [&str; 3] = [
    "share/syllabus-entry.json",
    "share/glossary-part.json",
    "share/bank-part.json",
];

pub(crate) fn export(
    state: &AppState,
    id: &str,
    kind: &str,
    lesson_id: Option<&str>,
) -> PResult<(NamedTempFile, String)> {
    if !matches!(kind, "course" | "lesson" | "exam") {
        return Err(PackageError::BadRequest(
            "kind must be course, lesson or exam".to_owned(),
        ));
    }
    if !util::valid_course_id(id) {
        return Err(PackageError::NotFound("unknown course"));
    }
    let course = state
        .library()
        .course(id)?
        .ok_or(PackageError::NotFound("unknown course"))?;
    let course_dir = util::jailed(&super::root(state), id)?;
    if course.restricted
        || util::restricted_folders(&super::root(state)).contains(&id.to_ascii_lowercase())
    {
        return Err(PackageError::BadRequest(
            "restricted courses cannot be shared".to_owned(),
        ));
    }
    let study = util::jailed(&course_dir, "study")?;
    let lid = if kind == "lesson" {
        let lid = lesson_id.unwrap_or("");
        if !util::valid_lesson_id(lid) {
            return Err(PackageError::BadRequest(format!(
                "lesson id {lid:?} is not valid"
            )));
        }
        if !util::jailed(&study, &format!("lessons/{lid}/lesson.json"))?.is_file() {
            return Err(PackageError::NotFound("unknown lesson"));
        }
        Some(lid)
    } else {
        None
    };
    if kind == "exam" && !util::jailed(&study, "exam/bank.json")?.is_file() {
        return Err(PackageError::NotFound("exam bank is missing"));
    }

    let rels = collect(&study, kind, lid.unwrap_or(""))?;
    let temp = NamedTempFile::new()?;
    let mut writer = ZipWriter::new(temp);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut files = Vec::new();
    for rel in &rels {
        let name = format!("study/{rel}");
        let src_path = util::jailed(&study, rel)?;
        add_file(&mut writer, &options, &name, &src_path, &mut files)?;
    }
    if let Some(lid) = lid {
        for (name, data) in lesson_shared(&study, lid)? {
            add(&mut writer, &options, &name, &data, &mut files)?;
        }
    }

    let manifest = PackageManifest {
        format: super::FORMAT,
        kind: kind.to_owned(),
        carrel_version: state.version.clone(),
        created: util::now_iso(),
        course: PackageCourseInfo {
            title: course.title.clone(),
            short: optional(course.short),
            languages: course.languages,
            primary_language: course.primary_language,
            mode: course.mode,
            color: optional(course.color),
            icon: course.icon.filter(|v| !v.is_empty()),
        },
        lesson: lid.map(str::to_owned),
        files,
        pdfs: pdf_entries(&study),
    };
    let manifest_bytes = serde_json::to_vec(&manifest)?;
    add(
        &mut writer,
        &options,
        MANIFEST_NAME,
        &manifest_bytes,
        &mut Vec::new(),
    )?;
    let mut temp = writer.finish()?;
    temp.seek(SeekFrom::Start(0))?;
    let filename = file_name(&manifest);
    Ok((temp, filename))
}

fn optional(value: String) -> Option<String> {
    if value.is_empty() { None } else { Some(value) }
}

fn add_file(
    writer: &mut ZipWriter<NamedTempFile>,
    options: &SimpleFileOptions,
    name: &str,
    path: &Path,
    files: &mut Vec<PackageFile>,
) -> PResult<()> {
    let mut src = fs::File::open(path)?;
    writer.start_file(name, *options)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut size = 0i64;
    loop {
        let n = src.read(&mut buf)?;
        if n == 0 {
            break;
        }
        writer.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
        size = size.saturating_add(n as i64);
    }
    let sha256: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    files.push(PackageFile {
        path: name.to_owned(),
        sha256,
        size,
    });
    Ok(())
}

fn add(
    writer: &mut ZipWriter<NamedTempFile>,
    options: &SimpleFileOptions,
    name: &str,
    data: &[u8],
    files: &mut Vec<PackageFile>,
) -> PResult<()> {
    writer.start_file(name, *options)?;
    writer.write_all(data)?;
    files.push(PackageFile {
        path: name.to_owned(),
        sha256: util::sha256_hex(data),
        size: data.len() as i64,
    });
    Ok(())
}

fn file_name(manifest: &PackageManifest) -> String {
    let mut name = manifest.course.title.clone();
    if manifest.kind == "lesson"
        && let Some(lid) = &manifest.lesson
    {
        name.push_str(" - ");
        name.push_str(lid);
    }
    format!("{}.carrel", util::sanitize_name(&name))
}

/// Study files allowed in a package of kind, relative to study/, sorted.
fn collect(study: &Path, kind: &str, lid: &str) -> PResult<Vec<String>> {
    let mut out = Vec::new();
    walk(study, study, kind, lid, &mut out)?;
    out.sort();
    Ok(out)
}

fn walk(base: &Path, dir: &Path, kind: &str, lid: &str, out: &mut Vec<String>) -> PResult<()> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in entries.filter_map(Result::ok) {
        let Ok(kind_of_entry) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if kind_of_entry.is_dir() {
            walk(base, &path, kind, lid, out)?;
        } else if kind_of_entry.is_file()
            && let Ok(rel) = path.strip_prefix(base)
        {
            let rel = rel.to_string_lossy().replace('\\', "/");
            if allowed(kind, lid, &rel) {
                out.push(rel);
            }
        }
    }
    Ok(())
}

pub(crate) fn allowed(kind: &str, lid: &str, rel: &str) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    if parts.iter().any(|p| p.is_empty() || p.starts_with('.')) {
        return false;
    }
    match kind {
        "course" => {
            COURSE_FILES.contains(&rel)
                || in_dir(&parts, "reference")
                || in_dir(&parts, "digest")
                || lesson_file(&parts, "")
                || exam_diagram(&parts)
        }
        "lesson" => lesson_file(&parts, lid),
        "exam" => rel == "exam/bank.json" || rel == "syllabus.json" || exam_diagram(&parts),
        _ => false,
    }
}

fn in_dir(parts: &[&str], dir: &str) -> bool {
    parts.first() == Some(&dir) && parts.len() > 1
}

fn exam_diagram(parts: &[&str]) -> bool {
    parts.len() >= 3 && parts.first() == Some(&"exam") && parts.get(1) == Some(&"diagrams")
}

fn lesson_file(parts: &[&str], want: &str) -> bool {
    if parts.len() < 3 || parts.first() != Some(&"lessons") {
        return false;
    }
    if !want.is_empty() && parts.get(1) != Some(&want) {
        return false;
    }
    if parts.len() == 3 {
        return parts[2] == "lesson.json"
            || parts[2] == "lesson.fr.md"
            || parts[2] == "lesson.en.md";
    }
    parts.get(2) == Some(&"diagrams") && !parts.last().is_some_and(|last| last.starts_with("t-"))
}

fn pdf_entries(study: &Path) -> Vec<PackagePdf> {
    let Some(index) = util::read_object(&study.join("digest").join("index.json"))
        .ok()
        .flatten()
    else {
        return Vec::new();
    };
    let Some(files) = index.get("files").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (path, entry) in files {
        if !util::valid_rel(path) {
            continue;
        }
        let Some(entry) = entry.as_object() else {
            continue;
        };
        let sha256 = util::string_field(entry, "sha256");
        if sha256.is_empty() {
            continue;
        }
        out.push(PackagePdf {
            path: path.clone(),
            sha256,
            pages: entry.get("pages").and_then(Value::as_i64).unwrap_or(0),
        });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// The three `share/` files a lesson package carries besides its lesson files.
fn lesson_shared(study: &Path, lid: &str) -> PResult<Vec<(String, Vec<u8>)>> {
    let meta = util::read_object(&util::jailed(study, &format!("lessons/{lid}/lesson.json"))?)?
        .unwrap_or_default();
    Ok(vec![
        (
            SHARED_FILES[0].to_owned(),
            serde_json::to_vec(&syllabus_entry(study, lid, &meta)?)?,
        ),
        (
            SHARED_FILES[1].to_owned(),
            serde_json::to_vec(&glossary_part(study, lid)?)?,
        ),
        (
            SHARED_FILES[2].to_owned(),
            serde_json::to_vec(&bank_part(study, &meta)?)?,
        ),
    ])
}

fn syllabus_entry(study: &Path, lid: &str, meta: &Map<String, Value>) -> PResult<Value> {
    let exported = util::now_iso();
    let syllabus = util::read_object(&study.join("syllabus.json"))?.unwrap_or_default();
    if let Some(modules) = syllabus.get("modules").and_then(Value::as_array) {
        for module in modules.iter().filter_map(Value::as_object) {
            let Some(lessons) = module.get("lessons").and_then(Value::as_array) else {
                continue;
            };
            for raw in lessons {
                if raw
                    .as_object()
                    .is_some_and(|lesson| util::string_field(lesson, "id") == lid)
                {
                    return Ok(json!({
                        "module": {
                            "id": util::string_field(module, "id"),
                            "title": module.get("title").cloned().unwrap_or(Value::Null),
                        },
                        "lesson": raw,
                        "exported": exported,
                    }));
                }
            }
        }
    }
    let module_id = {
        let id = util::string_field(meta, "module");
        if id.is_empty() {
            "other".to_owned()
        } else {
            id
        }
    };
    let title = syllabus
        .get("modules")
        .and_then(Value::as_array)
        .and_then(|modules| {
            modules.iter().filter_map(Value::as_object).find_map(|m| {
                (util::string_field(m, "id") == module_id)
                    .then(|| m.get("title").cloned().unwrap_or(Value::Null))
            })
        })
        .unwrap_or_else(|| Value::String(module_id.clone()));
    Ok(json!({
        "module": {"id": module_id, "title": title},
        "lesson": {
            "id": lid,
            "title": meta.get("title").cloned().unwrap_or(Value::Null),
            "concepts": meta.get("concepts").cloned().unwrap_or(json!([])),
        },
        "exported": exported,
    }))
}

fn glossary_part(study: &Path, lid: &str) -> PResult<Value> {
    let glossary = util::read_object(&study.join("glossary.json"))?.unwrap_or_default();
    let terms = glossary
        .get("terms")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let picked: Vec<Value> = terms
        .iter()
        .filter(|term| {
            term.as_object().is_some_and(|t| {
                t.get("lessons")
                    .and_then(Value::as_array)
                    .is_some_and(|lessons| lessons.iter().any(|value| value.as_str() == Some(lid)))
            })
        })
        .cloned()
        .collect();
    let picked = if picked.is_empty() { terms } else { picked };
    Ok(json!({"terms": picked, "exported": util::now_iso()}))
}

fn bank_part(study: &Path, meta: &Map<String, Value>) -> PResult<Value> {
    let bank = util::read_object(&study.join("exam").join("bank.json"))?.unwrap_or_default();
    let wanted: BTreeSet<String> = meta
        .get("concepts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    let mut topics_used = BTreeSet::new();
    let concepts: Vec<Value> = bank
        .get("concepts")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|concept| {
            concept.as_object().is_some_and(|c| {
                let id = util::string_field(c, "id");
                if wanted.contains(&id) {
                    let topic = util::string_field(c, "topic");
                    if !topic.is_empty() {
                        topics_used.insert(topic);
                    }
                    true
                } else {
                    false
                }
            })
        })
        .collect();
    let topics: Vec<Value> = bank
        .get("topics")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|topic| {
            topic
                .as_object()
                .is_some_and(|t| topics_used.contains(&util::string_field(t, "id")))
        })
        .collect();
    Ok(json!({
        "course": bank.get("course").cloned().unwrap_or(Value::Null),
        "version": bank.get("version").cloned().unwrap_or(Value::Null),
        "topics": topics,
        "concepts": concepts,
        "exported": util::now_iso(),
    }))
}
