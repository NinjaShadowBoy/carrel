//! Provider discovery and setup metadata, ported from Go's `agent/detect.go`.
//! Probe calls are behind a trait so doctor and route tests stay offline.

use crate::config::Config;
use serde::Serialize;
use serde_json::Value;
use std::{
    env,
    io::Read as _,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Condvar, Mutex, OnceLock},
    time::{Duration, Instant},
};

use super::run::Runner as _;

/// Go's `model.ProviderInfo` (paths omitted when absent).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProviderInfo {
    pub id: String,
    pub name: String,
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub models: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install_cmd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login_cmd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub can_install: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub managed: Option<bool>,
}

#[derive(Clone, Copy, Debug)]
pub struct ProviderSetup {
    pub install_cmd: &'static str,
    pub login_cmd: &'static str,
    pub doc_url: &'static str,
}

/// Go's `app.ProviderTest`, kept in the domain layer so routes and doctor can
/// share one injectable probe.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TestOutcome {
    pub ok: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub seconds: f64,
}

impl TestOutcome {
    pub fn not_installed(id: &str) -> Self {
        Self {
            ok: false,
            message: format!("{} is not installed", provider_name(id)),
            model: None,
            seconds: 0.0,
        }
    }

    pub fn answered(message: String, model: String, seconds: f64) -> Self {
        Self {
            ok: true,
            message,
            model: Some(model),
            seconds,
        }
    }

    pub fn failed(message: String, seconds: f64) -> Self {
        Self {
            ok: false,
            message,
            model: None,
            seconds,
        }
    }
}

pub use crate::model::{PROVIDER_IDS, valid_provider};

pub fn provider_name(id: &str) -> &str {
    match id {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "antigravity" => "Antigravity",
        "copilot" => "GitHub Copilot",
        "opencode" => "OpenCode",
        "kilo" => "Kilo Code",
        "cursor" => "Cursor",
        "cline" => "Cline",
        "kiro" => "Kiro",
        _ => id,
    }
}

pub fn setup(id: &str) -> Option<ProviderSetup> {
    let install = match id {
        "claude" => "npm install -g @anthropic-ai/claude-code",
        "codex" => "npm install -g @openai/codex",
        "copilot" => "npm install -g @github/copilot",
        "cline" => "npm install -g cline",
        "cursor" if cfg!(windows) => "irm 'https://cursor.com/install?win32=true' | iex",
        "cursor" => "curl https://cursor.com/install -fsS | bash",
        "kiro" if !cfg!(windows) => "curl -fsSL https://cli.kiro.dev/install | bash",
        _ => "",
    };
    let login = match id {
        "claude" => "claude",
        "codex" => "codex login",
        "antigravity" => "agy",
        "copilot" => "copilot login",
        "cursor" => "cursor-agent login",
        "cline" => "cline auth",
        "kiro" => "kiro-cli login",
        _ => "",
    };
    let doc = match id {
        "claude" => "https://docs.anthropic.com/en/docs/claude-code/setup",
        "codex" => "https://developers.openai.com/codex/cli",
        "antigravity" => "https://antigravity.google/docs/install?tab=cli",
        "copilot" => "https://docs.github.com/en/copilot/how-tos/copilot-cli",
        "opencode" => "https://opencode.ai/docs",
        "kilo" => "https://kilo.ai/docs/cli",
        "cursor" => "https://cursor.com/docs/cli/installation",
        "cline" => "https://docs.cline.bot/cline-cli/getting-started",
        "kiro" => "https://kiro.dev/docs/cli/installation/",
        _ => "",
    };
    valid_provider(id).then_some(ProviderSetup {
        install_cmd: install,
        login_cmd: login,
        doc_url: doc,
    })
}

pub fn can_install(id: &str) -> bool {
    matches!(id, "opencode" | "kilo")
}

pub fn login_command(id: &str) -> &'static str {
    setup(id).map_or("", |info| info.login_cmd)
}

fn binary_names(id: &str) -> &'static [&'static str] {
    match id {
        "antigravity" => &["agy"],
        "cursor" => &["cursor-agent"],
        "kiro" => &["kiro-cli"],
        _ => &["__id__"],
    }
}

fn is_file(path: &Path) -> bool {
    path.is_file()
}

fn env_dir(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
}

