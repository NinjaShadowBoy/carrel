//! Owner-only HTTP routes for multi-file scenarios and interactive workspaces.
//!
//! Every route here resolves to `Scope::Owner` in `api::listener`: paired LAN
//! devices receive `403 FORBIDDEN` before handlers run.

use super::ApiError;
use crate::app::AppState;
use crate::fsutil::{self, FsError};
use crate::scenario::{self, ScenarioError, ScenarioPublicView, ScenarioSummary};
use crate::workspace::{self, InstalledEditor, WorkspaceDiff, WorkspaceError};
use axum::{
    Json, Router,
    extract::{Path as AxumPath, State},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/workspace/editors", get(list_editors))
        .route("/courses/{id}/scenarios", get(list_scenarios))
        .route("/courses/{id}/scenarios/{sid}", get(get_scenario))
        .route(
            "/courses/{id}/scenarios/{sid}/workspace",
            post(create_workspace),
        )
        .route(
            "/courses/{id}/scenarios/{sid}/workspace/open",
            post(open_workspace),
        )
        .route(
            "/courses/{id}/scenarios/{sid}/workspace/diff",
            post(diff_workspace),
        )
}

fn workspaces_root() -> PathBuf {
    crate::config::config_dir().join("carrel-workspaces")
}

fn course_study_dir(state: &AppState, course_id: &str) -> Result<PathBuf, ApiError> {
    if !fsutil::valid_name(course_id) {
        return Err(ApiError::BadRequest(format!(
            "invalid course id '{course_id}'"
        )));
    }
    let library = state.library();
    if library.course(course_id)?.is_none() {
        return Err(ApiError::NotFound("unknown course"));
    }
    let root_display = state.library_root_display();
    let root = Path::new(&root_display);
    let course_dir = fsutil::safe_join(root, course_id)?;
    Ok(course_dir.join("study"))
}

fn ensure_real_dir_exists(path: &Path, label: &'static str) -> Result<(), ApiError> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(ApiError::BadRequest(format!(
                    "{label} must not be a symlink"
                )));
            }
            if !meta.is_dir() {
                return Err(ApiError::NotFound(label));
            }
            Ok(())
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Err(ApiError::NotFound(label)),
        Err(err) => Err(ApiError::Fs(FsError::from_io(Some(path), err))),
    }
}

fn resolve_scenario_dir(state: &AppState, course_id: &str, sid: &str) -> Result<PathBuf, ApiError> {
    let study = course_study_dir(state, course_id)?;
    if !fsutil::valid_name(sid) {
        return Err(ApiError::BadRequest(format!("invalid scenario id '{sid}'")));
    }
    let scenarios_root = study.join("scenarios");
    ensure_real_dir_exists(&scenarios_root, "scenario not found")?;
    let candidate = scenarios_root.join(sid);
    ensure_real_dir_exists(&candidate, "scenario not found")?;
    Ok(fsutil::safe_join(&scenarios_root, sid)?)
}

fn resolve_existing_workspace(session_id: &str) -> Result<PathBuf, ApiError> {
    if !fsutil::valid_name(session_id) {
        return Err(ApiError::BadRequest(format!(
            "invalid session id '{session_id}'"
        )));
    }
    let ws_root = workspaces_root();
    ensure_real_dir_exists(&ws_root, "workspace not found")?;
    let candidate = ws_root.join(session_id);
    ensure_real_dir_exists(&candidate, "workspace not found")?;
    Ok(fsutil::safe_join(&ws_root, session_id)?)
}

fn default_session_id(course_id: &str, sid: &str) -> Result<String, ApiError> {
    let raw = format!("{course_id}-{sid}");
    let mut sanitized: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    sanitized.truncate(120);
    let trimmed = sanitized.trim_matches(['-', '.', ' ']);
    if fsutil::valid_name(trimmed) {
        return Ok(trimmed.to_owned());
    }
    if fsutil::valid_name(sid) {
        return Ok(sid.to_owned());
    }
    Err(ApiError::BadRequest(
        "could not derive valid session id".to_owned(),
    ))
}

fn map_scenario_error(err: ScenarioError) -> ApiError {
    match err {
        ScenarioError::InvalidId(id) => ApiError::BadRequest(format!("invalid scenario id '{id}'")),
        ScenarioError::NotFound(msg) => ApiError::NotFoundMsg(msg),
        ScenarioError::SizeLimitExceeded { total, limit } => ApiError::TooLarge(format!(
            "scenario size ({total} bytes) exceeds {limit}-byte limit"
        )),
        ScenarioError::Fs(fs_err) => ApiError::Fs(fs_err),
        ScenarioError::Io { source, .. } => ApiError::Fs(FsError::Io(source)),
        other => ApiError::BadRequest(other.to_string()),
    }
}

