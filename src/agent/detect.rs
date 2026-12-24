//! Provider discovery and setup metadata, ported from Go's `agent/detect.go`.
//! Probe calls are behind a trait so doctor and route tests stay offline.

use crate::config::Config;
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::VecDeque,
    env,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signed_in: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_key: Option<bool>,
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
        "cursor" => "Cursor",
        "kiro" => "Kiro",
        "cline" => "Cline",
        "opencode" => "OpenCode",
        "kilo" => "Kilo Code",
        "qwen" => "Qwen Code",
        "aider" => "Aider",
        "goose" => "Goose",
        "crush" => "Crush",
        "amp" => "Amp",
        "deepseek" => "DeepSeek Harness",
        "hermes" => "Hermes Agent",
        "pi" => "Pi",
        "grok" => "Grok Build",
        "http" => "HTTP (OpenAI-compatible)",
        _ => id,
    }
}

pub fn setup(id: &str) -> Option<ProviderSetup> {
    let install = match id {
        "claude" => "npm install -g @anthropic-ai/claude-code",
        "codex" => "npm install -g @openai/codex",
        "copilot" => "npm install -g @github/copilot",
        "kilo" => "npm install -g @kilocode/cli",
        "cline" => "npm install -g cline",
        "cursor" if cfg!(windows) => "irm 'https://cursor.com/install?win32=true' | iex",
        "cursor" => "curl https://cursor.com/install -fsS | bash",
        "kiro" if !cfg!(windows) => "curl -fsSL https://cli.kiro.dev/install | bash",
        "qwen" => "npm install -g @qwen-code/qwen-code",
        "aider" => "python -m pip install aider-chat",
        "goose" => {
            "curl -fsSL https://github.com/block/goose/releases/download/stable/download_cli.sh | bash"
        }
        "crush" => "npm install -g @charmland/crush",
        "amp" => "npm install -g @sourcegraph/amp",
        "grok" => "curl -fsSL https://x.ai/cli/unified/install.sh | bash",
        _ => "",
    };
    let login = match id {
        "claude" => "claude",
        "codex" => "codex login",
        "antigravity" => "agy login",
        "copilot" => "copilot login",
        "cursor" => "cursor-agent login",
        "cline" => "cline auth",
        "kiro" => "kiro-cli login",
        "qwen" => "qwen",
        "goose" => "goose configure",
        "crush" => "crush",
        "amp" => "amp login",
        "grok" => "grok login",
        _ => "",
    };
    let doc = match id {
        "claude" => "https://docs.anthropic.com/en/docs/claude-code/setup",
        "codex" => "https://developers.openai.com/codex/cli",
        "antigravity" => "https://antigravity.google/docs/install?tab=cli",
        "copilot" => "https://docs.github.com/en/copilot/how-tos/copilot-cli",
        "cursor" => "https://cursor.com/docs/cli/installation",
        "kiro" => "https://kiro.dev/docs/cli/installation/",
        "cline" => "https://docs.cline.bot/cline-cli/getting-started",
        "opencode" => "https://opencode.ai/docs",
        "kilo" => "https://kilo.ai/docs/cli",
        "qwen" => "https://qwenlm.github.io/qwen-code-docs/",
        "aider" => "https://aider.chat/docs/",
        "goose" => "https://block.github.io/goose/",
        "crush" => "https://crush.charm.land/",
        "amp" => "https://ampcode.com/docs",
        "deepseek" => "https://github.com/deepseek-ai/deepseek-harness",
        "hermes" => "https://hermesagent.com/docs/user-guide/cli",
        "pi" => "https://docs.earendil.com/pi/latest/cli",
        "grok" => "https://docs.grok.com/build/cli/headless-scripting",
        _ => "",
    };
    valid_provider(id).then_some(ProviderSetup {
        install_cmd: install,
        login_cmd: login,
        doc_url: doc,
    })
}

pub fn can_install(id: &str) -> bool {
    id == "opencode"
}

pub fn login_command(id: &str) -> &'static str {
    setup(id).map_or("", |info| info.login_cmd)
}