pub fn candidate_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = crate::fsutil::home_dir() {
        for tail in [
            ".local/bin",
            ".claude/local",
            ".bun/bin",
            ".npm-global/bin",
            ".volta/bin",
            ".cargo/bin",
            "bin",
            ".opencode/bin",
            ".cursor/bin",
        ] {
            dirs.push(home.join(tail));
        }
    }
    if cfg!(windows) {
        for (key, tail) in [
            ("LOCALAPPDATA", "cursor-agent"),
            ("LOCALAPPDATA", "Programs/cursor-agent"),
            ("LOCALAPPDATA", "Kiro-Cli"),
            ("LOCALAPPDATA", "Programs/Kiro-Cli"),
            ("APPDATA", "npm"),
            ("APPDATA", "npm/node_modules/@opencode/cli/bin"),
            ("LOCALAPPDATA", "Programs/claude"),
            ("LOCALAPPDATA", "agy/bin"),
            ("LOCALAPPDATA", "pnpm"),
            ("ProgramFiles", "nodejs"),
        ] {
            if let Some(base) = env_dir(key) {
                dirs.push(base.join(tail));
            }
        }
    } else {
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
        dirs.push(PathBuf::from("/usr/bin"));
        if let Some(home) = crate::fsutil::home_dir() {
            dirs.push(home.join(".nvm/current/bin"));
        }
    }
    if let Some(prefix) = env_dir("NPM_CONFIG_PREFIX") {
        if cfg!(windows) {
            dirs.push(prefix);
        } else {
            dirs.push(prefix.join("bin"));
        }
    }
    dirs
}

fn names(id: &str) -> Vec<String> {
    binary_names(id)
        .iter()
        .map(|name| {
            if *name == "__id__" {
                id.to_owned()
            } else {
                (*name).to_owned()
            }
        })
        .collect()
}

/// Go's `FindBinary`: `$CARREL_<ID>`, PATH, common folders, managed copy.
pub fn find_binary(id: &str) -> Option<PathBuf> {
    let override_key = format!("CARREL_{}", id.to_uppercase());
    if let Some(path) = env_dir(&override_key)
        && is_file(&path)
    {
        return Some(path);
    }
    let names = names(id);
    let mut shim = None;
    if let Some(path_env) = env::var_os("PATH") {
        for dir in env::split_paths(&path_env) {
            for name in &names {
                if let Some(found) = crate::procutil::check_executable(&dir, name, &mut shim) {
                    return Some(found);
                }
            }
        }
    }
    for dir in candidate_dirs() {
        for name in &names {
            if let Some(found) = crate::procutil::check_executable(&dir, name, &mut shim) {
                return Some(found);
            }
        }
    }
    if let Some(found) = shim {
        return Some(found);
    }
    let managed = match id {
        "opencode" => super::opencode::managed_path(),
        "kilo" => super::kilo::managed_path(),
        _ => None,
    };
    managed.filter(|path| is_file(path))
}

/// Extracts the first numeric version from `--version` output.
pub fn version_from_output(output: &str) -> Option<String> {
    let first = output.lines().next()?;
    let bytes = first.as_bytes();
    for (start, byte) in bytes.iter().enumerate() {
        if !byte.is_ascii_digit() {
            continue;
        }
        let mut end = start;
        while end < bytes.len()
            && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'.' | b'-' | b'+'))
        {
            end += 1;
        }
        if bytes[start..end].iter().any(|b| b.is_ascii_digit()) {
            return Some(first[start..end].to_owned());
        }
    }
    None
}

/// Runs `<bin> --version` with a 5 s timeout so a wedged CLI cannot stall detection.
pub fn version(bin: &Path) -> String {
    let mut command = Command::new(bin);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    crate::procutil::hide_window(&mut command);
    let Ok(mut child) = command.spawn() else {
        return String::new();
    };
    let mut stdout = child.stdout.take();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return String::new();
            }
        }
    }
    let mut bytes = Vec::new();
    if let Some(mut pipe) = stdout.take() {
        let _ = pipe.read_to_end(&mut bytes);
    }
    let text = String::from_utf8_lossy(&bytes);
    version_from_output(&text).unwrap_or_default()
}

fn push_unique(out: &mut Vec<String>, model: &str) {
    let trimmed = model.trim();
    if !trimmed.is_empty() && !out.iter().any(|existing| existing == trimmed) {
        out.push(trimmed.to_owned());
    }
}

