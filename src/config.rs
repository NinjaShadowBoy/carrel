//! Read-only access to the app config in the OS config folder.

use crate::fsutil::{self, FsError};
use crate::model::{PROVIDER_IDS, valid_provider};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub struct Config {
    pub settings: Value,
    pub recent_libraries: Vec<String>,
    /// `<config>/config.json` `remote` object; `None` means phone access is off.
    pub remote: Option<Value>,
    /// Other top-level keys Go preserves across settings/remote writes.
    pub other: Map<String, Value>,
}

/// `<CARREL_CONFIG_DIR>`, else the OS config folder plus `carrel`.
///
/// A host may let the process read `%APPDATA%` yet deny every file creation
/// there (sandboxed or application-controlled binaries). When a real create
/// probe fails, fall back to a portable `<exe dir>/carrel-data` so settings,
/// logs and job scratch files keep working instead of failing on every write.
pub fn config_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("CARREL_CONFIG_DIR")
        && !d.is_empty()
    {
        return PathBuf::from(d);
    }
    static PORTABLE: OnceLock<Option<PathBuf>> = OnceLock::new();
    match PORTABLE.get_or_init(portable_fallback) {
        Some(dir) => dir.clone(),
        None => os_config_dir(),
    }
}

fn os_config_dir() -> PathBuf {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    base.unwrap_or_default().join("carrel")
}

/// `None` keeps the OS folder; `Some` names a writable portable folder.
fn portable_fallback() -> Option<PathBuf> {
    let primary = os_config_dir();
    if writable(&primary) {
        return None;
    }
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let candidates = [
        exe_dir.map(|dir| dir.join("carrel-data")),
        std::env::current_dir()
            .ok()
            .map(|dir| dir.join("carrel-data")),
    ];
    for candidate in candidates.into_iter().flatten() {
        if writable(&candidate) {
            adopt_existing(&primary, &candidate);
            tracing::warn!(
                path = %candidate.display(),
                primary = %primary.display(),
                "config folder refused writes; using a portable data folder"
            );
            return Some(candidate);
        }
    }
    tracing::warn!(
        path = %primary.display(),
        "config folder refused writes and no portable fallback is writable"
    );
    None
}

/// A real create probe: an ACL or sandbox can make a directory look writable
/// while every `create_new` there fails.
fn writable(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(format!(".write-probe-{}", std::process::id()));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Keep the learner's settings when the OS folder is readable but not writable.
fn adopt_existing(primary: &Path, portable: &Path) {
    let target = portable.join("config.json");
    if target.exists() {
        return;
    }
    let Ok(bytes) = std::fs::read(primary.join("config.json")) else {
        return;
    };
    match fsutil::write_atomic(&target, &bytes) {
        Ok(()) => {
            tracing::info!(path = %target.display(), "settings copied into the portable folder")
        }
        Err(error) => {
            tracing::warn!(error = %error, path = %target.display(), "copying settings into the portable folder failed")
        }
    }
}

/// Sanitised trailing component of the runtime folder; `dev` when unknown.
pub fn runtime_name(version: &str) -> String {
    if version.is_empty() {
        return "dev".to_owned();
    }
    version
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// `<config>/runtime/<version>`: embedded files extracted so that agents and
/// PlantUML can read them by absolute path. Ports Go's `config.RuntimeDir`.
pub fn runtime_dir() -> PathBuf {
    config_dir()
        .join("runtime")
        .join(runtime_name(env!("CARGO_PKG_VERSION")))
}

#[derive(rust_embed::RustEmbed)]
#[folder = "assets"]
struct EmbeddedAssets;

/// Included PlantUML styles (`carrel-c4.iuml`, `carrel.iuml`), extracted on
/// first use. Ports Go's `config.ExtractRuntime` for `assets/`: PlantUML
/// resolves `!include carrel-c4.iuml` against this folder and the prompt's
/// `{{c4_style}}` points inside it.
pub fn runtime_assets_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = runtime_dir().join("assets");
        if let Err(error) = extract_assets(&dir) {
            tracing::warn!(error = %error, path = %dir.display(), "cannot extract embedded diagram styles");
        }
        dir
    })
    .clone()
}