fn map_workspace_error(err: WorkspaceError) -> ApiError {
    match err {
        WorkspaceError::InvalidSessionId(id) => {
            ApiError::BadRequest(format!("invalid session id '{id}'"))
        }
        WorkspaceError::SizeLimitExceeded { total, limit } => ApiError::TooLarge(format!(
            "workspace size ({total} bytes) exceeds {limit}-byte limit"
        )),
        WorkspaceError::Fs(fs_err) => ApiError::Fs(fs_err),
        WorkspaceError::Scenario(scenario_err) => map_scenario_error(scenario_err),
        WorkspaceError::Io { source, .. } => ApiError::Fs(FsError::Io(source)),
        other => ApiError::BadRequest(other.to_string()),
    }
}

#[derive(Serialize)]
struct EditorsResponse {
    editors: Vec<InstalledEditor>,
}

async fn list_editors() -> Json<EditorsResponse> {
    let editors = workspace::detect_installed_editors();
    Json(EditorsResponse { editors })
}

async fn list_scenarios(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Vec<ScenarioSummary>>, ApiError> {
    let study = course_study_dir(&state, &id)?;
    let list = scenario::list_scenarios(&study).map_err(map_scenario_error)?;
    Ok(Json(list))
}

async fn get_scenario(
    State(state): State<AppState>,
    AxumPath((id, sid)): AxumPath<(String, String)>,
) -> Result<Json<ScenarioPublicView>, ApiError> {
    let study = course_study_dir(&state, &id)?;
    if !fsutil::valid_name(&sid) {
        return Err(ApiError::BadRequest(format!("invalid scenario id '{sid}'")));
    }
    let view = scenario::load_public_scenario(&study, &sid).map_err(map_scenario_error)?;
    Ok(Json(view))
}

#[derive(Deserialize, Default)]
struct CreateWorkspaceBody {
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default)]
    write_devcontainer: bool,
    #[serde(default)]
    host_port: Option<u16>,
}

#[derive(Serialize)]
struct CreateWorkspaceResponse {
    session_id: String,
    path: String,
    preview_url: Option<String>,
    runtime_available: bool,
    attach_command: Vec<String>,
    dev_args: Vec<String>,
    editors: Vec<InstalledEditor>,
    devcontainer_written: bool,
}

async fn create_workspace(
    State(state): State<AppState>,
    AxumPath((id, sid)): AxumPath<(String, String)>,
    body: String,
) -> Result<Json<CreateWorkspaceResponse>, ApiError> {
    let payload: CreateWorkspaceBody = if body.trim().is_empty() {
        CreateWorkspaceBody::default()
    } else {
        serde_json::from_str(&body)
            .map_err(|e| ApiError::BadRequest(format!("invalid JSON body: {e}")))?
    };

    let study = course_study_dir(&state, &id)?;
    let scenario_dir = resolve_scenario_dir(&state, &id, &sid)?;
    let public = scenario::load_public_scenario(&study, &sid).map_err(map_scenario_error)?;

    let session_id = match payload.session_id {
        Some(raw) => {
            if !fsutil::valid_name(&raw) {
                return Err(ApiError::BadRequest(format!("invalid session id '{raw}'")));
            }
            raw
        }
        None => default_session_id(&id, &sid)?,
    };

    let image = crate::sandbox::find_preset(&public.meta.preset)
        .map(|spec| spec.image)
        .ok_or_else(|| {
            ApiError::BadRequest(format!("unknown sandbox preset '{}'", public.meta.preset))
        })?;

    let (host_port, container_port) = match (
        payload.host_port,
        public.meta.preview.as_ref().map(|p| p.port),
    ) {
        (Some(0), _) => {
            return Err(ApiError::BadRequest(
                "host_port must be between 1 and 65535".to_owned(),
            ));
        }
        (Some(hp), Some(cp)) => (Some(hp), Some(cp)),
        (None, Some(cp)) => (Some(cp), Some(cp)),
        (Some(hp), None) => (Some(hp), Some(hp)),
        (None, None) => (None, None),
    };

    let detected_sb = state.sandbox().detect(false);
    let runtime_available = detected_sb.daemon_running;
    let runtime = detected_sb
        .runtime
        .filter(|r| !r.trim().is_empty())
        .unwrap_or_else(|| "docker".to_owned());

    let ws_root = workspaces_root();
    let meta = public.meta.clone();
    let write_devcontainer = payload.write_devcontainer;
    let session_for_task = session_id.clone();

    let (ws, devcontainer_written) = tokio::task::spawn_blocking(move || {
        let ws = workspace::materialize_workspace(&scenario_dir, &ws_root, &session_for_task)
            .map_err(map_workspace_error)?;
        let mut wrote = false;
        if write_devcontainer {
            let dc_json = workspace::generate_devcontainer_json(&meta, image);
            let dc_dir = ws.root_dir.join(".devcontainer");
            if let Ok(dc_meta) = std::fs::symlink_metadata(&dc_dir)
                && dc_meta.file_type().is_symlink()
            {
                return Err(ApiError::BadRequest(
                    ".devcontainer must not be a symlink".to_owned(),
                ));
            }
            let dc_path = fsutil::safe_join(&ws.root_dir, ".devcontainer/devcontainer.json")?;
            let bytes = serde_json::to_vec_pretty(&dc_json).map_err(|e| {
                ApiError::BadRequest(format!("failed to serialize devcontainer.json: {e}"))
            })?;
            fsutil::write_atomic(&dc_path, &bytes)?;
            wrote = true;
        }
        Ok::<_, ApiError>((ws, wrote))
    })
    .await
    .map_err(|e| ApiError::BadRequest(format!("workspace materialization failed: {e}")))??;

    let container_name = format!("carrel-ws-{session_id}");
    let mut opts =
        workspace::DevContainerOptions::new(&runtime, &container_name, image, ws.root_dir.clone());
    opts.host_port = host_port;
    opts.container_port = container_port;
    opts.allow_network_for_setup = public.meta.allow_network_for_setup;
    opts.is_rootless_podman = runtime.eq_ignore_ascii_case("podman");
    if let Some(preview) = &public.meta.preview {
        opts.command = preview.command.clone();
    }

    let dev_args = workspace::build_dev_container_args(&opts).map_err(map_workspace_error)?;
    let attach_command = workspace::attach_command(&runtime, &container_name);
    let preview_url = host_port.map(|hp| workspace::preview_url(&runtime, &container_name, hp));
    let editors = workspace::detect_installed_editors();

    Ok(Json(CreateWorkspaceResponse {
        session_id,
        path: ws.root_dir.to_string_lossy().into_owned(),
        preview_url,
        runtime_available,
        attach_command,
        dev_args,
        editors,
        devcontainer_written,
    }))
}