/// Reads Claude's configured model (`settings.json`), observed models
/// (`stats-cache.json` `modelUsage`), and dynamic evergreen CLI aliases.
fn claude_models_in(claude_dir: &Path) -> Vec<String> {
    let mut models = Vec::new();
    if let Ok(raw) = std::fs::read_to_string(claude_dir.join("settings.json"))
        && let Ok(val) = serde_json::from_str::<Value>(&raw)
    {
        if let Some(m) = val.get("model").and_then(Value::as_str) {
            push_unique(&mut models, m);
        }
        if let Some(m) = val
            .get("env")
            .and_then(|e| e.get("ANTHROPIC_MODEL"))
            .and_then(Value::as_str)
        {
            push_unique(&mut models, m);
        }
    }
    if let Ok(raw) = std::fs::read_to_string(claude_dir.join("stats-cache.json"))
        && let Ok(val) = serde_json::from_str::<Value>(&raw)
        && let Some(usage) = val.get("modelUsage").and_then(Value::as_object)
    {
        let mut observed: Vec<&str> = usage.keys().map(String::as_str).collect();
        observed.sort_unstable();
        for m in observed {
            push_unique(&mut models, m);
        }
    }
    for alias in ["opus", "sonnet", "haiku"] {
        push_unique(&mut models, alias);
    }
    models
}

/// Reads Codex's configured model (`config.toml`) plus its live model catalog
/// (`models_cache.json`, filtered to visible `"list"` entries).
fn codex_models_in(codex_dir: &Path) -> Vec<String> {
    let mut models = Vec::new();
    if let Ok(raw) = std::fs::read_to_string(codex_dir.join("config.toml")) {
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                break;
            }
            if let Some(rest) = trimmed
                .strip_prefix("model")
                .map(str::trim_start)
                .and_then(|r| r.strip_prefix('='))
                .map(str::trim)
                && let Some(inner) = rest.strip_prefix('"').and_then(|s| s.split('"').next())
            {
                push_unique(&mut models, inner);
                break;
            }
        }
    }
    if let Ok(raw) = std::fs::read_to_string(codex_dir.join("models_cache.json"))
        && let Ok(val) = serde_json::from_str::<Value>(&raw)
        && let Some(arr) = val.get("models").and_then(Value::as_array)
    {
        for item in arr {
            let visible = item
                .get("visibility")
                .and_then(Value::as_str)
                .is_none_or(|v| v == "list");
            if !visible {
                continue;
            }
            if let Some(slug) = item.get("slug").and_then(Value::as_str) {
                push_unique(&mut models, slug);
            }
        }
    }
    models
}

/// Reads configured models from Cline's `data/settings/providers.json`
/// (`lastUsedProvider` first, followed by other configured providers).
fn cline_models_in(cline_dir: &Path) -> Vec<String> {
    let mut models = Vec::new();
    let path = cline_dir
        .join("data")
        .join("settings")
        .join("providers.json");
    let Ok(raw) = std::fs::read_to_string(path) else {
        return models;
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return models;
    };
    let Some(providers) = val.get("providers").and_then(Value::as_object) else {
        return models;
    };
    if let Some(last) = val
        .get("lastUsedProvider")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        && let Some(m) = providers
            .get(last)
            .and_then(|p| p.get("settings"))
            .and_then(|s| s.get("model"))
            .and_then(Value::as_str)
    {
        push_unique(&mut models, m);
    }
    let mut keys: Vec<&String> = providers.keys().collect();
    keys.sort();
    for key in keys {
        if let Some(m) = providers
            .get(key)
            .and_then(|p| p.get("settings"))
            .and_then(|s| s.get("model"))
            .and_then(Value::as_str)
        {
            push_unique(&mut models, m);
        }
    }
    models
}

/// Reads Copilot's configured model from `$COPILOT_MODEL`, `config.json`, or `settings.json`.
fn copilot_models_in(copilot_dir: &Path, env_model: Option<&str>) -> Vec<String> {
    let mut models = Vec::new();
    if let Some(m) = env_model {
        push_unique(&mut models, m);
    }
    for name in ["config.json", "settings.json"] {
        if let Ok(raw) = std::fs::read_to_string(copilot_dir.join(name))
            && let Ok(val) = serde_json::from_str::<Value>(&raw)
        {
            if let Some(m) = val.get("model").and_then(Value::as_str) {
                push_unique(&mut models, m);
            }
            if let Some(arr) = val.get("models").and_then(Value::as_array) {
                for item in arr {
                    if let Some(m) = item.as_str() {
                        push_unique(&mut models, m);
                    }
                }
            }
        }
    }
    models
}

