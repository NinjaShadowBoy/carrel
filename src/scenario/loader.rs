//! Safe, symlink-rejecting scenario loader and lister.

use super::types::{
    FORBIDDEN_DIRS, GradingSpec, LoadedScenario, MAX_SCENARIO_BYTES, ScenarioError, ScenarioMeta,
    ScenarioPublicView, ScenarioSummary,
};
use crate::fsutil;
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Ensure `path` is not a symlink (when it exists) and return whether it exists.
fn ensure_not_symlink(path: &Path) -> Result<Option<fs::Metadata>, ScenarioError> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(ScenarioError::SymlinkForbidden(path.display().to_string()));
            }
            Ok(Some(meta))
        }
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(ScenarioError::Io {
            path: path.to_path_buf(),
            source: err,
        }),
    }
}

fn resolve_scenarios_root(course_study: &Path) -> Result<Option<PathBuf>, ScenarioError> {
    let scenarios_dir = course_study.join("scenarios");
    let Some(meta) = ensure_not_symlink(&scenarios_dir)? else {
        return Ok(None);
    };
    if !meta.is_dir() {
        return Err(ScenarioError::UnsafePath(format!(
            "{} is not a directory",
            scenarios_dir.display()
        )));
    }
    Ok(Some(scenarios_dir))
}

fn resolve_scenario_dir(course_study: &Path, id: &str) -> Result<PathBuf, ScenarioError> {
    if !fsutil::valid_name(id) {
        return Err(ScenarioError::InvalidId(id.to_owned()));
    }
    let Some(scenarios_dir) = resolve_scenarios_root(course_study)? else {
        return Err(ScenarioError::NotFound(id.to_owned()));
    };
    let candidate = scenarios_dir.join(id);
    let Some(meta) = ensure_not_symlink(&candidate)? else {
        return Err(ScenarioError::NotFound(id.to_owned()));
    };
    if !meta.is_dir() {
        return Err(ScenarioError::NotFound(id.to_owned()));
    }
    let joined = fsutil::safe_join(&scenarios_dir, id)?;
    Ok(joined)
}

fn add_bytes(total: &mut u64, delta: u64, limit: u64) -> Result<(), ScenarioError> {
    *total = total.saturating_add(delta);
    if *total > limit {
        return Err(ScenarioError::SizeLimitExceeded {
            total: *total,
            limit,
        });
    }
    Ok(())
}