#[derive(Deserialize)]
struct OpenWorkspaceBody {
    session_id: String,
    editor: String,
}

#[derive(Serialize)]
struct OpenWorkspaceResponse {
    opened: bool,
    editor: String,
    path: String,
}

async fn open_workspace(
    State(state): State<AppState>,
    AxumPath((id, sid)): AxumPath<(String, String)>,
    body: String,
) -> Result<Json<OpenWorkspaceResponse>, ApiError> {
    let payload: OpenWorkspaceBody = serde_json::from_str(&body)
        .map_err(|e| ApiError::BadRequest(format!("invalid JSON body: {e}")))?;

    let _scenario_dir = resolve_scenario_dir(&state, &id, &sid)?;
    let ws_dir = resolve_existing_workspace(&payload.session_id)?;

    let installed = workspace::detect_installed_editors();
    let Some(editor) = installed
        .into_iter()
        .find(|e| e.id == payload.editor || e.kind.id() == payload.editor)
    else {
        return Err(ApiError::BadRequest(format!(
            "editor '{}' is not installed or not supported",
            payload.editor
        )));
    };

    if !workspace::is_safe_for_cmd_wrapper(&editor.bin, &ws_dir) {
        return Err(ApiError::BadRequest(
            "workspace path contains characters unsafe for Windows batch launchers".to_owned(),
        ));
    }

    let (prog, argv) = editor.argv_for_open(&ws_dir);
    let mut cmd = Command::new(&prog);
    cmd.args(&argv)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    crate::procutil::hide_window(&mut cmd);
    cmd.spawn().map_err(|e| {
        ApiError::BadRequest(format!("failed to launch editor '{}': {e}", editor.id))
    })?;

    Ok(Json(OpenWorkspaceResponse {
        opened: true,
        editor: editor.id,
        path: ws_dir.to_string_lossy().into_owned(),
    }))
}

#[derive(Deserialize)]
struct DiffWorkspaceBody {
    session_id: String,
}

async fn diff_workspace(
    State(state): State<AppState>,
    AxumPath((id, sid)): AxumPath<(String, String)>,
    body: String,
) -> Result<Json<WorkspaceDiff>, ApiError> {
    let payload: DiffWorkspaceBody = serde_json::from_str(&body)
        .map_err(|e| ApiError::BadRequest(format!("invalid JSON body: {e}")))?;

    let scenario_dir = resolve_scenario_dir(&state, &id, &sid)?;
    let ws_dir = resolve_existing_workspace(&payload.session_id)?;

    let base_repo = scenario_dir.join("repo");
    let work_repo = ws_dir.join("repo");
    ensure_real_dir_exists(&base_repo, "scenario repo not found")?;
    ensure_real_dir_exists(&work_repo, "workspace repo not found")?;

    let diff = tokio::task::spawn_blocking(move || {
        workspace::compute_workspace_diff(&base_repo, &work_repo)
    })
    .await
    .map_err(|e| ApiError::BadRequest(format!("diff task failed: {e}")))?
    .map_err(map_workspace_error)?;

    Ok(Json(diff))
}