pub fn default_models(id: &str) -> Vec<String> {
    match id {
        "claude" => match crate::fsutil::home_dir() {
            Some(home) => claude_models_in(&home.join(".claude")),
            None => ["opus", "sonnet", "haiku"].map(str::to_owned).to_vec(),
        },
        // Antigravity models come live from `agy models`; never assume stale names.
        "antigravity" => Vec::new(),
        "codex" => env_dir("CODEX_HOME")
            .or_else(|| crate::fsutil::home_dir().map(|h| h.join(".codex")))
            .map(|dir| codex_models_in(&dir))
            .unwrap_or_default(),
        "copilot" => {
            let env_model = env::var("COPILOT_MODEL").ok();
            crate::fsutil::home_dir()
                .map(|home| copilot_models_in(&home.join(".copilot"), env_model.as_deref()))
                .unwrap_or_else(|| {
                    env_model
                        .into_iter()
                        .filter(|s| !s.trim().is_empty())
                        .collect()
                })
        }
        "cursor" | "kiro" => vec!["auto".to_owned()],
        "opencode" => super::opencode::free_models("balanced"),
        "kilo" => vec![super::kilo::KILO_AUTO_FREE.to_owned()],
        "cline" => crate::fsutil::home_dir()
            .map(|home| cline_models_in(&home.join(".cline")))
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// The seam doctor and route tests replace. Production uses `RealProbe`.
pub trait DetectProbe: Send + Sync {
    fn find(&self, id: &str) -> Option<PathBuf>;
    fn version(&self, bin: &Path) -> String;
    fn models(&self, id: &str) -> Vec<String>;
    fn models_for(&self, id: &str, _bin: Option<&Path>, _live: bool, _force: bool) -> Vec<String> {
        self.models(id)
    }
    fn test(&self, id: &str) -> TestOutcome {
        TestOutcome::not_installed(id)
    }
}

/// Deterministic default: no CLI, no subprocess, no file changes.
#[derive(Clone, Copy, Debug, Default)]
pub struct OfflineProbe;

impl DetectProbe for OfflineProbe {
    fn find(&self, _id: &str) -> Option<PathBuf> {
        None
    }

    fn version(&self, _bin: &Path) -> String {
        String::new()
    }

    fn models(&self, _id: &str) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RealProbe;

impl DetectProbe for RealProbe {
    fn find(&self, id: &str) -> Option<PathBuf> {
        find_binary(id)
    }

    fn version(&self, bin: &Path) -> String {
        version(bin)
    }

    fn models(&self, id: &str) -> Vec<String> {
        let bin = find_binary(id);
        self.models_for(id, bin.as_deref(), true, false)
    }

    fn models_for(&self, id: &str, bin: Option<&Path>, live: bool, force: bool) -> Vec<String> {
        if matches!(id, "antigravity" | "opencode" | "kilo" | "cursor" | "kiro") {
            if !live {
                if let Some(cached) = super::opencode::cached_live_models(id)
                    && !cached.is_empty()
                {
                    return cached;
                }
                return default_models(id);
            }
            if let Some(bin) = bin {
                let list = super::opencode::live_models_with_options(id, bin, force);
                if !list.is_empty() {
                    return list;
                }
            }
        }
        default_models(id)
    }

    fn test(&self, id: &str) -> TestOutcome {
        let Some(bin) = self.find(id) else {
            return TestOutcome::not_installed(id);
        };
        let started = Instant::now();
        let model = Config::load()
            .settings
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let spec = super::run::Spec {
            provider: id.to_owned(),
            bin,
            model,
            prompt: "This is a connection check. Reply with the single word: ready".to_owned(),
            course_dir: crate::config::config_dir(),
            no_tools: true,
            ..super::run::Spec::default()
        };
        // shortcut: no three-minute subprocess timeout here; upgrade when a
        // provider CLI starts hanging on the connection check.
        match super::run::RealRunner.run(spec, &mut |_| {}) {
            Ok(result) => {
                let answer = result.text.trim().to_owned();
                let seconds = started.elapsed().as_secs_f64();
                if answer.is_empty() {
                    TestOutcome::failed("the model sent an empty answer".to_owned(), seconds)
                } else {
                    TestOutcome::answered(answer, result.model, seconds)
                }
            }
            Err(error) => TestOutcome::failed(error, started.elapsed().as_secs_f64()),
        }
    }
}

fn build_provider_info(
    id: &str,
    probe: &dyn DetectProbe,
    with_version: bool,
    force_models: bool,
) -> ProviderInfo {
    let info = setup(id);
    let bin = probe.find(id);
    let is_managed = bin.as_deref().is_some_and(super::run::is_managed);
    let path = bin.as_ref().map(|bin| bin.to_string_lossy().into_owned());
    let (version, models) = if with_version {
        if let Some(bin_ref) = bin.as_deref() {
            std::thread::scope(|scope| {
                let ver_handle = scope.spawn(move || {
                    let found = probe.version(bin_ref);
                    (!found.is_empty()).then_some(found)
                });
                let mod_handle =
                    scope.spawn(move || probe.models_for(id, Some(bin_ref), true, force_models));
                let ver = ver_handle.join().unwrap_or(None);
                let mods = mod_handle
                    .join()
                    .unwrap_or_else(|_| probe.models_for(id, Some(bin_ref), false, false));
                (ver, mods)
            })
        } else {
            (None, probe.models_for(id, None, true, force_models))
        }
    } else {
        (None, probe.models_for(id, bin.as_deref(), false, false))
    };
    ProviderInfo {
        id: id.to_owned(),
        name: provider_name(id).to_owned(),
        available: bin.is_some(),
        path,
        version,
        models,
        install_cmd: info.and_then(|setup| nonempty(setup.install_cmd)),
        login_cmd: info.and_then(|setup| nonempty(setup.login_cmd)),
        doc_url: info.and_then(|setup| nonempty(setup.doc_url)),
        can_install: can_install(id).then_some(true),
        managed: is_managed.then_some(true),
    }
}

/// Probes every provider in parallel when `with_version` is true, or runs a fast
/// filesystem-only check (no subprocesses) when `with_version` is false.
fn probe_all(probe: &dyn DetectProbe, with_version: bool, force_models: bool) -> Vec<ProviderInfo> {
    if !with_version {
        return PROVIDER_IDS
            .iter()
            .map(|id| build_provider_info(id, probe, false, false))
            .collect();
    }
    std::thread::scope(|scope| {
        let handles: Vec<_> = PROVIDER_IDS
            .iter()
            .map(|id| scope.spawn(move || build_provider_info(id, probe, true, force_models)))
            .collect();
        handles
            .into_iter()
            .enumerate()
            .map(|(index, handle)| {
                handle.join().unwrap_or_else(|_| {
                    build_provider_info(PROVIDER_IDS[index], probe, false, false)
                })
            })
            .collect()
    })
}

/// Injected probes run in parallel and update the shared cache.
pub fn detect_probed(force: bool, probe: &dyn DetectProbe) -> Vec<ProviderInfo> {
    if !force && let Some(info) = fresh_cached_detection() {
        return info;
    }
    let out = probe_all(probe, true, force);
    set_cache(out.clone());
    out
}

fn nonempty(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.to_owned())
}

#[derive(Default)]
struct DetectCache {
    snapshot: Option<(Instant, Vec<ProviderInfo>)>,
    in_flight: bool,
}

fn cache() -> &'static (Mutex<DetectCache>, Condvar) {
    static CACHE: OnceLock<(Mutex<DetectCache>, Condvar)> = OnceLock::new();
    CACHE.get_or_init(|| (Mutex::new(DetectCache::default()), Condvar::new()))
}

fn providers_cache_valid(info: &[ProviderInfo]) -> bool {
    info.iter().all(|p| {
        !p.available
            || p.path
                .as_deref()
                .is_none_or(|path| path.is_empty() || Path::new(path).is_file())
    })
}

/// Clear the provider detection cache so the next call re-probes binaries.
pub fn invalidate_cache() {
    let (lock, _) = cache();
    let mut guard = lock.lock().unwrap_or_else(|error| error.into_inner());
    guard.snapshot = None;
}

fn fresh_cached_detection() -> Option<Vec<ProviderInfo>> {
    let (lock, _) = cache();
    let guard = lock.lock().unwrap_or_else(|error| error.into_inner());
    match guard.snapshot.as_ref() {
        Some((at, info))
            if at.elapsed() < Duration::from_secs(60) && providers_cache_valid(info) =>
        {
            Some(info.clone())
        }
        _ => None,
    }
}

fn set_cache(info: Vec<ProviderInfo>) {
    let (lock, cvar) = cache();
    let mut guard = lock.lock().unwrap_or_else(|error| error.into_inner());
    guard.snapshot = Some((Instant::now(), info));
    guard.in_flight = false;
    cvar.notify_all();
}

fn finish_real_refresh(force_models: bool) -> Vec<ProviderInfo> {
    let out = probe_all(&RealProbe, true, force_models);
    set_cache(out.clone());
    out
}

fn spawn_background_refresh() {
    let _ = std::thread::Builder::new()
        .name("carrel-detect-providers".into())
        .spawn(|| {
            let _ = finish_real_refresh(false);
        });
}

/// Go's `Detect` + non-blocking cold snapshot:
/// - `force = false`: returns cached providers immediately (refreshing in the
///   background when > 60 s old). While the cold startup warm-up is still in
///   flight, returns a millisecond filesystem-only check (accurate `available`,
///   versions and live CLI models filled in once the background probe completes)
///   so `/api/app` never stalls initial page load.
/// - `force = true`: single-flight parallel re-probe across all provider CLIs,
///   refreshing live CLI model lists too so CLI updates take effect immediately.
pub fn detect(force: bool) -> Vec<ProviderInfo> {
    let (lock, cvar) = cache();
    let mut guard = lock.lock().unwrap_or_else(|error| error.into_inner());
    if !force {
        if let Some((at, info)) = guard.snapshot.as_ref() {
            if !providers_cache_valid(info) {
                guard.snapshot = None;
            } else {
                let info = info.clone();
                let stale = at.elapsed() >= Duration::from_secs(60);
                if stale && !guard.in_flight {
                    guard.in_flight = true;
                    drop(guard);
                    spawn_background_refresh();
                }
                return info;
            }
        }
        if !guard.in_flight {
            guard.in_flight = true;
            drop(guard);
            spawn_background_refresh();
        } else {
            drop(guard);
        }
        return probe_all(&RealProbe, false, false);
    }

    if guard.in_flight {
        while guard.in_flight {
            guard = cvar.wait(guard).unwrap_or_else(|error| error.into_inner());
        }
        if let Some((_, info)) = guard.snapshot.as_ref() {
            return info.clone();
        }
    }
    guard.in_flight = true;
    drop(guard);
    finish_real_refresh(true)
}

/// Interactive provider sign-in handoff; tests leave this absent for 204-only checks.
pub trait SignInLauncher: Send + Sync {
    fn sign_in(&self, id: &str) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RealSignInLauncher;

impl SignInLauncher for RealSignInLauncher {
    fn sign_in(&self, id: &str) -> Result<(), String> {
        if !valid_provider(id) {
            return Err(format!("unknown provider {id}"));
        }
        let login = login_command(id);
        if login.is_empty() {
            return Err(format!("{} needs no sign-in", provider_name(id)));
        }
        let Some(bin) = find_binary(id) else {
            return Err(format!("{} is not installed", provider_name(id)));
        };
        let args: Vec<&str> = login.split_whitespace().skip(1).collect();
        open_terminal(&bin, &args)
    }
}

/// Opens a new terminal window running `bin args...` for interactive provider login.
pub fn open_terminal(bin: &Path, args: &[&str]) -> Result<(), String> {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("cmd");
        cmd.arg("/c")
            .arg("start")
            .arg("Carrel sign-in")
            .arg("cmd")
            .arg("/k")
            .arg(bin)
            .args(args);
        cmd.spawn()
            .map(|_| ())
            .map_err(|error| format!("cannot open terminal: {error}"))
    }
    #[cfg(target_os = "macos")]
    {
        let shell_quote = |value: &str| format!("'{}'", value.replace('\'', "'\\''"));
        let mut line = shell_quote(&bin.to_string_lossy());
        for arg in args {
            line.push(' ');
            line.push_str(&shell_quote(arg));
        }
        let script = format!(
            "tell application \"Terminal\" to do script \"{}\"",
            line.replace('\"', "\\\"")
        );
        Command::new("osascript")
            .arg("-e")
            .arg(script)
            .arg("-e")
            .arg("tell application \"Terminal\" to activate")
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("cannot open Terminal: {error}"))
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        for prefix in [
            ["x-terminal-emulator", "-e"],
            ["gnome-terminal", "--"],
            ["konsole", "-e"],
            ["xterm", "-e"],
        ] {
            if let Some(term) = crate::procutil::find_in_path(&[prefix[0]]) {
                return Command::new(term)
                    .arg(prefix[1])
                    .arg(bin)
                    .args(args)
                    .spawn()
                    .map(|_| ())
                    .map_err(|error| format!("cannot open terminal: {error}"));
            }
        }
        let mut full = vec![bin.to_string_lossy().into_owned()];
        full.extend(args.iter().map(|arg| (*arg).to_owned()));
        Err(format!(
            "no terminal program found: run {} in a terminal",
            full.join(" ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{ProviderInfo, detect_probed, version_from_output};
    use std::path::{Path, PathBuf};

    struct FakeProbe;

    impl super::DetectProbe for FakeProbe {
        fn find(&self, id: &str) -> Option<PathBuf> {
            (id == "codex").then(|| PathBuf::from("/fake/codex"))
        }

        fn version(&self, _bin: &Path) -> String {
            "1.2.3".to_owned()
        }

        fn models(&self, id: &str) -> Vec<String> {
            vec![format!("{id}-model")]
        }
    }

    #[test]
    fn detection_marks_only_found_providers_available() {
        let found: Vec<ProviderInfo> = detect_probed(true, &FakeProbe)
            .into_iter()
            .filter(|info| info.available)
            .collect();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "codex");
        assert_eq!(found[0].version.as_deref(), Some("1.2.3"));
        assert_eq!(found[0].models, vec!["codex-model".to_owned()]);
        assert_eq!(found[0].login_cmd.as_deref(), Some("codex login"));
    }

    #[test]
    fn version_parser_takes_first_number() {
        assert_eq!(
            version_from_output("codex-cli 1.2.3\nother 9.9"),
            Some("1.2.3".into())
        );
        assert_eq!(version_from_output("no version here"), None);
    }

    #[test]
    fn dynamic_local_model_readers_discover_provider_catalogs() {
        let tmp = tempfile::tempdir().unwrap();

        // Codex: config.toml + models_cache.json (skipping visibility == "hide")
        let codex = tmp.path().join("codex");
        std::fs::create_dir_all(&codex).unwrap();
        std::fs::write(codex.join("config.toml"), "model = \"gpt-6-luna\"\n[mcp]\n").unwrap();
        std::fs::write(
            codex.join("models_cache.json"),
            r#"{"models":[
                {"slug":"gpt-reserve","visibility":"hide"},
                {"slug":"gpt-5.6-terra","visibility":"list"},
                {"slug":"gpt-6-luna","visibility":"list"}
            ]}"#,
        )
        .unwrap();
        assert_eq!(
            super::codex_models_in(&codex),
            vec!["gpt-6-luna", "gpt-5.6-terra"]
        );

        // Claude: settings.json + stats-cache.json + aliases
        let claude = tmp.path().join("claude");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::write(claude.join("settings.json"), r#"{"model":"claude-custom"}"#).unwrap();
        std::fs::write(
            claude.join("stats-cache.json"),
            r#"{"modelUsage":{"claude-opus-5":{}}}"#,
        )
        .unwrap();
        assert_eq!(
            super::claude_models_in(&claude),
            vec!["claude-custom", "claude-opus-5", "opus", "sonnet", "haiku"]
        );

        // Cline: lastUsedProvider first, then other configured providers
        let cline_settings = tmp.path().join("cline").join("data").join("settings");
        std::fs::create_dir_all(&cline_settings).unwrap();
        std::fs::write(
            cline_settings.join("providers.json"),
            r#"{"lastUsedProvider":"cline","providers":{
                "cline":{"settings":{"model":"recursive/flint-v1.0:free"}},
                "openai":{"settings":{"model":"gpt-5.6"}}
            }}"#,
        )
        .unwrap();
        assert_eq!(
            super::cline_models_in(&tmp.path().join("cline")),
            vec!["recursive/flint-v1.0:free", "gpt-5.6"]
        );

        // Copilot: env + config.json
        let copilot = tmp.path().join("copilot");
        std::fs::create_dir_all(&copilot).unwrap();
        std::fs::write(
            copilot.join("config.json"),
            r#"{"model":"claude-sonnet-4.6"}"#,
        )
        .unwrap();
        assert_eq!(
            super::copilot_models_in(&copilot, Some("gpt-5.2")),
            vec!["gpt-5.2", "claude-sonnet-4.6"]
        );
    }
}
