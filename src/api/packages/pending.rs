//! Scan for dropped `.carrel` files and import one.

use super::inspect;
use super::{PResult, PackageError, root, util};
use crate::app::AppState;
use crate::model::{PendingImportRequest, PendingPackage};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) fn list(state: &AppState) -> PResult<Vec<PendingPackage>> {
    let root = &root(state);
    let restricted = util::restricted_folders(root);
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if !kind.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if util::skip_dir(&name) || restricted.contains(&name.to_ascii_lowercase()) {
                continue;
            }
            dirs.push(util::jailed(root, &name)?);
        }
    }
    for dir in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if !kind.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if !util::is_package_name(&name) {
                continue;
            }
            let rel = if dir == *root {
                name.clone()
            } else {
                let folder = dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
                format!("{folder}/{name}")
            };
            if !seen.insert(rel.clone()) {
                continue;
            }
            let path = util::jailed(&dir, &name)?;
            let size = fs::metadata(&path).map(|m| m.len() as i64).unwrap_or(0);
            let mut item = PendingPackage {
                path: rel,
                name,
                size,
                ..PendingPackage::default()
            };
            match fs::File::open(&path) {
                Ok(file) => match inspect::verify_manifest_only(file) {
                    Ok(manifest) => {
                        item.kind = Some(manifest.kind);
                        item.title = Some(manifest.course.title);
                        item.lesson = manifest.lesson;
                        item.created = Some(manifest.created);
                        item.carrel_version = Some(manifest.carrel_version);
                    }
                    Err(err) => item.error = Some(err.to_string()),
                },
                Err(err) => item.error = Some(err.to_string()),
            }
            out.push(item);
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

pub(crate) fn import_pending(
    state: &AppState,
    input: &PendingImportRequest,
) -> PResult<crate::model::ImportResult> {
    if !util::valid_rel(&input.path) || input.path.contains(['\\', ':']) {
        return Err(PackageError::BadRequest(format!(
            "package path {:?} is not relative",
            input.path
        )));
    }
    let root = &root(state);
    let restricted = util::restricted_folders(root);
    let mut components = input.path.split('/');
    let first = components.next().unwrap_or("");
    if restricted.contains(&first.to_ascii_lowercase()) || util::skip_dir(first) {
        return Err(PackageError::BadRequest(
            "the package is in a restricted folder".to_owned(),
        ));
    }
    let path = jailed_rel(root, &input.path)?;
    if path.is_symlink()
        || !path.is_file()
        || !util::is_package_name(path.file_name().and_then(|n| n.to_str()).unwrap_or(""))
    {
        return Err(PackageError::BadRequest(
            "no pending package at that path".to_owned(),
        ));
    }
    let request = super::Input {
        target: input.target.clone(),
        name: input.name.clone(),
        overwrite: input.overwrite,
    };
    // Close the file handle before `mark_imported` renames it (required on Windows).
    let mut result = {
        let file = fs::File::open(&path)?;
        super::import::import_reader(state, &request, file)?
    };
    result.marked = Some(mark_imported(&path, &input.path)?);
    Ok(result)
}

fn jailed_rel(base: &Path, rel: &str) -> PResult<PathBuf> {
    let mut path = base.to_path_buf();
    for part in rel.split('/') {
        path = util::jailed(&path, part)?;
    }
    Ok(path)
}

/// Rename `<name>.carrel` to `<name>.carrel.imported`, then `-2`, `-3`, ...
fn mark_imported(path: &Path, rel: &str) -> PResult<String> {
    let (prefix, file_name) = match rel.rsplit_once('/') {
        Some((parent, name)) => (format!("{parent}/"), name),
        None => (String::new(), rel),
    };
    let base = file_name.strip_suffix(".carrel").unwrap_or(file_name);
    let parent = path.parent().unwrap_or(path);
    for i in 1..=10_000 {
        let suffix = if i == 1 {
            String::new()
        } else {
            format!("-{i}")
        };
        let candidate = format!("{base}{suffix}.carrel.imported");
        let dest = util::jailed(parent, &candidate)?;
        if fs::symlink_metadata(&dest).is_err() {
            fs::rename(path, &dest)?;
            return Ok(format!("{prefix}{candidate}"));
        }
    }
    Err(PackageError::BadRequest(
        "no free imported name for that package".to_owned(),
    ))
}
