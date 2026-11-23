//! GET /api/courses/{id}/offline: a phone's reading list.

use super::{PResult, PackageError, root, util};
use crate::app::AppState;
use crate::model::{OfflineLesson, OfflineManifest, RefSheet};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const IMAGE_EXTENSIONS: [&str; 6] = [".svg", ".png", ".jpg", ".jpeg", ".gif", ".webp"];

pub(crate) fn offline(state: &AppState, id: &str) -> PResult<OfflineManifest> {
    if !util::valid_course_id(id) {
        return Err(PackageError::NotFound("unknown course"));
    }
    let course = state
        .library()
        .course(id)?
        .ok_or(PackageError::NotFound("unknown course"))?;
    let course_dir = util::jailed(root(state), id)?;
    let study = util::jailed(&course_dir, "study")?;
    let lessons_dir = util::jailed(&study, "lessons")?;

    let mut lessons = Vec::new();
    if let Ok(entries) = fs::read_dir(&lessons_dir) {
        let mut ids: Vec<String> = entries
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| util::valid_lesson_id(name))
            .collect();
        ids.sort();
        for lid in ids {
            let dir = util::jailed(&lessons_dir, &lid)?;
            let written = fs::read_dir(&dir).is_ok_and(|entries| {
                entries.filter_map(Result::ok).any(|e| {
                    e.file_type().is_ok_and(|t| t.is_file())
                        && e.file_name().to_string_lossy().starts_with("lesson.")
                        && e.file_name().to_string_lossy().ends_with(".md")
                })
            });
            if !written {
                continue;
            }
            let mut assets = Vec::new();
            collect_images(&dir, &dir, &mut assets)?;
            assets.sort();
            lessons.push(OfflineLesson { id: lid, assets });
        }
    }

    Ok(OfflineManifest {
        langs: course.languages,
        lessons,
        references: references(&study, &course.primary_language)?,
    })
}

fn collect_images(dir: &Path, lesson_dir: &Path, out: &mut Vec<String>) -> PResult<()> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in entries.filter_map(Result::ok) {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if kind.is_dir() {
            collect_images(&path, lesson_dir, out)?;
        } else if kind.is_file() {
            let lower = name.to_ascii_lowercase();
            if IMAGE_EXTENSIONS.iter().any(|ext| lower.ends_with(ext))
                && let Ok(rel) = path.strip_prefix(lesson_dir)
            {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    Ok(())
}

fn references(study: &Path, primary: &str) -> PResult<Vec<RefSheet>> {
    let dir = util::jailed(study, "reference")?;
    let mut by_slug: BTreeMap<String, RefSheet> = BTreeMap::new();
    let Ok(entries) = fs::read_dir(&dir) else {
        return Ok(Vec::new());
    };
    for entry in entries.filter_map(Result::ok) {
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(stem) = name.strip_suffix(".md") else {
            continue;
        };
        let Some((slug, lang)) = stem
            .strip_suffix(".fr")
            .map(|slug| (slug, "fr"))
            .or_else(|| stem.strip_suffix(".en").map(|slug| (slug, "en")))
        else {
            continue;
        };
        let sheet = by_slug.entry(slug.to_owned()).or_insert_with(|| RefSheet {
            slug: slug.to_owned(),
            title: String::new(),
            langs: Vec::new(),
        });
        sheet.langs.push(lang.to_owned());
        let heading = util::first_heading(&util::read_text(&entry.path()));
        if !heading.is_empty() && (sheet.title.is_empty() || lang == primary) {
            sheet.title = heading;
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
