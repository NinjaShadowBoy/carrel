//! Hybrid host workspace materialization, isolated dev-container argv generation,
//! preview URL formatting, and optional `.devcontainer/devcontainer.json` export.

use crate::fsutil;
use crate::scenario::{FORBIDDEN_DIRS, MAX_SCENARIO_BYTES, ScenarioError, ScenarioMeta};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum WorkspaceError {
    #[error("invalid workspace session id '{0}'")]
    InvalidSessionId(String),
    #[error("unsafe workspace path: {0}")]
    UnsafePath(String),
    #[error("symlinks are forbidden in workspaces: {0}")]
    SymlinkForbidden(String),
    #[error("forbidden directory '{dir}' found at '{path}'")]
    ForbiddenDirectory { path: String, dir: String },
    #[error("invalid port configuration: {0}")]
    InvalidPort(String),
    #[error("invalid container config: {0}")]
    InvalidConfig(String),
    #[error("workspace size ({total} bytes) exceeds {limit}-byte limit")]
    SizeLimitExceeded { total: u64, limit: u64 },
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error(transparent)]
    Fs(#[from] crate::fsutil::FsError),
    #[error(transparent)]
    Scenario(#[from] ScenarioError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterializedWorkspace {
    pub session_id: String,
    pub root_dir: PathBuf,
    pub repo_dir: PathBuf,
    pub copied_files: Vec<String>,
    pub total_bytes: u64,
}

fn is_windows_reserved_name(name: &str) -> bool {
    let trimmed = name.trim_end_matches([' ', '.']);
    let stem = trimmed.split('.').next().unwrap_or(trimmed);
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Normalize a canonicalized host path for OCI `-v <host>:/work` bind mounts on
/// Linux, macOS, and Windows (stripping `\\?\` verbatim prefixes and allowing a
/// single Windows drive-letter colon at index 1 while rejecting all other colons).
pub fn format_host_bind_path(canon: &Path) -> Result<String, WorkspaceError> {
    let raw = canon.to_string_lossy();
    let stripped = if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!("//{}", unc.replace('\\', "/"))
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.replace('\\', "/")
    } else {
        raw.replace('\\', "/")
    };

    if stripped.is_empty() || stripped.chars().any(char::is_control) {
        return Err(WorkspaceError::UnsafePath(
            "workspace path is empty or contains control characters".to_owned(),
        ));
    }

    let bytes = stripped.as_bytes();
    let has_drive_prefix =
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'/';
    let rest_after_drive = if has_drive_prefix {
        &stripped[2..]
    } else {
        stripped.as_str()
    };
    if rest_after_drive.contains(':') {
        return Err(WorkspaceError::UnsafePath(
            "workspace path must not contain ':' (outside a Windows drive prefix)".to_owned(),
        ));
    }
    Ok(stripped)
}

fn ensure_not_symlink(path: &Path) -> Result<Option<fs::Metadata>, WorkspaceError> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(WorkspaceError::SymlinkForbidden(path.display().to_string()));
            }
            Ok(Some(meta))
        }
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(WorkspaceError::Io {
            path: path.to_path_buf(),
            source: err,
        }),
    }
}

fn is_ticket_filename(name: &str) -> bool {
    if name == "ticket.md" {
        return true;
    }
    name.strip_prefix("ticket.")
        .and_then(|s| s.strip_suffix(".md"))
        .is_some_and(|lang| !lang.is_empty() && fsutil::valid_name(lang))
}

