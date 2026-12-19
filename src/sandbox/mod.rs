//! Controlled preset practical exam execution environments (OCI containers).
//!
//! Only the six compiled stock presets in [`presets`] are allowed. There is
//! never a host-OS execution fallback: when no container runtime, daemon, or
//! cached preset image is available, calls return [`SandboxError::Unavailable`].

pub mod harness;
pub mod presets;

pub use harness::{MAX_CODE_BYTES, MAX_OUTPUT_BYTES};
pub use presets::{PRESETS, PresetSpec, find_preset, is_valid_preset, preset_ids};

use crate::procutil;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const MAX_CONCURRENT_RUNS: usize = 2;
const CACHE_TTL: Duration = Duration::from_secs(30);
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const PULL_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_DRAIN_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct TestCaseResult {
    pub name: String,
    pub passed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr: Option<String>,
    #[serde(default)]
    pub weight: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ExecResult {
    pub preset: String,
    /// `"ok" | "compile_error" | "timeout" | "runtime_error" | "unavailable"`
    pub status: String,
    pub duration_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compile_stderr: Option<String>,
    #[serde(default)]
    pub cases: Vec<TestCaseResult>,
}

impl ExecResult {
    pub fn unavailable(preset: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            preset: preset.into(),
            status: "unavailable".to_owned(),
            duration_ms: 0,
            compile_stderr: Some(reason.into()),
            cases: Vec::new(),
        }
    }
}

/// Public sandbox status exposed under `GET /api/app` (`tools.sandbox`).
/// Deliberately omits any host binary path.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SandboxStatus {
    pub available: bool,
    pub runtime: Option<String>,
    pub daemon_running: bool,
    pub cached_presets: Vec<String>,
    pub presets: Vec<String>,
}