/// Absolute, forward-slashed path of one extracted asset, for prompt placeholders.
pub fn runtime_asset(rel: &str) -> String {
    runtime_assets_dir()
        .join(rel)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Writes every embedded asset, skipping files whose content is unchanged.
fn extract_assets(dir: &Path) -> Result<(), String> {
    for name in EmbeddedAssets::iter() {
        let Some(file) = EmbeddedAssets::get(&name) else {
            continue;
        };
        let target = dir.join(name.as_ref());
        if std::fs::read(&target).is_ok_and(|old| old == file.data.as_ref()) {
            continue;
        }
        fsutil::write_atomic(&target, file.data.as_ref()).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn defaults() -> Map<String, Value> {
    json!({
        "ui_lang": "en",
        "theme": "system",
        "provider": "claude",
        "model": "",
        "auto_grade": true,
        "max_parallel_jobs": 2,
        "practical_runner_enabled": false
    })
    .as_object()
    .cloned()
    .unwrap_or_default()
}

impl Config {
    /// Load `config.json` with schema-version check and corruption backup/recovery.
    /// Rejects a file written by a newer Carrel binary (`FsError::NewerSchema`) untouched.
    pub fn load_checked() -> Result<Self, FsError> {
        let mut settings = defaults();
        let mut recent_libraries = Vec::new();
        let mut remote = None;
        let mut other = Map::new();
        let path = config_dir().join("config.json");
        match crate::schema::load_checked_json(&path, false) {
            Ok(Some(doc)) => {
                if let Some(obj) = doc.as_object() {
                    if let Some(saved) = obj.get("settings").and_then(Value::as_object) {
                        for (k, v) in saved {
                            settings.insert(k.clone(), v.clone());
                        }
                    }
                    if let Some(list) = obj.get("recent_libraries").and_then(Value::as_array) {
                        recent_libraries = list
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect();
                    }
                    remote = obj.get("remote").filter(|value| !value.is_null()).cloned();
                    other.extend(
                        obj.iter()
                            .filter(|(key, _)| {
                                !matches!(
                                    key.as_str(),
                                    "settings" | "recent_libraries" | "remote" | "schema_version"
                                )
                            })
                            .map(|(key, value)| (key.clone(), value.clone())),
                    );
                }
            }
            Ok(None) => {}
            Err(FsError::CorruptedJson {
                path: bad,
                backup,
                detail,
            }) => {
                tracing::warn!(
                    path = %bad,
                    backup = ?backup,
                    error = %detail,
                    "corrupted config.json backed up; recovering with defaults"
                );
            }
            Err(err @ FsError::NewerSchema { .. }) => return Err(err),
            Err(err) => {
                tracing::warn!(
                    path = %path.display(),
                    error = %err,
                    "could not read config.json; falling back to defaults"
                );
            }
        }
        Ok(Self {
            settings: Value::Object(settings),
            recent_libraries,
            remote,
            other,
        })
    }

    /// Missing or invalid config.json falls back to defaults; unknown keys survive.
    pub fn load() -> Self {
        match Self::load_checked() {
            Ok(cfg) => cfg,
            Err(err) => {
                tracing::error!(error = %err, "config.json rejected by schema check");
                Self {
                    settings: Value::Object(defaults()),
                    recent_libraries: Vec::new(),
                    remote: None,
                    other: Map::new(),
                }
            }
        }
    }

    /// Hold the config file lock across a full `load_checked -> mutate -> persist` RMW cycle.
    fn with_config_lock<T>(f: impl FnOnce(&mut Self) -> Result<T, FsError>) -> Result<T, FsError> {
        let path = config_dir().join("config.json");
        fsutil::with_path_lock(&path, || {
            let mut cfg = Self::load_checked()?;
            let out = f(&mut cfg)?;
            cfg.persist_locked(&path)?;
            Ok(out)
        })
    }

    fn document(&self) -> Value {
        let mut fields = self.other.clone();
        fields.insert(
            "schema_version".to_owned(),
            json!(crate::schema::CURRENT_SCHEMA_VERSION),
        );
        fields.insert("settings".to_owned(), self.settings.clone());
        fields.insert("recent_libraries".to_owned(), json!(self.recent_libraries));
        if let Some(remote) = &self.remote {
            fields.insert("remote".to_owned(), remote.clone());
        }
        Value::Object(fields)
    }

    /// One atomic temp-file + fsync + rename write while the caller holds the config lock.
    /// Refuses to overwrite a config file written by a newer Carrel binary.
    fn persist_locked(&self, path: &Path) -> Result<(), FsError> {
        if let Ok(Some(existing)) = fsutil::read_json::<Value>(path) {
            let ver = crate::schema::check_schema_version(path, &existing)?;
            if ver < crate::schema::CURRENT_SCHEMA_VERSION {
                let _ = crate::schema::backup_before_migration(path, ver);
            }
        }
        let bytes =
            serde_json::to_vec(&self.document()).map_err(|e| FsError::Invalid(e.to_string()))?;
        fsutil::write_atomic(path, &bytes)
    }

    /// Save the phone-access settings, keeping settings and recent libraries.
    pub fn save_remote_config(remote: Option<Value>) -> Result<(), FsError> {
        Self::with_config_lock(|cfg| {
            cfg.remote = remote;
            Ok(())
        })
    }

    /// Reset settings to factory defaults, returning `(previous_settings, defaults)`.
    pub fn reset_settings() -> Result<(Value, Value), FsError> {
        Self::with_config_lock(|cfg| {
            let prev = cfg.settings.clone();
            cfg.settings = Value::Object(defaults());
            let next = cfg.settings.clone();
            Ok((prev, next))
        })
    }

    /// Restore a saved settings object verbatim.
    pub fn replace_settings(settings: Value) -> Result<Value, FsError> {
        if !settings.is_object() {
            return Err(FsError::Invalid("settings must be a JSON object".into()));
        }
        Self::with_config_lock(|cfg| {
            cfg.settings = settings.clone();
            Ok(settings)
        })
    }

    pub fn update_settings(body: &[u8]) -> Result<Value, FsError> {
        // Parse partial JSON object before locking.
        let parsed: Value =
            serde_json::from_slice(body).map_err(|e| FsError::Invalid(e.to_string()))?;
        let obj = parsed
            .as_object()
            .ok_or_else(|| FsError::Invalid("settings must be a JSON object".to_string()))?;

        Self::with_config_lock(|cfg| {
            // Ensure settings is an object.
            if !cfg.settings.is_object() {
                cfg.settings = Value::Object(defaults());
            }
            let Some(settings) = cfg.settings.as_object_mut() else {
                return Err(FsError::Invalid(
                    "settings must be a JSON object".to_string(),
                ));
            };

            // Capture prev provider/model for model-drop rule.
            let prev_provider = settings
                .get("provider")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let prev_model = settings
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();

            // Merge partial keys.
            for (k, v) in obj {
                settings.insert(k.clone(), v.clone());
            }

            // Model drop when provider changes and model unchanged.
            let cur_provider = settings
                .get("provider")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let cur_model = settings
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if cur_provider != prev_provider && cur_model == prev_model {
                settings.insert("model".to_string(), Value::String(String::new()));
            }

            // Validate ui_lang.
            if let Some(v) = settings.get("ui_lang") {
                let s = v
                    .as_str()
                    .ok_or_else(|| FsError::Invalid("ui_lang must be fr or en".to_string()))?;
                if s != "fr" && s != "en" {
                    return Err(FsError::Invalid("ui_lang must be fr or en".to_string()));
                }
            } else {
                settings.insert("ui_lang".to_string(), Value::String("en".to_string()));
            }

            // Validate theme.
            if let Some(v) = settings.get("theme") {
                let s = v.as_str().ok_or_else(|| {
                    FsError::Invalid("theme must be system, light or dark".to_string())
                })?;
                if s != "system" && s != "light" && s != "dark" {
                    return Err(FsError::Invalid(
                        "theme must be system, light or dark".to_string(),
                    ));
                }
            } else {
                settings.insert("theme".to_string(), Value::String("system".to_string()));
            }

            // Validate max_parallel_jobs.
            if let Some(v) = settings.get("max_parallel_jobs") {
                let n = v.as_i64().ok_or_else(|| {
                    FsError::Invalid("max_parallel_jobs must be between 1 and 8".to_string())
                })?;
                if !(1..=8).contains(&n) {
                    return Err(FsError::Invalid(
                        "max_parallel_jobs must be between 1 and 8".to_string(),
                    ));
                }
            } else {
                settings.insert("max_parallel_jobs".to_string(), json!(2));
            }

            // Validate practical_runner_enabled.
            if let Some(v) = settings.get("practical_runner_enabled") {
                if !v.is_boolean() {
                    return Err(FsError::Invalid(
                        "practical_runner_enabled must be a boolean".to_string(),
                    ));
                }
            } else {
                settings.insert("practical_runner_enabled".to_string(), Value::Bool(false));
            }

            // Validate provider.
            if let Some(v) = settings.get("provider") {
                let s = v
                    .as_str()
                    .ok_or_else(|| FsError::Invalid("provider must be a string".to_string()))?;
                if !s.is_empty() && !valid_provider(s) {
                    return Err(FsError::Invalid(format!(
                        "provider must be one of {}",
                        PROVIDER_IDS.join(", ")
                    )));
                }
            } else {
                settings.insert("provider".to_string(), Value::String(String::new()));
            }

            Ok(cfg.settings.clone())
        })
    }

    /// Remember a library as the most recent one, capped like Go's 10 entries.
    pub fn add_recent_library(path: &str) -> Result<(), FsError> {
        Self::with_config_lock(|cfg| {
            cfg.recent_libraries
                .retain(|saved| !saved.is_empty() && !same_library_path(saved, path));
            cfg.recent_libraries.insert(0, path.to_owned());
            cfg.recent_libraries.truncate(10);
            Ok(())
        })
    }

    /// Remove a path from `recent_libraries` (idempotent).
    pub fn remove_recent_library(path: &str) -> Result<Vec<String>, FsError> {
        Self::with_config_lock(|cfg| {
            cfg.recent_libraries
                .retain(|saved| !saved.is_empty() && !same_library_path(saved, path));
            Ok(cfg.recent_libraries.clone())
        })
    }
}

/// Go's `filepath.Clean` for the comparison only: the stored spelling is kept.
fn clean_library_path(raw: &str) -> String {
    let normalized = raw.replace('\\', "/");
    let absolute = normalized.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in normalized.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|last| *last != "..") => {
                parts.pop();
            }
            ".." if !absolute => parts.push(part),
            ".." => {}
            _ => parts.push(part),
        }
    }
    let mut out = if absolute {
        "/".to_owned()
    } else {
        String::new()
    };
    out.push_str(&parts.join("/"));
    out
}