fn read_checked_text(
    path: &Path,
    total_bytes: &mut u64,
    limit: u64,
) -> Result<String, ScenarioError> {
    let Some(meta) = ensure_not_symlink(path)? else {
        return Err(ScenarioError::NotFound(path.display().to_string()));
    };
    if !meta.is_file() {
        return Err(ScenarioError::UnsafePath(format!(
            "{} is not a regular file",
            path.display()
        )));
    }
    add_bytes(total_bytes, meta.len(), limit)?;
    let bytes = fs::read(path).map_err(|source| ScenarioError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let text = String::from_utf8(fsutil::strip_bom(&bytes).to_vec()).map_err(|e| {
        ScenarioError::UnsafePath(format!("non-UTF-8 text in {}: {e}", path.display()))
    })?;
    Ok(text)
}

fn validate_dep_volume_path(raw: &str) -> Result<(), ScenarioError> {
    if raw.is_empty() || raw.contains(':') || raw.chars().any(char::is_control) {
        return Err(ScenarioError::InvalidMeta(format!(
            "invalid dep_volume_path '{raw}'"
        )));
    }
    let normalized = raw.replace('\\', "/");
    let stripped = normalized.strip_prefix('/').unwrap_or(&normalized);
    if stripped.is_empty() {
        return Err(ScenarioError::InvalidMeta(
            "dep_volume_path cannot be root '/'".to_owned(),
        ));
    }
    fsutil::check_rel(stripped)
        .map_err(|_| ScenarioError::InvalidMeta(format!("invalid dep_volume_path '{raw}'")))?;
    Ok(())
}

fn validate_meta(expected_id: &str, meta: &ScenarioMeta) -> Result<(), ScenarioError> {
    if meta.id != expected_id {
        return Err(ScenarioError::InvalidMeta(format!(
            "manifest id '{}' does not match directory '{}'",
            meta.id, expected_id
        )));
    }
    if meta.preset.trim().is_empty() {
        return Err(ScenarioError::InvalidMeta(
            "preset must not be empty".to_owned(),
        ));
    }
    if let Some(preview) = &meta.preview
        && preview.port == 0
    {
        return Err(ScenarioError::InvalidMeta(
            "preview.port must be between 1 and 65535".to_owned(),
        ));
    }
    if let Some(dep_path) = &meta.dep_volume_path {
        validate_dep_volume_path(dep_path)?;
    }
    Ok(())
}

fn walk_checked_dir(
    root: &Path,
    total_bytes: &mut u64,
    limit: u64,
) -> Result<Vec<String>, ScenarioError> {
    let Some(root_meta) = ensure_not_symlink(root)? else {
        return Ok(Vec::new());
    };
    if !root_meta.is_dir() {
        return Err(ScenarioError::UnsafePath(format!(
            "{} is not a directory",
            root.display()
        )));
    }

    fn walk(
        dir: &Path,
        prefix: &str,
        files: &mut Vec<String>,
        total_bytes: &mut u64,
        limit: u64,
    ) -> Result<(), ScenarioError> {
        let entries = fs::read_dir(dir).map_err(|source| ScenarioError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        for entry in entries {
            let entry = entry.map_err(|source| ScenarioError::Io {
                path: dir.to_path_buf(),
                source,
            })?;
            let path = entry.path();
            let ft = entry.file_type().map_err(|source| ScenarioError::Io {
                path: path.clone(),
                source,
            })?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };

            if ft.is_symlink() {
                return Err(ScenarioError::SymlinkForbidden(rel));
            }
            if ft.is_dir() {
                if FORBIDDEN_DIRS.contains(&name.as_str()) {
                    return Err(ScenarioError::ForbiddenDirectory {
                        path: rel,
                        dir: name,
                    });
                }
                walk(&path, &rel, files, total_bytes, limit)?;
            } else if ft.is_file() {
                let meta = entry.metadata().map_err(|source| ScenarioError::Io {
                    path: path.clone(),
                    source,
                })?;
                add_bytes(total_bytes, meta.len(), limit)?;
                files.push(rel);
            } else {
                return Err(ScenarioError::UnsafePath(format!(
                    "unsupported file type at '{rel}'"
                )));
            }
        }
        Ok(())
    }

    let mut files = Vec::new();
    walk(root, "", &mut files, total_bytes, limit)?;
    files.sort();
    Ok(files)
}

fn load_tickets(
    scenario_dir: &Path,
    total_bytes: &mut u64,
    limit: u64,
) -> Result<BTreeMap<String, String>, ScenarioError> {
    let mut tickets = BTreeMap::new();
    let entries = fs::read_dir(scenario_dir).map_err(|source| ScenarioError::Io {
        path: scenario_dir.to_path_buf(),
        source,
    })?;
    for entry in entries {
        let entry = entry.map_err(|source| ScenarioError::Io {
            path: scenario_dir.to_path_buf(),
            source,
        })?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let lang = if name == "ticket.md" {
            Some("default")
        } else {
            name.strip_prefix("ticket.")
                .and_then(|s| s.strip_suffix(".md"))
                .filter(|s| !s.is_empty() && fsutil::valid_name(s))
        };
        let Some(lang) = lang else {
            continue;
        };
        let path = entry.path();
        let content = read_checked_text(&path, total_bytes, limit)?;
        tickets.insert(lang.to_owned(), content);
    }
    Ok(tickets)
}

fn load_public_inner(
    scenario_dir: &Path,
    id: &str,
    total_bytes: &mut u64,
    limit: u64,
) -> Result<ScenarioPublicView, ScenarioError> {
    let meta_path = scenario_dir.join("scenario.json");
    let raw_meta = read_checked_text(&meta_path, total_bytes, limit)?;
    let meta: ScenarioMeta =
        serde_json::from_str(&raw_meta).map_err(|source| ScenarioError::Json {
            path: meta_path,
            source,
        })?;
    validate_meta(id, &meta)?;

    let tickets = load_tickets(scenario_dir, total_bytes, limit)?;
    let repo_files = walk_checked_dir(&scenario_dir.join("repo"), total_bytes, limit)?;
    let public_test_files =
        walk_checked_dir(&scenario_dir.join("public_tests"), total_bytes, limit)?;
    let attachments = walk_checked_dir(&scenario_dir.join("attachments"), total_bytes, limit)?;

    Ok(ScenarioPublicView {
        meta,
        tickets,
        repo_files,
        public_test_files,
        attachments,
    })
}

/// Load only the learner-visible scenario view. Never inspects or reads `private/`.
pub fn load_public_scenario(
    course_study: &Path,
    id: &str,
) -> Result<ScenarioPublicView, ScenarioError> {
    let scenario_dir = resolve_scenario_dir(course_study, id)?;
    let mut total_bytes = 0u64;
    load_public_inner(&scenario_dir, id, &mut total_bytes, MAX_SCENARIO_BYTES)
}

/// Load the full scenario including `private/grading.json`, `private/oracle.patch`,
/// and `private/hidden_tests/`. Strictly for authoring checks and clean-room grading.
pub fn load_full_scenario(course_study: &Path, id: &str) -> Result<LoadedScenario, ScenarioError> {
    let scenario_dir = resolve_scenario_dir(course_study, id)?;
    let mut total_bytes = 0u64;
    let public = load_public_inner(&scenario_dir, id, &mut total_bytes, MAX_SCENARIO_BYTES)?;

    let private_dir = scenario_dir.join("private");
    let Some(private_meta) = ensure_not_symlink(&private_dir)? else {
        return Err(ScenarioError::InvalidGrading(
            "missing private/ directory".to_owned(),
        ));
    };
    if !private_meta.is_dir() {
        return Err(ScenarioError::UnsafePath(
            "private/ is not a directory".to_owned(),
        ));
    }

    // Validate the entire private/ tree for symlinks, forbidden dirs, and size cap.
    let mut private_scan_bytes = total_bytes;
    let _private_files =
        walk_checked_dir(&private_dir, &mut private_scan_bytes, MAX_SCENARIO_BYTES)?;

    let grading_path = private_dir.join("grading.json");
    let grading_raw = read_checked_text(&grading_path, &mut total_bytes, MAX_SCENARIO_BYTES)?;
    let grading: GradingSpec =
        serde_json::from_str(&grading_raw).map_err(|source| ScenarioError::Json {
            path: grading_path,
            source,
        })?;

    let oracle_path = private_dir.join("oracle.patch");
    let oracle_patch = if ensure_not_symlink(&oracle_path)?.is_some() {
        Some(read_checked_text(
            &oracle_path,
            &mut total_bytes,
            MAX_SCENARIO_BYTES,
        )?)
    } else {
        None
    };

    let hidden_test_files = walk_checked_dir(
        &private_dir.join("hidden_tests"),
        &mut total_bytes,
        MAX_SCENARIO_BYTES,
    )?;

    Ok(LoadedScenario {
        public,
        grading,
        oracle_patch,
        hidden_test_files,
        root_dir: scenario_dir,
    })
}

/// List scenario summaries under `<course_study>/scenarios/`, reading only `scenario.json`.
pub fn list_scenarios(course_study: &Path) -> Result<Vec<ScenarioSummary>, ScenarioError> {
    let Some(scenarios_dir) = resolve_scenarios_root(course_study)? else {
        return Ok(Vec::new());
    };
    let mut summaries = Vec::new();
    let entries = fs::read_dir(&scenarios_dir).map_err(|source| ScenarioError::Io {
        path: scenarios_dir.clone(),
        source,
    })?;
    for entry in entries {
        let entry = entry.map_err(|source| ScenarioError::Io {
            path: scenarios_dir.clone(),
            source,
        })?;
        let ft = entry.file_type().map_err(|source| ScenarioError::Io {
            path: entry.path(),
            source,
        })?;
        if ft.is_symlink() || !ft.is_dir() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().into_owned();
        if !fsutil::valid_name(&id) {
            continue;
        }
        let meta_path = entry.path().join("scenario.json");
        let mut total = 0u64;
        let Ok(raw) = read_checked_text(&meta_path, &mut total, MAX_SCENARIO_BYTES) else {
            continue;
        };
        let meta: ScenarioMeta =
            serde_json::from_str(&raw).map_err(|source| ScenarioError::Json {
                path: meta_path,
                source,
            })?;
        validate_meta(&id, &meta)?;
        summaries.push(ScenarioSummary::from(&meta));
    }
    summaries.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(summaries)
}