fn binary_names(id: &str) -> &'static [&'static str] {
    match id {
        "antigravity" => &["agy"],
        "cursor" => &["cursor-agent"],
        "kiro" => &["kiro-cli"],
        "deepseek" => &["dsh"],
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
        ] {
            dirs.push(home.join(tail));
        }
    }
    if cfg!(windows) {
        for (key, tail) in [
            ("APPDATA", "npm"),
            ("APPDATA", "npm/node_modules/@opencode/cli/bin"),
            ("LOCALAPPDATA", "Programs/claude"),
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

/// Returns `true` when `bin` is a script whose shebang invokes `node`
/// (`#!/usr/bin/env node`, `#!/usr/bin/env -S node`, `#!/usr/bin/node`, etc.).
pub(crate) fn uses_env_node(bin: &Path) -> bool {
    use std::io::Read as _;
    let Ok(mut file) = std::fs::File::open(bin) else {
        return false;
    };
    let mut buf = [0u8; 160];
    let Ok(n) = file.read(&mut buf) else {
        return false;
    };
    if n < 2 || &buf[..2] != b"#!" {
        return false;
    }
    let first_line = String::from_utf8_lossy(&buf[..n]);
    let shebang = first_line.lines().next().unwrap_or("").trim();
    let rest = shebang.trim_start_matches("#!").trim();
    let mut parts = rest.split_whitespace();
    let Some(interp) = parts.next() else {
        return false;
    };
    if interp == "node" || interp.ends_with("/node") {
        return true;
    }
    if interp == "env" || interp.ends_with("/env") {
        for part in parts {
            if part.starts_with('-') {
                continue;
            }
            return part == "node" || part.ends_with("/node");
        }
    }
    false
}

/// Extra directories where Node.js may live when Carrel is launched from a
/// desktop launcher or non-login shell without sourcing shell rc files.
pub(crate) fn node_search_dirs() -> Vec<PathBuf> {
    let mut dirs = candidate_dirs();
    if let Some(home) = crate::fsutil::home_dir() {
        // nvm stores each version under ~/.nvm/versions/node/<ver>/bin.
        let nvm_versions = home.join(".nvm").join("versions").join("node");
        if let Ok(entries) = std::fs::read_dir(nvm_versions) {
            let mut found: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|entry| entry.path().join("bin"))
                .filter(|path| path.is_dir())
                .collect();
            // Sort descending so newer Node versions are tried first.
            found.sort_by(|a, b| b.cmp(a));
            dirs.extend(found);
        }
        for tail in [
            ".local/share/fnm/aliases/default/bin",
            ".fnm/aliases/default/bin",
            ".asdf/shims",
            ".local/share/mise/shims",
            ".nodenv/shims",
        ] {
            dirs.push(home.join(tail));
        }
    }
    if cfg!(windows) {
        if let Some(nvm) = env_dir("NVM_SYMLINK") {
            dirs.push(nvm);
        }
        if let Some(local) = env_dir("LOCALAPPDATA") {
            dirs.push(local.join("Volta").join("bin"));
        }
        if let Some(pf86) = env_dir("ProgramFiles(x86)") {
            dirs.push(pf86.join("nodejs"));
        }
    }
    dirs
}

/// Directory containing a usable `node` executable, searching `PATH` and
/// common Node version-manager locations.
pub(crate) fn find_node_dir() -> Option<PathBuf> {
    let node_name = if cfg!(windows) { "node.exe" } else { "node" };
    let mut shim = None;
    if let Some(path_env) = env::var_os("PATH") {
        for dir in env::split_paths(&path_env) {
            if let Some(found) = crate::procutil::check_executable(&dir, "node", &mut shim) {
                return found.parent().map(Path::to_path_buf);
            }
            if is_file(&dir.join(node_name)) {
                return Some(dir);
            }
        }
    }
    for dir in node_search_dirs() {
        if let Some(found) = crate::procutil::check_executable(&dir, "node", &mut shim) {
            return found.parent().map(Path::to_path_buf);
        }
        if is_file(&dir.join(node_name)) {
            return Some(dir);
        }
    }
    shim.and_then(|path| path.parent().map(Path::to_path_buf))
}

/// The desktop executable can be found under the same name as the CLI.
fn is_opencode_desktop(path: &Path) -> bool {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    path.components().any(|component| {
        let name = component.as_os_str().to_string_lossy().to_ascii_lowercase();
        matches!(name.as_str(), "opencode.app" | "opencode desktop.app")
            || name.starts_with("opencode-desktop")
            || name.ends_with(".appimage")
            || name.ends_with(".desktop")
    })
}

fn can_probe_opencode(bin: &Path) -> bool {
    super::opencode::is_managed(bin)
        && bin
            .symlink_metadata()
            .is_ok_and(|metadata| metadata.is_file())
        && !is_opencode_desktop(bin)
}

/// Go's `FindBinary`: `$CARREL_<ID>`, PATH, common folders, managed copy.
/// If the PATH/candidate hit is a `#!/usr/bin/env node` wrapper while `node`
/// is absent, prefers Carrel's standalone managed binary when present.
pub fn find_binary(id: &str) -> Option<PathBuf> {
    let candidate_ok = |path: &Path| id != "opencode" || !is_opencode_desktop(path);
    let override_key = format!("CARREL_{}", id.to_uppercase());
    if let Some(path) = env_dir(&override_key)
        && is_file(&path)
        && candidate_ok(&path)
    {
        return Some(path);
    }
    let managed = super::opencode::managed_path_for(id).filter(|path| is_file(path));
    if id == "opencode" && managed.as_deref().is_some_and(can_probe_opencode) {
        return managed;
    }
    let names = names(id);
    let mut shim = None;
    let mut found = None;
    if let Some(path_env) = env::var_os("PATH") {
        for dir in env::split_paths(&path_env) {
            for name in &names {
                if let Some(path) = crate::procutil::check_executable(&dir, name, &mut shim)
                    && candidate_ok(&path)
                {
                    found = Some(path);
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
    }
    if found.is_none() {
        for dir in candidate_dirs() {
            for name in &names {
                if let Some(path) = crate::procutil::check_executable(&dir, name, &mut shim)
                    && candidate_ok(&path)
                {
                    found = Some(path);
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
    }
    let candidate = found.or(shim.filter(|path| candidate_ok(path)));
    if let Some(path) = candidate {
        if uses_env_node(&path) && find_node_dir().is_none() && managed.is_some() {
            return managed;
        }
        return Some(path);
    }
    managed.filter(|path| candidate_ok(path))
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

const VERSION_TIMEOUT: Duration = Duration::from_secs(10);
const PROBE_WORKERS: usize = 3;

/// Runs `<bin> --version` with a 10 s tree-kill watchdog so a wedged CLI
/// cannot stall detection or leave `.cmd` child processes orphaned on Windows.
pub fn version(bin: &Path) -> String {
    let mut command = Command::new(bin);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    crate::procutil::hide_window(&mut command);
    crate::procutil::configure_process_group(&mut command);
    let child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            tracing::debug!(bin = %bin.display(), error = %error, "failed to spawn CLI for --version");
            return String::new();
        }
    };
    let pid = child.id();
    let done = Arc::new(AtomicBool::new(false));
    let timed_out = Arc::new(AtomicBool::new(false));
    let done_bg = Arc::clone(&done);
    let timed_out_bg = Arc::clone(&timed_out);
    std::thread::spawn(move || {
        let deadline = Instant::now() + VERSION_TIMEOUT;
        while !done_bg.load(Ordering::Relaxed) {
            let now = Instant::now();
            if now >= deadline {
                timed_out_bg.store(true, Ordering::Relaxed);
                super::run::kill_tree(pid);
                break;
            }
            std::thread::sleep((deadline - now).min(Duration::from_millis(100)));
        }
    });
    let output = child.wait_with_output();
    done.store(true, Ordering::Relaxed);
    let Ok(out) = output else {
        return String::new();
    };
    if timed_out.load(Ordering::Relaxed) {
        tracing::warn!(bin = %bin.display(), "CLI --version probe timed out");
        return String::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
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

pub fn default_models(id: &str) -> Vec<String> {
    match id {
        "claude" => match crate::fsutil::home_dir() {
            Some(home) => claude_models_in(&home.join(".claude")),
            None => ["opus", "sonnet", "haiku"].map(str::to_owned).to_vec(),
        },
        "codex" => env_dir("CODEX_HOME")
            .or_else(|| crate::fsutil::home_dir().map(|h| h.join(".codex")))
            .map(|dir| codex_models_in(&dir))
            .unwrap_or_default(),
        "opencode" => super::opencode::free_models("balanced"),
        "kilo" => vec!["kilo/kilo-auto/free".to_owned()],
        "copilot" => {
            let env_model = env::var("COPILOT_MODEL").ok();
            crate::fsutil::home_dir()
                .map(|home| {
                    let copilot_dir = home.join(".copilot");
                    let mut models = Vec::new();
                    if let Some(m) = env_model.as_deref() {
                        push_unique(&mut models, m);
                    }
                    for name in ["config.json", "settings.json"] {
                        if let Ok(raw) = std::fs::read_to_string(copilot_dir.join(name))
                            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
                        {
                            if let Some(m) = val.get("model").and_then(serde_json::Value::as_str) {
                                push_unique(&mut models, m);
                            }
                            if let Some(arr) =
                                val.get("models").and_then(serde_json::Value::as_array)
                            {
                                for item in arr {
                                    if let Some(m) = item.as_str() {
                                        push_unique(&mut models, m);
                                    }
                                }
                            }
                        }
                    }
                    models
                })
                .unwrap_or_default()
        }
        _ => crate::model::PROVIDER_MODELS
            .iter()
            .find(|(provider, _)| *provider == id)
            .map(|(_, models)| {
                models
                    .iter()
                    .filter(|model| !model.is_empty())
                    .map(|model| (*model).to_owned())
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// The seam doctor and route tests replace. Production uses `RealProbe`.
pub trait DetectProbe: Send + Sync {
    fn find(&self, id: &str) -> Option<PathBuf>;
    fn version(&self, bin: &Path) -> String;
    fn version_for(&self, _id: &str, bin: &Path) -> String {
        self.version(bin)
    }
    fn models(&self, id: &str) -> Vec<String>;
    fn models_for(&self, id: &str, _bin: Option<&Path>, _live: bool, _force: bool) -> Vec<String> {
        self.models(id)
    }
    #[cfg(feature = "quotas")]
    fn quota_observations(&self) -> Result<super::quota::Quotas, super::quota::ExportError> {
        Ok(super::quota::observations())
    }
    #[cfg(feature = "quotas")]
    fn refresh_quota(&self, _id: &str) -> Vec<super::quota::QuotaWindow> {
        Vec::new()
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

    fn version_for(&self, id: &str, bin: &Path) -> String {
        if id == "opencode" && !can_probe_opencode(bin) {
            return String::new();
        }
        self.version(bin)
    }

    fn models(&self, id: &str) -> Vec<String> {
        let bin = find_binary(id);
        self.models_for(id, bin.as_deref(), true, false)
    }

    fn models_for(&self, id: &str, bin: Option<&Path>, live: bool, force: bool) -> Vec<String> {
        if matches!(id, "opencode" | "antigravity" | "kilo" | "cursor" | "kiro") {
            // Only Carrel's downloaded executable is safe for automatic
            // metadata probes. An arbitrary PATH entry might open the GUI.
            let unattended_opencode = id == "opencode" && !bin.is_some_and(can_probe_opencode);
            if !live || unattended_opencode {
                if let Some(cached) =
                    super::opencode::cached_live_models_for(id, bin, !unattended_opencode)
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

    #[cfg(feature = "quotas")]
    fn quota_observations(&self) -> Result<super::quota::Quotas, super::quota::ExportError> {
        let live = super::quota::observations();
        let Some(file) = std::env::var_os("CARREL_QUOTA_FILE") else {
            return Ok(live);
        };
        super::quota::with_export(live, Path::new(&file), crate::timeutil::now_unix_secs())
    }

    #[cfg(feature = "quotas")]
    fn refresh_quota(&self, id: &str) -> Vec<super::quota::QuotaWindow> {
        super::quota::refresh(id)
    }

    fn test(&self, id: &str) -> TestOutcome {
        if id == "http" {
            let cfg = super::http::active_config();
            if !cfg.is_configured() {
                return TestOutcome::not_installed(id);
            }
            let started = Instant::now();
            let spec = super::run::Spec {
                provider: id.to_owned(),
                model: cfg.model.clone(),
                prompt: "This is a connection check. Reply with the single word: ready".to_owned(),
                no_tools: true,
                timeout: Some(Duration::from_secs(30)),
                ..super::run::Spec::default()
            };
            return match super::http::run_http_with_config(spec, &cfg, &mut |_| {}, &mut |_| {}) {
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
            };
        }
        let Some(bin) = self.find(id) else {
            return TestOutcome::not_installed(id);
        };
        let started = Instant::now();
        let settings = Config::load().settings;
        let configured_provider = settings
            .get("provider")
            .and_then(Value::as_str)
            .unwrap_or("");
        // Only pass the saved model when testing the provider that owns it;
        // sending another provider's model causes validation errors (e.g. Kiro).
        let model = if configured_provider == id {
            settings
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned()
        } else {
            String::new()
        };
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
            Err(error) => TestOutcome::failed(
                super::run::humanize_provider_error(id, &error),
                started.elapsed().as_secs_f64(),
            ),
        }
    }
}

fn build_provider_info(
    id: &str,
    probe: &dyn DetectProbe,
    with_version: bool,
    force_models: bool,
) -> ProviderInfo {
    if id == "http" {
        let cfg = super::http::active_config();
        let configured = cfg.is_configured();
        let models = if !cfg.model.is_empty() {
            vec![cfg.model]
        } else {
            Vec::new()
        };
        return ProviderInfo {
            id: id.to_owned(),
            name: provider_name(id).to_owned(),
            available: configured,
            path: None,
            version: None,
            models,
            install_cmd: None,
            login_cmd: None,
            doc_url: None,
            can_install: None,
            managed: None,
            installed: Some(configured),
            signed_in: Some(true),
            has_key: Some(!cfg.api_key.is_empty()),
        };
    }
    let info = setup(id);
    let bin = probe.find(id);
    let is_managed = bin
        .as_deref()
        .is_some_and(|path| super::opencode::is_managed_for(id, path));
    let path = bin.as_ref().map(|bin| bin.to_string_lossy().into_owned());
    // Run --version and live model discovery sequentially per provider so a
    // single CLI never contends with itself and overall subprocess concurrency
    // stays bounded by the worker pool.
    let (version, models) = if with_version {
        if let Some(bin_ref) = bin.as_deref() {
            let found = probe.version_for(id, bin_ref);
            let ver = (!found.is_empty()).then_some(found);
            let mods = probe.models_for(id, Some(bin_ref), true, force_models);
            (ver, mods)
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
        installed: None,
        signed_in: None,
        has_key: None,
    }
}

/// Probes providers with a bounded worker pool when `with_version` is true
/// (avoiding Windows process-creation contention when many CLIs are installed),
/// or runs a fast filesystem-only check (no subprocesses) when `with_version`
/// is false. When `preferred` is set, that provider is queued first so the
/// active provider's live catalog is discovered promptly while preserving
/// canonical `PROVIDER_IDS` order in the returned list.
fn probe_all(
    probe: &dyn DetectProbe,
    with_version: bool,
    force_models: bool,
    preferred: Option<&str>,
) -> Vec<ProviderInfo> {
    if !with_version {
        return PROVIDER_IDS
            .iter()
            .map(|id| build_provider_info(id, probe, false, false))
            .collect();
    }
    let mut order: VecDeque<(usize, &'static str)> = VecDeque::with_capacity(PROVIDER_IDS.len());
    if let Some(pref) = preferred
        && let Some((idx, &id)) = PROVIDER_IDS.iter().enumerate().find(|(_, id)| **id == pref)
    {
        order.push_back((idx, id));
    }
    for (idx, &id) in PROVIDER_IDS.iter().enumerate() {
        if preferred != Some(id) {
            order.push_back((idx, id));
        }
    }
    let queue = Mutex::new(order);
    let results: Mutex<Vec<Option<ProviderInfo>>> = Mutex::new(vec![None; PROVIDER_IDS.len()]);
    let workers = PROBE_WORKERS.min(PROVIDER_IDS.len()).max(1);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let queue_ref = &queue;
            let results_ref = &results;
            scope.spawn(move || {
                loop {
                    let next = queue_ref
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .pop_front();
                    let Some((idx, id)) = next else {
                        break;
                    };
                    let info = build_provider_info(id, probe, true, force_models);
                    results_ref.lock().unwrap_or_else(|e| e.into_inner())[idx] = Some(info);
                }
            });
        }
    });
    results
        .into_inner()
        .unwrap_or_else(|e| e.into_inner())
        .into_iter()
        .enumerate()
        .map(|(index, item)| {
            item.unwrap_or_else(|| build_provider_info(PROVIDER_IDS[index], probe, false, false))
        })
        .collect()
}

/// Injected probes run through the bounded worker pool and update the shared cache.
pub fn detect_probed(force: bool, probe: &dyn DetectProbe) -> Vec<ProviderInfo> {
    if !force && let Some(info) = fresh_cached_detection() {
        return info;
    }
    let out = probe_all(probe, true, force, None);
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
    in_flight_forced: bool,
}

type RefreshHook = Arc<dyn Fn() + Send + Sync>;

fn refresh_hook() -> &'static Mutex<Option<RefreshHook>> {
    static HOOK: OnceLock<Mutex<Option<RefreshHook>>> = OnceLock::new();
    HOOK.get_or_init(|| Mutex::new(None))
}

/// Registers a callback invoked whenever background or forced provider
/// detection produces an updated snapshot (wired to SSE in `serve`).
pub fn set_refresh_hook(hook: RefreshHook) {
    let mut guard = refresh_hook().lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(hook);
}

fn notify_refresh_hook() {
    let hook = refresh_hook()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if let Some(hook) = hook {
        hook();
    }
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
    let changed = {
        let mut guard = lock.lock().unwrap_or_else(|error| error.into_inner());
        let changed = guard
            .snapshot
            .as_ref()
            .is_none_or(|(_, prev)| *prev != info);
        guard.snapshot = Some((Instant::now(), info));
        guard.in_flight = false;
        guard.in_flight_forced = false;
        cvar.notify_all();
        changed
    };
    if changed {
        notify_refresh_hook();
    }
}

fn configured_provider() -> Option<String> {
    Config::load()
        .settings
        .get("provider")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// RAII guard ensuring `DetectCache::in_flight` is always cleared and waiters
/// are woken even if a refresh thread panics or fails to spawn.
struct InFlightGuard {
    active: bool,
}

impl InFlightGuard {
    fn new() -> Self {
        Self { active: true }
    }

    fn clear_now(&mut self) {
        if self.active {
            self.active = false;
            clear_in_flight();
        }
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.clear_now();
    }
}

fn clear_in_flight() {
    let (lock, cvar) = cache();
    let mut guard = lock.lock().unwrap_or_else(|error| error.into_inner());
    guard.in_flight = false;
    guard.in_flight_forced = false;
    cvar.notify_all();
}

fn finish_real_refresh(force_models: bool) -> Vec<ProviderInfo> {
    let mut flight = InFlightGuard::new();
    let preferred = configured_provider();
    let out = probe_all(&RealProbe, true, force_models, preferred.as_deref());
    flight.active = false;
    set_cache(out.clone());
    out
}

fn spawn_background_refresh() {
    let spawned = std::thread::Builder::new()
        .name("carrel-detect-providers".into())
        .spawn(|| {
            let _ = finish_real_refresh(false);
        });
    if let Err(error) = spawned {
        tracing::warn!(error = %error, "failed to spawn provider detection refresh thread");
        clear_in_flight();
    }
}

/// Go's `Detect` + non-blocking cold snapshot:
/// - `force = false`: returns cached providers immediately (refreshing in the
///   background when > 60 s old). While the cold startup warm-up is still in
///   flight, returns a millisecond filesystem-only check hydrated with the
///   persisted live model cache so `/api/app` never stalls initial page load.
/// - `force = true`: single-flight bounded re-probe across all provider CLIs,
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
                    guard.in_flight_forced = false;
                    drop(guard);
                    spawn_background_refresh();
                }
                return info;
            }
        }
        if !guard.in_flight {
            guard.in_flight = true;
            guard.in_flight_forced = false;
            drop(guard);
            spawn_background_refresh();
        } else {
            drop(guard);
        }
        return probe_all(&RealProbe, false, false, None);
    }

    if guard.in_flight {
        let was_forced = guard.in_flight_forced;
        while guard.in_flight {
            guard = cvar.wait(guard).unwrap_or_else(|error| error.into_inner());
        }
        if was_forced && let Some((_, info)) = guard.snapshot.as_ref() {
            return info.clone();
        }
    }
    guard.in_flight = true;
    guard.in_flight_forced = true;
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
        // Hides only this helper: `start` opens the sign-in terminal itself.
        crate::procutil::hide_window(&mut cmd);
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

    #[cfg(unix)]
    #[test]
    fn unmanaged_opencode_is_never_run_for_detection() {
        use super::{DetectProbe as _, RealProbe};
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().unwrap();
        let launch = dir.path().join("launch");
        let binary = dir.path().join("opencode");
        std::fs::write(
            &binary,
            format!("#!/bin/sh\ntouch '{}'\nexit 1\n", launch.display()),
        )
        .unwrap();
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();

        assert!(RealProbe.version_for("opencode", &binary).is_empty());
        assert!(
            !launch.exists(),
            "version discovery ran an unverified binary"
        );
        // Both normal background detection and a forced Settings refresh.
        for force in [false, true] {
            let models = RealProbe.models_for("opencode", Some(&binary), true, force);
            assert!(!models.is_empty());
            assert!(!launch.exists(), "model discovery ran an unverified binary");
        }
    }

    #[test]
    fn detection_marks_only_found_providers_available() {
        // Ignore `http`, which reflects the host's real config.json on disk.
        let found: Vec<ProviderInfo> = detect_probed(true, &FakeProbe)
            .into_iter()
            .filter(|info| info.available && info.id != "http")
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
    }

    #[test]
    fn probe_all_bounds_concurrency_and_prioritizes_active_provider() {
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct CountingProbe {
            active: AtomicUsize,
            peak: AtomicUsize,
            started: Mutex<Vec<String>>,
        }

        impl super::DetectProbe for CountingProbe {
            fn find(&self, id: &str) -> Option<PathBuf> {
                Some(PathBuf::from(format!("/fake/{id}")))
            }

            fn version(&self, bin: &Path) -> String {
                let id = bin.file_name().unwrap().to_string_lossy().into_owned();
                self.started.lock().unwrap().push(id);
                let cur = self.active.fetch_add(1, Ordering::SeqCst) + 1;
                self.peak.fetch_max(cur, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(15));
                self.active.fetch_sub(1, Ordering::SeqCst);
                "1.0.0".to_owned()
            }

            fn models(&self, id: &str) -> Vec<String> {
                let cur = self.active.fetch_add(1, Ordering::SeqCst) + 1;
                self.peak.fetch_max(cur, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(15));
                self.active.fetch_sub(1, Ordering::SeqCst);
                vec![format!("{id}-live")]
            }
        }

        let probe = CountingProbe {
            active: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
            started: Mutex::new(Vec::new()),
        };
        let list = super::probe_all(&probe, true, true, Some("opencode"));
        assert_eq!(list.len(), super::PROVIDER_IDS.len());
        // Canonical PROVIDER_IDS order is preserved in the output.
        for (item, expected_id) in list.iter().zip(super::PROVIDER_IDS.iter()) {
            assert_eq!(item.id, *expected_id);
            if *expected_id != "http" {
                assert_eq!(item.models, vec![format!("{expected_id}-live")]);
            }
        }
        // Concurrency never exceeds PROBE_WORKERS (never 2x fork-storm per provider).
        assert!(probe.peak.load(Ordering::SeqCst) <= super::PROBE_WORKERS);
        // Active provider ("opencode") is dispatched among the initial worker batch.
        let started = probe.started.lock().unwrap();
        let oc_pos = started.iter().position(|id| id == "opencode").unwrap();
        assert!(oc_pos < super::PROBE_WORKERS);
    }

    #[test]
    fn in_flight_guard_clears_flag_on_panic() {
        let (lock, _) = super::cache();
        {
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            guard.in_flight = true;
            guard.in_flight_forced = true;
        }
        let res = std::panic::catch_unwind(|| {
            let _flight = super::InFlightGuard::new();
            panic!("boom");
        });
        assert!(res.is_err());
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        assert!(!guard.in_flight);
        assert!(!guard.in_flight_forced);
    }

    #[test]
    fn provider_metadata_is_complete_for_every_registered_id() {
        for id in super::PROVIDER_IDS {
            assert!(!super::provider_name(id).is_empty(), "{id} has no name");
            let info = super::setup(id).unwrap_or_else(|| panic!("{id} has no setup info"));
            if *id != "http" {
                assert!(!info.doc_url.is_empty(), "{id} has no doc url");
            }
        }
    }

    #[test]
    fn binary_names_cover_known_aliases() {
        assert_eq!(super::binary_names("antigravity"), &["agy"]);
        assert_eq!(super::binary_names("cursor"), &["cursor-agent"]);
        assert_eq!(super::binary_names("kiro"), &["kiro-cli"]);
        assert_eq!(super::binary_names("deepseek"), &["dsh"]);
        assert_eq!(super::binary_names("claude"), &["__id__"]);
        assert!(super::can_install("opencode"));
        assert!(!super::can_install("claude"));
    }
}