fn same_library_path(left: &str, right: &str) -> bool {
    let (left, right) = (clean_library_path(left), clean_library_path(right));
    #[cfg(windows)]
    {
        left.eq_ignore_ascii_case(&right)
    }
    #[cfg(not(windows))]
    {
        left == right
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_run_provider_matches_go() {
        assert_eq!(defaults()["provider"], "claude");
    }

    #[test]
    fn embedded_diagram_styles_extract_and_refresh_when_stale() {
        let dir = tempfile::tempdir().expect("temp dir");
        let assets = dir.path().join("assets");
        extract_assets(&assets).expect("extract");
        let c4 = assets.join("carrel-c4.iuml");
        let text = std::fs::read_to_string(&c4).expect("carrel-c4.iuml");
        assert!(text.starts_with("' Carrel shared style"), "{text}");
        assert!(assets.join("carrel.iuml").is_file());

        std::fs::write(&c4, "stale").expect("stale write");
        extract_assets(&assets).expect("re-extract");
        assert_eq!(std::fs::read_to_string(&c4).expect("c4"), text);
    }

    #[test]
    fn settings_writes_preserve_go_top_level_keys() {
        // No process env here: this module is also compiled into integration
        // tests that swap CARREL_CONFIG_DIR under their own lock.
        let mut other = Map::new();
        other.insert("updated".into(), json!("2026-01-01"));
        other.insert("plantuml_jar".into(), json!("p.jar"));
        let mut settings = defaults();
        settings.insert("theme".into(), json!("dark"));
        let cfg = Config {
            settings: Value::Object(settings),
            recent_libraries: Vec::new(),
            remote: None,
            other,
        };

        let doc = cfg.document();
        assert_eq!(doc["updated"], "2026-01-01");
        assert_eq!(doc["plantuml_jar"], "p.jar");
        assert_eq!(doc["settings"]["theme"], "dark");
    }
}