impl SandboxStatus {
    pub fn unavailable() -> Self {
        Self {
            available: false,
            runtime: None,
            daemon_running: false,
            cached_presets: Vec::new(),
            presets: preset_ids(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PullResult {
    pub ok: bool,
    pub preset: String,
    pub image: String,
}

#[derive(Clone, Debug)]
pub struct ExecRequest {
    pub preset: String,
    pub code: String,
    pub tests: Value,
}

#[derive(Debug, thiserror::Error)]
pub enum SandboxError {
    #[error("unknown sandbox preset: {0}")]
    InvalidPreset(String),
    #[error("code size ({size} bytes) exceeds {limit}-byte limit")]
    CodeTooLarge { size: usize, limit: usize },
    #[error("sandbox unavailable: {0}")]
    Unavailable(String),
    #[error("failed to pull preset image: {0}")]
    PullFailed(String),
    #[error("sandbox error: {0}")]
    Internal(String),
}

pub trait SandboxRuntime: Send + Sync {
    fn detect(&self, force: bool) -> SandboxStatus;
    fn run(&self, req: &ExecRequest) -> Result<ExecResult, SandboxError>;
    fn pull_preset(&self, preset: &str) -> Result<PullResult, SandboxError>;
}

/// Global concurrency gate enforcing at most `MAX_CONCURRENT_RUNS` active containers.
struct RunGate {
    active: Mutex<usize>,
    cvar: Condvar,
}

struct RunPermit(&'static RunGate);

impl RunGate {
    const fn new() -> Self {
        Self {
            active: Mutex::new(0),
            cvar: Condvar::new(),
        }
    }

    fn acquire(&'static self) -> RunPermit {
        let mut count = self.active.lock().unwrap_or_else(|e| e.into_inner());
        while *count >= MAX_CONCURRENT_RUNS {
            count = self.cvar.wait(count).unwrap_or_else(|e| e.into_inner());
        }
        *count += 1;
        RunPermit(self)
    }
}

impl Drop for RunPermit {
    fn drop(&mut self) {
        let mut count = self.0.active.lock().unwrap_or_else(|e| e.into_inner());
        *count = count.saturating_sub(1);
        self.0.cvar.notify_one();
    }
}

static RUN_GATE: RunGate = RunGate::new();

struct DetectCache {
    checked_at: Instant,
    status: SandboxStatus,
}

static DETECT_CACHE: OnceLock<Mutex<Option<DetectCache>>> = OnceLock::new();

fn detect_cache() -> &'static Mutex<Option<DetectCache>> {
    DETECT_CACHE.get_or_init(|| Mutex::new(None))
}

pub fn invalidate_cache() {
    if let Ok(mut guard) = detect_cache().lock() {
        *guard = None;
    }
}

/// Real OCI runtime preferring rootless `podman`, falling back to `docker`.
#[derive(Clone, Copy, Debug, Default)]
pub struct OciRuntime;

fn locate_runtime() -> Option<(&'static str, PathBuf)> {
    if let Some(bin) = procutil::find_in_path(&["podman", "podman.exe"]) {
        return Some(("podman", bin));
    }
    if let Some(bin) = procutil::find_in_path(&["docker", "docker.exe"]) {
        return Some(("docker", bin));
    }
    None
}

fn run_with_timeout(bin: &PathBuf, args: &[&str], timeout: Duration) -> io::Result<bool> {
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    procutil::hide_window(&mut cmd);
    procutil::configure_process_group(&mut cmd);
    let mut child = cmd.spawn()?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait()? {
            Some(status) => return Ok(status.success()),
            None if Instant::now() >= deadline => {
                procutil::kill_process_group(child.id());
                let _ = child.wait();
                return Ok(false);
            }
            None => std::thread::sleep(Duration::from_millis(25)),
        }
    }
}

fn check_daemon(bin: &PathBuf) -> bool {
    run_with_timeout(bin, &["info", "--format", "{{.OSType}}"], PROBE_TIMEOUT).unwrap_or(false)
}

fn inspect_cached_presets(bin: &PathBuf) -> Vec<String> {
    let mut cached_images = Vec::new();
    for image in presets::unique_images() {
        if run_with_timeout(bin, &["image", "inspect", image], PROBE_TIMEOUT).unwrap_or(false) {
            cached_images.push(image);
        }
    }
    PRESETS
        .iter()
        .filter(|p| cached_images.contains(&p.image))
        .map(|p| p.id.to_owned())
        .collect()
}

fn cleanup_container(bin: &PathBuf, name: &str) {
    let _ = run_with_timeout(bin, &["kill", name], Duration::from_secs(5));
    let _ = run_with_timeout(bin, &["rm", "-f", name], Duration::from_secs(5));
}

fn read_bounded_stderr<R: Read>(mut reader: R) -> String {
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    let mut total = 0usize;
    while total < MAX_DRAIN_BYTES {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                total += n;
                let keep = MAX_OUTPUT_BYTES.saturating_sub(out.len()).min(n);
                if keep > 0 {
                    out.extend_from_slice(&buf[..keep]);
                }
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn read_bounded_stdout_for_marker<R: Read>(
    mut reader: R,
    marker: &str,
) -> (Option<String>, String) {
    let mut buf = [0u8; 4096];
    let mut line = Vec::new();
    let mut line_overflow = false;
    let mut matched_line: Option<String> = None;
    let mut diag = Vec::new();
    let mut total = 0usize;

    let mut finish_line = |raw: &mut Vec<u8>, overflow: &mut bool| {
        if !*overflow && !raw.is_empty() {
            let text = String::from_utf8_lossy(raw);
            let trimmed = text.trim_end_matches('\r');
            if trimmed.starts_with(marker) {
                matched_line = Some(trimmed.to_owned());
            } else if diag.len() < MAX_OUTPUT_BYTES {
                let keep = (MAX_OUTPUT_BYTES - diag.len()).min(trimmed.len() + 1);
                diag.extend_from_slice(&trimmed.as_bytes()[..keep.min(trimmed.len())]);
                if diag.len() < MAX_OUTPUT_BYTES {
                    diag.push(b'\n');
                }
            }
        }
        raw.clear();
        *overflow = false;
    };

    while total < MAX_DRAIN_BYTES {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                total += n;
                for &byte in &buf[..n] {
                    if byte == b'\n' {
                        finish_line(&mut line, &mut line_overflow);
                    } else if !line_overflow {
                        if line.len() < MAX_OUTPUT_BYTES {
                            line.push(byte);
                        } else {
                            line_overflow = true;
                        }
                    }
                }
            }
        }
    }
    finish_line(&mut line, &mut line_overflow);
    (matched_line, String::from_utf8_lossy(&diag).into_owned())
}

impl SandboxRuntime for OciRuntime {
    fn detect(&self, force: bool) -> SandboxStatus {
        if !force
            && let Ok(guard) = detect_cache().lock()
            && let Some(cached) = guard.as_ref()
            && cached.checked_at.elapsed() < CACHE_TTL
        {
            return cached.status.clone();
        }
        let status = match locate_runtime() {
            None => SandboxStatus::unavailable(),
            Some((name, bin)) => {
                let daemon_running = check_daemon(&bin);
                let cached_presets = if daemon_running {
                    inspect_cached_presets(&bin)
                } else {
                    Vec::new()
                };
                SandboxStatus {
                    available: daemon_running,
                    runtime: Some(name.to_owned()),
                    daemon_running,
                    cached_presets,
                    presets: preset_ids(),
                }
            }
        };
        if let Ok(mut guard) = detect_cache().lock() {
            *guard = Some(DetectCache {
                checked_at: Instant::now(),
                status: status.clone(),
            });
        }
        status
    }

    fn run(&self, req: &ExecRequest) -> Result<ExecResult, SandboxError> {
        let spec = find_preset(&req.preset)
            .ok_or_else(|| SandboxError::InvalidPreset(req.preset.clone()))?;
        if req.code.len() > MAX_CODE_BYTES {
            return Err(SandboxError::CodeTooLarge {
                size: req.code.len(),
                limit: MAX_CODE_BYTES,
            });
        }
        let Some((runtime_name, bin)) = locate_runtime() else {
            return Err(SandboxError::Unavailable(
                "no container runtime (podman or docker) found on PATH".to_owned(),
            ));
        };
        if !check_daemon(&bin) {
            return Err(SandboxError::Unavailable(format!(
                "{runtime_name} daemon is not running"
            )));
        }
        if !run_with_timeout(&bin, &["image", "inspect", spec.image], PROBE_TIMEOUT)
            .unwrap_or(false)
        {
            return Err(SandboxError::Unavailable(format!(
                "preset image '{}' is not cached; pull it with `carrel-rs sandbox pull {}`",
                spec.image, spec.id
            )));
        }

        let _permit = RUN_GATE.acquire();
        let nonce = harness::generate_nonce()?;
        let container_name = harness::generate_container_name()?;
        let marker = harness::result_marker(&nonce);
        let tests = harness::normalize_tests(spec.id, &req.tests);
        let tar_bytes = harness::build_input_tar(spec, &req.code, &tests, &nonce)?;
        let args = harness::build_run_args(spec, &container_name);

        let started = Instant::now();
        let mut cmd = Command::new(&bin);
        cmd.args(&args)
            .env_clear()
            .env("HOME", "/work")
            .env(
                "PATH",
                "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        procutil::hide_window(&mut cmd);
        procutil::configure_process_group(&mut cmd);

        let mut child = cmd.spawn().map_err(|e| {
            SandboxError::Unavailable(format!("failed to start {runtime_name}: {e}"))
        })?;
        let child_pid = child.id();
        let stdin_pipe = child.stdin.take();
        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();
        let timeout = Duration::from_secs(spec.timeout_secs);

        let (timed_out, matched_line, stdout_diag, stderr_text) = std::thread::scope(|scope| {
            let writer = stdin_pipe.map(|mut stdin| {
                scope.spawn(move || {
                    let _ = stdin.write_all(&tar_bytes);
                    drop(stdin);
                })
            });
            let out_reader = stdout_pipe.map(|stdout| {
                let m = marker.as_str();
                scope.spawn(move || read_bounded_stdout_for_marker(stdout, m))
            });
            let err_reader =
                stderr_pipe.map(|stderr| scope.spawn(move || read_bounded_stderr(stderr)));

            let mut timed_out = false;
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if started.elapsed() >= timeout => {
                        timed_out = true;
                        cleanup_container(&bin, &container_name);
                        procutil::kill_process_group(child_pid);
                        let _ = child.wait();
                        break;
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(25)),
                    Err(_) => break,
                }
            }

            if let Some(h) = writer {
                let _ = h.join();
            }
            let (matched, diag) = out_reader
                .and_then(|h| h.join().ok())
                .unwrap_or((None, String::new()));
            let stderr = err_reader.and_then(|h| h.join().ok()).unwrap_or_default();
            (timed_out, matched, diag, stderr)
        });

        let duration_ms = started.elapsed().as_millis() as u64;
        if timed_out {
            tracing::warn!(preset = spec.id, duration_ms, "sandbox execution timed out");
            return Ok(ExecResult {
                preset: spec.id.to_owned(),
                status: "timeout".to_owned(),
                duration_ms,
                compile_stderr: Some(format!("execution exceeded {}s limit", spec.timeout_secs)),
                cases: Vec::new(),
            });
        }

        if let Some(line) = matched_line
            && let Some(mut parsed) = harness::parse_nonce_result(&line, &nonce)
        {
            parsed.preset = spec.id.to_owned();
            parsed.duration_ms = duration_ms;
            return Ok(parsed);
        }

        let combined = if stderr_text.trim().is_empty() {
            stdout_diag
        } else {
            stderr_text
        };
        Ok(ExecResult {
            preset: spec.id.to_owned(),
            status: "runtime_error".to_owned(),
            duration_ms,
            compile_stderr: (!combined.trim().is_empty())
                .then(|| harness::truncate_bytes(combined.trim(), MAX_OUTPUT_BYTES)),
            cases: Vec::new(),
        })
    }

    fn pull_preset(&self, preset: &str) -> Result<PullResult, SandboxError> {
        let spec =
            find_preset(preset).ok_or_else(|| SandboxError::InvalidPreset(preset.to_owned()))?;
        let Some((runtime_name, bin)) = locate_runtime() else {
            return Err(SandboxError::Unavailable(
                "no container runtime (podman or docker) found on PATH".to_owned(),
            ));
        };
        if !check_daemon(&bin) {
            return Err(SandboxError::Unavailable(format!(
                "{runtime_name} daemon is not running"
            )));
        }
        let ok = run_with_timeout(&bin, &["pull", spec.image], PULL_TIMEOUT)
            .map_err(|e| SandboxError::PullFailed(e.to_string()))?;
        invalidate_cache();
        if !ok {
            return Err(SandboxError::PullFailed(format!(
                "{runtime_name} pull {} failed",
                spec.image
            )));
        }
        Ok(PullResult {
            ok: true,
            preset: spec.id.to_owned(),
            image: spec.image.to_owned(),
        })
    }
}

/// Deterministic offline test double injected via `AppState::with_sandbox`.
pub type OfflineHandler =
    Arc<dyn Fn(&ExecRequest) -> Result<ExecResult, SandboxError> + Send + Sync>;

#[derive(Clone)]
pub struct OfflineSandbox {
    status: SandboxStatus,
    handler: Option<OfflineHandler>,
    recorded: Arc<Mutex<Vec<ExecRequest>>>,
}

impl Default for OfflineSandbox {
    fn default() -> Self {
        Self::unavailable()
    }
}

impl OfflineSandbox {
    pub fn unavailable() -> Self {
        Self {
            status: SandboxStatus::unavailable(),
            handler: None,
            recorded: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn with_handler(cached_presets: Vec<String>, handler: OfflineHandler) -> Self {
        Self {
            status: SandboxStatus {
                available: true,
                runtime: Some("podman".to_owned()),
                daemon_running: true,
                cached_presets,
                presets: preset_ids(),
            },
            handler: Some(handler),
            recorded: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn recorded_requests(&self) -> Vec<ExecRequest> {
        self.recorded
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

impl SandboxRuntime for OfflineSandbox {
    fn detect(&self, _force: bool) -> SandboxStatus {
        self.status.clone()
    }

    fn run(&self, req: &ExecRequest) -> Result<ExecResult, SandboxError> {
        if !is_valid_preset(&req.preset) {
            return Err(SandboxError::InvalidPreset(req.preset.clone()));
        }
        if req.code.len() > MAX_CODE_BYTES {
            return Err(SandboxError::CodeTooLarge {
                size: req.code.len(),
                limit: MAX_CODE_BYTES,
            });
        }
        self.recorded
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(req.clone());
        match &self.handler {
            Some(handler) => handler(req),
            None => Err(SandboxError::Unavailable(
                "sandbox runtime is unavailable in offline mode".to_owned(),
            )),
        }
    }

    fn pull_preset(&self, preset: &str) -> Result<PullResult, SandboxError> {
        let spec =
            find_preset(preset).ok_or_else(|| SandboxError::InvalidPreset(preset.to_owned()))?;
        if !self.status.available {
            return Err(SandboxError::Unavailable(
                "sandbox runtime is unavailable in offline mode".to_owned(),
            ));
        }
        Ok(PullResult {
            ok: true,
            preset: spec.id.to_owned(),
            image: spec.image.to_owned(),
        })
    }
}

/// Format a concise one-line status for CLI and `carrel-rs doctor`.
pub fn format_status_line(status: &SandboxStatus) -> String {
    if !status.available {
        return "UNAVAILABLE (install podman or docker and start its daemon)".to_owned();
    }
    let runtime = status.runtime.as_deref().unwrap_or("unknown");
    let cached = if status.cached_presets.is_empty() {
        "none cached".to_owned()
    } else {
        status.cached_presets.join(", ")
    };
    format!("OK ({runtime}, cached: {cached})")
}
