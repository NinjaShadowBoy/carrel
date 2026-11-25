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

pub fn default_models(id: &str) -> Vec<String> {
    match id {
        "claude" => ["opus", "sonnet", "haiku"].map(str::to_owned).to_vec(),
        "antigravity" => [
            "gemini-3.8-flash-low",
            "gemini-3.8-flash-medium",
            "gemini-3.8-flash-high",
        ]
        .map(str::to_owned)
        .to_vec(),
        "copilot" => vec!["gpt-4.1".to_owned()],
        "cursor" | "kiro" => vec!["auto".to_owned()],
        "opencode" => super::opencode::free_models("balanced"),
        "kilo" => vec![super::kilo::KILO_AUTO_FREE.to_owned()],
        "cline" => vec!["cline/free".to_owned()],
        _ => Vec::new(),
    }
}

/// The seam doctor and route tests replace. Production uses `RealProbe`.
pub trait DetectProbe: Send + Sync {
    fn find(&self, id: &str) -> Option<PathBuf>;
    fn version(&self, bin: &Path) -> String;
    fn models(&self, id: &str) -> Vec<String>;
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

fn build_provider_info(id: &str, probe: &dyn DetectProbe, with_version: bool) -> ProviderInfo {
    let info = setup(id);
    let bin = probe.find(id);
    let is_managed = bin.as_deref().is_some_and(super::run::is_managed);
    let path = bin.as_ref().map(|bin| bin.to_string_lossy().into_owned());
    let version = if with_version {
        bin.as_ref().and_then(|bin| {
            let found = probe.version(bin);
            (!found.is_empty()).then_some(found)
        })
    } else {
        None
    };
    ProviderInfo {
        id: id.to_owned(),
        name: provider_name(id).to_owned(),
        available: bin.is_some(),
        path,
        version,
        models: probe.models(id),
        install_cmd: info.and_then(|setup| nonempty(setup.install_cmd)),
        login_cmd: info.and_then(|setup| nonempty(setup.login_cmd)),
        doc_url: info.and_then(|setup| nonempty(setup.doc_url)),
        can_install: can_install(id).then_some(true),
        managed: is_managed.then_some(true),
    }
}

/// Probes every provider in parallel when `with_version` is true, or runs a fast
/// filesystem-only check (no subprocesses) when `with_version` is false.
fn probe_all(probe: &dyn DetectProbe, with_version: bool) -> Vec<ProviderInfo> {
    if !with_version {
        return PROVIDER_IDS
            .iter()
            .map(|id| build_provider_info(id, probe, false))
            .collect();
    }
    std::thread::scope(|scope| {
        let handles: Vec<_> = PROVIDER_IDS
            .iter()
            .map(|id| scope.spawn(move || build_provider_info(id, probe, true)))
            .collect();
        handles
            .into_iter()
            .enumerate()
            .map(|(index, handle)| {
                handle
                    .join()
                    .unwrap_or_else(|_| build_provider_info(PROVIDER_IDS[index], probe, false))
            })
            .collect()
    })
}

/// Injected probes run in parallel and update the shared cache.
pub fn detect_probed(force: bool, probe: &dyn DetectProbe) -> Vec<ProviderInfo> {
    if !force && let Some(info) = fresh_cached_detection() {
        return info;
    }
    let out = probe_all(probe, true);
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

fn fresh_cached_detection() -> Option<Vec<ProviderInfo>> {
    let (lock, _) = cache();
    let guard = lock.lock().unwrap_or_else(|error| error.into_inner());
    match guard.snapshot.as_ref() {
        Some((at, info)) if at.elapsed() < Duration::from_secs(60) => Some(info.clone()),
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

fn finish_real_refresh() -> Vec<ProviderInfo> {
    let out = probe_all(&RealProbe, true);
    set_cache(out.clone());
    out
}

fn spawn_background_refresh() {
    let _ = std::thread::Builder::new()
        .name("carrel-detect-providers".into())
        .spawn(|| {
            let _ = finish_real_refresh();
        });
}

/// Go's `Detect` + non-blocking cold snapshot:
/// - `force = false`: returns cached providers immediately (refreshing in the
///   background when > 60 s old). While the cold startup warm-up is still in
///   flight, returns a millisecond filesystem-only check (accurate `available`,
///   versions filled in once the background probe completes) so `/api/app`
///   never stalls initial page load.
/// - `force = true`: single-flight parallel re-probe across all provider CLIs.
pub fn detect(force: bool) -> Vec<ProviderInfo> {
    let (lock, cvar) = cache();
    let mut guard = lock.lock().unwrap_or_else(|error| error.into_inner());
    if !force {
        if let Some((at, info)) = guard.snapshot.as_ref() {
            let info = info.clone();
            let stale = at.elapsed() >= Duration::from_secs(60);
            if stale && !guard.in_flight {
                guard.in_flight = true;
                drop(guard);
                spawn_background_refresh();
            }
            return info;
        }
        if !guard.in_flight {
            guard.in_flight = true;
            drop(guard);
            spawn_background_refresh();
        } else {
            drop(guard);
        }
        return probe_all(&RealProbe, false);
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
    finish_real_refresh()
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
}