fn copy_dir_checked(
    src: &Path,
    dst: &Path,
    rel_root: &str,
    copied: &mut Vec<String>,
    total_bytes: &mut u64,
    limit: u64,
) -> Result<(), WorkspaceError> {
    let entries = fs::read_dir(src).map_err(|source| WorkspaceError::Io {
        path: src.to_path_buf(),
        source,
    })?;
    fs::create_dir_all(dst).map_err(|source| WorkspaceError::Io {
        path: dst.to_path_buf(),
        source,
    })?;

    for entry in entries {
        let entry = entry.map_err(|source| WorkspaceError::Io {
            path: src.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = format!("{rel_root}/{name}");
        let ft = entry.file_type().map_err(|source| WorkspaceError::Io {
            path: path.clone(),
            source,
        })?;

        if ft.is_symlink() {
            return Err(WorkspaceError::SymlinkForbidden(rel));
        }
        if is_windows_reserved_name(&name) {
            return Err(WorkspaceError::UnsafePath(format!(
                "Windows reserved filename forbidden at '{rel}'"
            )));
        }
        if name.ends_with('.') || name.ends_with(' ') {
            return Err(WorkspaceError::UnsafePath(format!(
                "trailing dot or space forbidden at '{rel}'"
            )));
        }
        let target = dst.join(&name);
        if ft.is_dir() {
            if FORBIDDEN_DIRS.contains(&name.as_str()) {
                return Err(WorkspaceError::ForbiddenDirectory {
                    path: rel,
                    dir: name,
                });
            }
            copy_dir_checked(&path, &target, &rel, copied, total_bytes, limit)?;
        } else if ft.is_file() {
            let meta = entry.metadata().map_err(|source| WorkspaceError::Io {
                path: path.clone(),
                source,
            })?;
            *total_bytes = total_bytes.saturating_add(meta.len());
            if *total_bytes > limit {
                return Err(WorkspaceError::SizeLimitExceeded {
                    total: *total_bytes,
                    limit,
                });
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|source| WorkspaceError::Io {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
            fs::copy(&path, &target).map_err(|source| WorkspaceError::Io {
                path: target,
                source,
            })?;
            copied.push(rel);
        } else {
            return Err(WorkspaceError::UnsafePath(format!(
                "unsupported file type at '{rel}'"
            )));
        }
    }
    Ok(())
}

/// Copy ONLY `repo/`, `public_tests/`, `ticket.*.md` (and `ticket.md`), and `attachments/`
/// into `<workspace_root>/<session_id>/`. Never inspects or copies `private/`.
pub fn materialize_workspace(
    scenario_dir: &Path,
    workspace_root: &Path,
    session_id: &str,
) -> Result<MaterializedWorkspace, WorkspaceError> {
    if !fsutil::valid_name(session_id)
        || is_windows_reserved_name(session_id)
        || session_id.ends_with('.')
        || session_id.ends_with(' ')
    {
        return Err(WorkspaceError::InvalidSessionId(session_id.to_owned()));
    }
    let Some(src_meta) = ensure_not_symlink(scenario_dir)? else {
        return Err(WorkspaceError::UnsafePath(format!(
            "scenario directory does not exist: {}",
            scenario_dir.display()
        )));
    };
    if !src_meta.is_dir() {
        return Err(WorkspaceError::UnsafePath(format!(
            "scenario path is not a directory: {}",
            scenario_dir.display()
        )));
    }
    if let Some(root_meta) = ensure_not_symlink(workspace_root)?
        && !root_meta.is_dir()
    {
        return Err(WorkspaceError::UnsafePath(format!(
            "workspace root is not a directory: {}",
            workspace_root.display()
        )));
    }
    fs::create_dir_all(workspace_root).map_err(|source| WorkspaceError::Io {
        path: workspace_root.to_path_buf(),
        source,
    })?;

    let raw_dest = workspace_root.join(session_id);
    ensure_not_symlink(&raw_dest)?;
    let dest = fsutil::safe_join(workspace_root, session_id)?;
    fs::create_dir_all(&dest).map_err(|source| WorkspaceError::Io {
        path: dest.clone(),
        source,
    })?;

    let mut copied_files = Vec::new();
    let mut total_bytes = 0u64;

    // Require repo/ directory to exist and be non-symlink.
    let src_repo = scenario_dir.join("repo");
    let Some(repo_meta) = ensure_not_symlink(&src_repo)? else {
        return Err(WorkspaceError::UnsafePath(format!(
            "missing repo/ directory in {}",
            scenario_dir.display()
        )));
    };
    if !repo_meta.is_dir() {
        return Err(WorkspaceError::UnsafePath(
            "repo/ is not a directory".to_owned(),
        ));
    }
    copy_dir_checked(
        &src_repo,
        &dest.join("repo"),
        "repo",
        &mut copied_files,
        &mut total_bytes,
        MAX_SCENARIO_BYTES,
    )?;

    // Optional public_tests/ and attachments/.
    for subdir in ["public_tests", "attachments"] {
        let src_sub = scenario_dir.join(subdir);
        if let Some(meta) = ensure_not_symlink(&src_sub)? {
            if !meta.is_dir() {
                return Err(WorkspaceError::UnsafePath(format!(
                    "{subdir}/ is not a directory"
                )));
            }
            copy_dir_checked(
                &src_sub,
                &dest.join(subdir),
                subdir,
                &mut copied_files,
                &mut total_bytes,
                MAX_SCENARIO_BYTES,
            )?;
        }
    }

    // Copy only top-level ticket.*.md / ticket.md files.
    for entry in fs::read_dir(scenario_dir).map_err(|source| WorkspaceError::Io {
        path: scenario_dir.to_path_buf(),
        source,
    })? {
        let entry = entry.map_err(|source| WorkspaceError::Io {
            path: scenario_dir.to_path_buf(),
            source,
        })?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_ticket_filename(&name) {
            continue;
        }
        let path = entry.path();
        let meta = ensure_not_symlink(&path)?.ok_or_else(|| WorkspaceError::Io {
            path: path.clone(),
            source: std::io::Error::from(ErrorKind::NotFound),
        })?;
        if !meta.is_file() {
            return Err(WorkspaceError::UnsafePath(format!(
                "ticket '{name}' is not a regular file"
            )));
        }
        total_bytes = total_bytes.saturating_add(meta.len());
        if total_bytes > MAX_SCENARIO_BYTES {
            return Err(WorkspaceError::SizeLimitExceeded {
                total: total_bytes,
                limit: MAX_SCENARIO_BYTES,
            });
        }
        let target = dest.join(&name);
        fs::copy(&path, &target).map_err(|source| WorkspaceError::Io {
            path: target,
            source,
        })?;
        copied_files.push(name);
    }

    copied_files.sort();
    Ok(MaterializedWorkspace {
        session_id: session_id.to_owned(),
        repo_dir: dest.join("repo"),
        root_dir: dest,
        copied_files,
        total_bytes,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepVolumeMount {
    /// Named OCI volume (never a host bind path).
    pub name: String,
    /// Container mount target (relative to `/work` or absolute under `/work/`).
    pub container_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DevContainerOptions {
    pub runtime: String,
    pub container_name: String,
    pub image: String,
    pub workspace_dir: PathBuf,
    pub host_port: Option<u16>,
    pub container_port: Option<u16>,
    pub dep_volume: Option<DepVolumeMount>,
    pub memory: String,
    pub cpus: String,
    pub pids_limit: u32,
    pub podman_selinux: bool,
    pub is_rootless_podman: bool,
    pub use_polling: bool,
    pub allow_network_for_setup: bool,
    pub command: Vec<String>,
}

impl DevContainerOptions {
    pub fn new(
        runtime: impl Into<String>,
        container_name: impl Into<String>,
        image: impl Into<String>,
        workspace_dir: PathBuf,
    ) -> Self {
        Self {
            runtime: runtime.into(),
            container_name: container_name.into(),
            image: image.into(),
            workspace_dir,
            host_port: None,
            container_port: None,
            dep_volume: None,
            memory: "512m".to_owned(),
            cpus: "1.0".to_owned(),
            pids_limit: 128,
            podman_selinux: false,
            is_rootless_podman: false,
            use_polling: false,
            allow_network_for_setup: false,
            command: Vec::new(),
        }
    }
}

fn normalize_dep_mount_path(raw: &str) -> Result<String, WorkspaceError> {
    if raw.is_empty() || raw.contains(':') || raw.chars().any(char::is_control) {
        return Err(WorkspaceError::InvalidConfig(format!(
            "invalid dep volume container path '{raw}'"
        )));
    }
    let normalized = raw.replace('\\', "/");
    let rel = if let Some(after_work) = normalized.strip_prefix("/work/") {
        after_work
    } else if normalized == "/work" || normalized.starts_with('/') {
        return Err(WorkspaceError::InvalidConfig(format!(
            "dep volume path '{raw}' must be relative or strictly under /work/"
        )));
    } else {
        normalized.as_str()
    };
    if rel.is_empty() {
        return Err(WorkspaceError::InvalidConfig(
            "dep volume path cannot be empty".to_owned(),
        ));
    }
    fsutil::check_rel(rel)
        .map_err(|_| WorkspaceError::InvalidConfig(format!("unsafe dep volume path '{raw}'")))?;
    Ok(format!("/work/{rel}"))
}

fn validate_safe_token(label: &str, value: &str) -> Result<(), WorkspaceError> {
    if value.is_empty()
        || value.starts_with('-')
        || value.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(WorkspaceError::InvalidConfig(format!(
            "invalid {label} '{value}'"
        )));
    }
    Ok(())
}

/// Build hardened OCI `run` arguments for an interactive Approach F dev container.
pub fn build_dev_container_args(opts: &DevContainerOptions) -> Result<Vec<String>, WorkspaceError> {
    if !fsutil::valid_name(&opts.container_name) || opts.container_name.starts_with('-') {
        return Err(WorkspaceError::InvalidConfig(format!(
            "invalid container name '{}'",
            opts.container_name
        )));
    }
    validate_safe_token("image", &opts.image)?;
    validate_safe_token("memory", &opts.memory)?;
    validate_safe_token("cpus", &opts.cpus)?;
    if opts.pids_limit == 0 {
        return Err(WorkspaceError::InvalidConfig(
            "pids_limit must be greater than 0".to_owned(),
        ));
    }

    let ws_meta = ensure_not_symlink(&opts.workspace_dir)?.ok_or_else(|| {
        WorkspaceError::UnsafePath(format!(
            "workspace directory does not exist: {}",
            opts.workspace_dir.display()
        ))
    })?;
    if !ws_meta.is_dir() {
        return Err(WorkspaceError::UnsafePath(format!(
            "workspace path is not a directory: {}",
            opts.workspace_dir.display()
        )));
    }
    let canon_ws = opts
        .workspace_dir
        .canonicalize()
        .map_err(|source| WorkspaceError::Io {
            path: opts.workspace_dir.clone(),
            source,
        })?;
    let ws_str = format_host_bind_path(&canon_ws)?;

    match (opts.host_port, opts.container_port) {
        (Some(0), _) | (_, Some(0)) => {
            return Err(WorkspaceError::InvalidPort(
                "ports must be between 1 and 65535".to_owned(),
            ));
        }
        (Some(_), None) | (None, Some(_)) => {
            return Err(WorkspaceError::InvalidPort(
                "host_port and container_port must be set together".to_owned(),
            ));
        }
        _ => {}
    }

    let mut args = vec![
        "run".to_owned(),
        "-d".to_owned(),
        "--name".to_owned(),
        opts.container_name.clone(),
        "--cap-drop=ALL".to_owned(),
        "--security-opt=no-new-privileges:true".to_owned(),
        format!("--pids-limit={}", opts.pids_limit),
        format!("--memory={}", opts.memory),
        format!("--cpus={}", opts.cpus),
        "--env".to_owned(),
        "HOME=/work".to_owned(),
        "--env".to_owned(),
        "TMPDIR=/work/tmp".to_owned(),
    ];

    if opts.use_polling {
        args.push("--env".to_owned());
        args.push("CHOKIDAR_USEPOLLING=true".to_owned());
    }
    if opts.is_rootless_podman {
        args.push("--userns=keep-id".to_owned());
    }
    if !opts.allow_network_for_setup {
        args.push("--network=none".to_owned());
    }

    let bind_mount = if opts.podman_selinux {
        format!("{ws_str}:/work:Z")
    } else {
        format!("{ws_str}:/work")
    };
    args.push("-v".to_owned());
    args.push(bind_mount);

    if let Some(dep) = &opts.dep_volume {
        if !fsutil::valid_name(&dep.name) || dep.name.starts_with('.') || dep.name.starts_with('-')
        {
            return Err(WorkspaceError::InvalidConfig(format!(
                "invalid named dep volume '{}'",
                dep.name
            )));
        }
        let target = normalize_dep_mount_path(&dep.container_path)?;
        args.push("-v".to_owned());
        args.push(format!("{}:{target}", dep.name));
    }

    if let (Some(hp), Some(cp)) = (opts.host_port, opts.container_port) {
        args.push("-p".to_owned());
        args.push(format!("127.0.0.1:{hp}:{cp}"));
    }

    args.push("-w".to_owned());
    args.push("/work".to_owned());
    args.push(opts.image.clone());
    args.extend(opts.command.iter().cloned());

    Ok(args)
}

/// Format the loopback-only preview URL for the dev container.
pub fn preview_url(runtime: &str, container_name: &str, host_port: u16) -> String {
    if runtime.eq_ignore_ascii_case("kiri") {
        let host: String = container_name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect::<String>()
            .to_ascii_lowercase();
        let host = if host.is_empty() {
            "workspace"
        } else {
            host.as_str()
        };
        format!("http://{host}.kiri.localhost")
    } else {
        format!("http://127.0.0.1:{host_port}")
    }
}

/// Return the argv vector for attaching an interactive shell to the running dev container.
pub fn attach_command(runtime: &str, container_name: &str) -> Vec<String> {
    vec![
        runtime.to_owned(),
        "exec".to_owned(),
        "-it".to_owned(),
        container_name.to_owned(),
        "sh".to_owned(),
    ]
}

/// Generate an optional `.devcontainer/devcontainer.json` matching the scenario manifest.
pub fn generate_devcontainer_json(meta: &ScenarioMeta, image: &str) -> Value {
    let title = {
        let resolved = meta.title.resolve("en", "fr");
        if resolved.trim().is_empty() {
            meta.id.as_str()
        } else {
            resolved
        }
    };
    let forward_ports: Vec<u16> = meta.preview.iter().map(|p| p.port).collect();
    let mut run_args = vec!["--cap-drop=ALL", "--security-opt=no-new-privileges:true"];
    if !meta.allow_network_for_setup {
        run_args.push("--network=none");
    }

    let mut obj = json!({
        "name": title,
        "image": image,
        "workspaceFolder": "/work",
        "forwardPorts": forward_ports,
        "remoteEnv": {
            "HOME": "/work",
            "TMPDIR": "/work/tmp"
        },
        "runArgs": run_args,
        "customizations": {
            "carrel": {
                "scenarioId": meta.id,
                "preset": meta.preset,
                "mode": meta.mode.as_str()
            }
        }
    });

    if let Some(preview) = &meta.preview
        && !preview.command.is_empty()
        && let Some(map) = obj.as_object_mut()
    {
        map.insert("postStartCommand".to_owned(), json!(preview.command));
    }

    obj
}
