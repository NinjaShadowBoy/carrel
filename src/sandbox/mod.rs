//! Controlled preset practical exam execution environments (OCI containers).
//!
//! Only the compiled stock presets in [`presets`] are allowed. There is
//! never a host-OS execution fallback: when no container runtime, daemon, or
//! cached preset image is available, calls return [`SandboxError::Unavailable`].

pub mod harness;
pub mod presets;

pub use harness::{MAX_CODE_BYTES, MAX_OUTPUT_BYTES};
pub use presets::{
    PRESETS, PresetInfo, PresetSpec, find_preset, is_valid_preset, preset_details, preset_ids,
};

use crate::fsutil;
use crate::procutil;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const MAX_CONCURRENT_RUNS: usize = 2;
const CACHE_TTL: Duration = Duration::from_secs(30);
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const PULL_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_PROBE_BYTES: usize = 16 * 1024;
const MAX_DRAIN_BYTES: usize = 2 * 1024 * 1024;
const MAX_ERROR_DETAIL_CHARS: usize = 240;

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

/// One detected container runtime candidate exposed in `SandboxStatus`.
/// Never contains host binary paths.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DetectedRuntime {
    /// `"kiri" | "podman" | "docker"`
    pub name: String,
    #[serde(default)]
    pub context: Option<String>,
    pub daemon_running: bool,
    #[serde(default)]
    pub error: Option<String>,
}

/// Public sandbox status exposed under `GET /api/app` (`tools.sandbox`) and
/// `POST /api/sandbox/recheck`. Deliberately omits any host binary path.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SandboxStatus {
    pub available: bool,
    pub runtime: Option<String>,
    #[serde(default)]
    pub context: Option<String>,
    pub daemon_running: bool,
    /// `"linux" | "macos" | "windows" | "other"`
    #[serde(default)]
    pub os: String,
    /// `"ready" | "not_installed" | "daemon_stopped" | "permission_denied" | "no_images_cached" | "error"`
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub error_detail: Option<String>,
    pub cached_presets: Vec<String>,
    pub presets: Vec<String>,
    #[serde(default)]
    pub detected_runtimes: Vec<DetectedRuntime>,
    #[serde(default)]
    pub preset_details: Vec<PresetInfo>,
}

impl SandboxStatus {
    pub fn unavailable() -> Self {
        Self {
            available: false,
            runtime: None,
            context: None,
            daemon_running: false,
            os: host_os().to_owned(),
            reason: "not_installed".to_owned(),
            error_detail: None,
            cached_presets: Vec::new(),
            presets: preset_ids(),
            detected_runtimes: Vec::new(),
            preset_details: preset_details(&[]),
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

/// Host OS identifier matching the Settings setup guide switcher.
pub fn host_os() -> &'static str {
    if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "other"
    }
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

/// Bust the 30s detection cache and run a fresh runtime/daemon/image probe.
pub fn refresh_status() -> SandboxStatus {
    invalidate_cache();
    OciRuntime.detect(true)
}

/// Concrete CLI invocation for a container runtime (never exposed in JSON).
#[derive(Clone, Debug, PartialEq, Eq)]
struct RuntimeInvocation {
    bin: PathBuf,
    prefix_args: Vec<String>,
    /// `"kiri" | "podman" | "docker"`
    name: &'static str,
    context: Option<String>,
}

impl RuntimeInvocation {
    fn command_args(&self, args: &[&str]) -> Vec<String> {
        let mut full = Vec::with_capacity(self.prefix_args.len() + args.len());
        full.extend(self.prefix_args.iter().cloned());
        full.extend(args.iter().map(|s| (*s).to_owned()));
        full
    }

    fn label(&self) -> String {
        match &self.context {
            Some(ctx) => format!("{} (context: {ctx})", self.name),
            None => self.name.to_owned(),
        }
    }
}

/// Real OCI runtime preferring `kiri`, then rootless `podman`, then `docker`,
/// and always preferring a running runtime over an installed-but-stopped one.
#[derive(Clone, Copy, Debug, Default)]
pub struct OciRuntime;

struct ProbeOutput {
    success: bool,
    timed_out: bool,
    stdout: String,
    stderr: String,
}

struct DaemonCheck {
    running: bool,
    reason: &'static str,
    error_detail: Option<String>,
}

fn read_bounded_bytes<R: Read>(mut reader: R, limit: usize) -> String {
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    let mut total = 0usize;
    while total < MAX_DRAIN_BYTES {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                total += n;
                let keep = limit.saturating_sub(out.len()).min(n);
                if keep > 0 {
                    out.extend_from_slice(&buf[..keep]);
                }
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Execute a host runtime CLI command with a timeout, preserving host env vars
/// (`HOME`, `XDG_RUNTIME_DIR`, `DOCKER_HOST`, `DOCKER_CONTEXT`, `DOCKER_CONFIG`).
fn run_output_with_timeout(
    inv: &RuntimeInvocation,
    args: &[&str],
    timeout: Duration,
) -> io::Result<ProbeOutput> {
    let full_args = inv.command_args(args);
    let mut cmd = Command::new(&inv.bin);
    cmd.args(&full_args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    procutil::hide_window(&mut cmd);
    procutil::configure_process_group(&mut cmd);
    let mut child = cmd.spawn()?;
    let pid = child.id();
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let deadline = Instant::now() + timeout;

    let (success, timed_out, stdout, stderr) = std::thread::scope(|scope| {
        let out_h =
            stdout_pipe.map(|r| scope.spawn(move || read_bounded_bytes(r, MAX_PROBE_BYTES)));
        let err_h =
            stderr_pipe.map(|r| scope.spawn(move || read_bounded_bytes(r, MAX_PROBE_BYTES)));

        let mut success = false;
        let mut timed_out = false;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    success = status.success();
                    break;
                }
                Ok(None) if Instant::now() >= deadline => {
                    timed_out = true;
                    procutil::kill_process_group(pid);
                    let _ = child.wait();
                    break;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(25)),
                Err(_) => break,
            }
        }

        let stdout = out_h.and_then(|h| h.join().ok()).unwrap_or_default();
        let stderr = err_h.and_then(|h| h.join().ok()).unwrap_or_default();
        (success, timed_out, stdout, stderr)
    });

    Ok(ProbeOutput {
        success,
        timed_out,
        stdout,
        stderr,
    })
}

fn run_with_timeout(inv: &RuntimeInvocation, args: &[&str], timeout: Duration) -> io::Result<bool> {
    Ok(run_output_with_timeout(inv, args, timeout)?.success)
}

fn docker_has_kiri_context(docker_bin: &Path) -> bool {
    let inv = RuntimeInvocation {
        bin: docker_bin.to_path_buf(),
        prefix_args: Vec::new(),
        name: "docker",
        context: None,
    };
    let Ok(out) = run_output_with_timeout(
        &inv,
        &["context", "ls", "--format", "{{.Name}}"],
        PROBE_TIMEOUT,
    ) else {
        return false;
    };
    out.success && out.stdout.lines().any(|line| line.trim() == "kiri")
}

/// Discover all available runtime candidates in deterministic priority order:
/// `kiri` (native CLI, or `docker --context kiri`), `podman`, `docker`.
fn discover_runtimes() -> Vec<RuntimeInvocation> {
    let mut candidates = Vec::new();
    let docker_bin = procutil::find_in_path(&["docker", "docker.exe"]);

    if let Some(bin) = procutil::find_in_path(&["kiri", "kiri.exe"]) {
        candidates.push(RuntimeInvocation {
            bin,
            prefix_args: Vec::new(),
            name: "kiri",
            context: None,
        });
    } else if let Some(ref db) = docker_bin
        && docker_has_kiri_context(db)
    {
        candidates.push(RuntimeInvocation {
            bin: db.clone(),
            prefix_args: vec!["--context".to_owned(), "kiri".to_owned()],
            name: "kiri",
            context: Some("kiri".to_owned()),
        });
    }

    if let Some(bin) = procutil::find_in_path(&["podman", "podman.exe"]) {
        candidates.push(RuntimeInvocation {
            bin,
            prefix_args: Vec::new(),
            name: "podman",
            context: None,
        });
    }

    if let Some(bin) = docker_bin {
        candidates.push(RuntimeInvocation {
            bin,
            prefix_args: Vec::new(),
            name: "docker",
            context: None,
        });
    }

    candidates
}

fn sanitize_error_detail(raw: &str) -> Option<String> {
    let home = fsutil::home_dir_string();
    let line = raw
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>();
    if line.is_empty() {
        return None;
    }
    let redacted = if !home.is_empty() && home != "/" {
        line.replace(&home, "~")
    } else {
        line
    };
    let clipped: String = redacted.chars().take(MAX_ERROR_DETAIL_CHARS).collect();
    Some(clipped)
}

fn classify_daemon_error(raw: &str, timed_out: bool) -> (&'static str, Option<String>) {
    if timed_out {
        return ("error", Some("daemon check timed out".to_owned()));
    }
    let detail = sanitize_error_detail(raw);
    let lower = raw.to_ascii_lowercase();
    let reason = if lower.contains("permission denied")
        || lower.contains("access is denied")
        || lower.contains("eacces")
        || lower.contains("eperm")
    {
        "permission_denied"
    } else if lower.is_empty()
        || lower.contains("cannot connect")
        || lower.contains("is the docker daemon running")
        || lower.contains("failed to connect")
        || lower.contains("connection refused")
        || lower.contains("no such file or directory")
        || lower.contains("not running")
        || lower.contains("daemon is not running")
        || lower.contains("unable to connect")
        || (lower.contains("pipe") && lower.contains("not found"))
        || (lower.contains("context") && lower.contains("socket"))
    {
        "daemon_stopped"
    } else {
        "error"
    };
    (reason, detail)
}

fn check_daemon(inv: &RuntimeInvocation) -> DaemonCheck {
    match run_output_with_timeout(inv, &["info", "--format", "{{.OSType}}"], PROBE_TIMEOUT) {
        Ok(out) if out.success => DaemonCheck {
            running: true,
            reason: "ready",
            error_detail: None,
        },
        Ok(out) => {
            let combined = if out.stderr.trim().is_empty() {
                &out.stdout
            } else {
                &out.stderr
            };
            let (reason, detail) = classify_daemon_error(combined, out.timed_out);
            DaemonCheck {
                running: false,
                reason,
                error_detail: detail,
            }
        }
        Err(err) => {
            let (reason, detail) = classify_daemon_error(&err.to_string(), false);
            DaemonCheck {
                running: false,
                reason,
                error_detail: detail,
            }
        }
    }
}

fn select_runtime(
    candidates: Vec<RuntimeInvocation>,
) -> Option<(RuntimeInvocation, DaemonCheck, Vec<DetectedRuntime>)> {
    if candidates.is_empty() {
        return None;
    }
    let mut probed = Vec::with_capacity(candidates.len());
    for inv in candidates {
        let check = check_daemon(&inv);
        probed.push((inv, check));
    }
    let detected = probed
        .iter()
        .map(|(inv, check)| DetectedRuntime {
            name: inv.name.to_owned(),
            context: inv.context.clone(),
            daemon_running: check.running,
            error: check.error_detail.clone(),
        })
        .collect();
    let chosen_idx = probed.iter().position(|(_, c)| c.running).unwrap_or(0);
    let (chosen_inv, chosen_check) = probed.swap_remove(chosen_idx);
    Some((chosen_inv, chosen_check, detected))
}

fn inspect_cached_presets(inv: &RuntimeInvocation) -> Vec<String> {
    let mut cached_images = Vec::new();
    for image in presets::unique_images() {
        if run_with_timeout(inv, &["image", "inspect", image], PROBE_TIMEOUT).unwrap_or(false) {
            cached_images.push(image);
        }
    }
    PRESETS
        .iter()
        .filter(|p| cached_images.contains(&p.image))
        .map(|p| p.id.to_owned())
        .collect()
}

fn cleanup_container(inv: &RuntimeInvocation, name: &str) {
    let _ = run_with_timeout(inv, &["kill", name], Duration::from_secs(5));
    let _ = run_with_timeout(inv, &["rm", "-f", name], Duration::from_secs(5));
}

fn is_unknown_memory_swap_error(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("memory-swap")
        && (lower.contains("unknown flag")
            || lower.contains("unknown shorthand")
            || lower.contains("unsupported")
            || lower.contains("not supported")
            || lower.contains("invalid option")
            || lower.contains("unrecognized option")
            || lower.contains("no such option"))
}

fn strip_memory_swap_arg(args: &[String]) -> Vec<String> {
    args.iter()
        .filter(|a| !a.starts_with("--memory-swap="))
        .cloned()
        .collect()
}

fn read_bounded_stderr<R: Read>(reader: R) -> String {
    read_bounded_bytes(reader, MAX_OUTPUT_BYTES)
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

struct ContainerAttempt {
    timed_out: bool,
    matched_line: Option<String>,
    stdout_diag: String,
    stderr_text: String,
    duration_ms: u64,
}

fn spawn_container_once(
    inv: &RuntimeInvocation,
    run_args: &[String],
    container_name: &str,
    marker: &str,
    tar_bytes: &[u8],
    timeout: Duration,
) -> Result<ContainerAttempt, SandboxError> {
    let mut full_args = Vec::with_capacity(inv.prefix_args.len() + run_args.len());
    full_args.extend(inv.prefix_args.iter().cloned());
    full_args.extend(run_args.iter().cloned());

    let started = Instant::now();
    // Preserve host environment (HOME, XDG_RUNTIME_DIR, DOCKER_HOST, DOCKER_CONTEXT,
    // DOCKER_CONFIG) so kiri, docker --context kiri, and rootless podman can connect.
    // Container env isolation is enforced strictly via --env flags in harness::build_run_args.
    let mut cmd = Command::new(&inv.bin);
    cmd.args(&full_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    procutil::hide_window(&mut cmd);
    procutil::configure_process_group(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| SandboxError::Unavailable(format!("failed to start {}: {e}", inv.name)))?;
    let child_pid = child.id();
    let stdin_pipe = child.stdin.take();
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let (timed_out, matched_line, stdout_diag, stderr_text) = std::thread::scope(|scope| {
        let writer = stdin_pipe.map(|mut stdin| {
            scope.spawn(move || {
                let _ = stdin.write_all(tar_bytes);
                drop(stdin);
            })
        });
        let out_reader = stdout_pipe
            .map(|stdout| scope.spawn(move || read_bounded_stdout_for_marker(stdout, marker)));
        let err_reader = stderr_pipe.map(|stderr| scope.spawn(move || read_bounded_stderr(stderr)));

        let mut timed_out = false;
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if started.elapsed() >= timeout => {
                    timed_out = true;
                    cleanup_container(inv, container_name);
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

    Ok(ContainerAttempt {
        timed_out,
        matched_line,
        stdout_diag,
        stderr_text,
        duration_ms: started.elapsed().as_millis() as u64,
    })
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
        let status = match select_runtime(discover_runtimes()) {
            None => SandboxStatus::unavailable(),
            Some((chosen, check, detected_runtimes)) => {
                let cached_presets = if check.running {
                    inspect_cached_presets(&chosen)
                } else {
                    Vec::new()
                };
                let reason = if check.running {
                    if cached_presets.is_empty() {
                        "no_images_cached"
                    } else {
                        "ready"
                    }
                } else {
                    check.reason
                };
                let details = preset_details(&cached_presets);
                SandboxStatus {
                    available: check.running,
                    runtime: Some(chosen.name.to_owned()),
                    context: chosen.context,
                    daemon_running: check.running,
                    os: host_os().to_owned(),
                    reason: reason.to_owned(),
                    error_detail: check.error_detail,
                    cached_presets,
                    presets: preset_ids(),
                    detected_runtimes,
                    preset_details: details,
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
        let Some((inv, check, _)) = select_runtime(discover_runtimes()) else {
            return Err(SandboxError::Unavailable(
                "no container runtime (kiri, podman, or docker) found on PATH".to_owned(),
            ));
        };
        if !check.running {
            let detail = check
                .error_detail
                .map(|d| format!(": {d}"))
                .unwrap_or_default();
            return Err(SandboxError::Unavailable(format!(
                "{} daemon is not running{detail}",
                inv.label()
            )));
        }
        if !run_with_timeout(&inv, &["image", "inspect", spec.image], PROBE_TIMEOUT)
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
        let timeout = Duration::from_secs(spec.timeout_secs);

        let mut attempt =
            spawn_container_once(&inv, &args, &container_name, &marker, &tar_bytes, timeout)?;

        // Kiri compatibility: fall back cleanly ONLY when `--memory-swap` is
        // rejected as an unknown/unsupported flag. All other lockdown flags and
        // the anti-spoof nonce remain intact.
        if !attempt.timed_out
            && attempt.matched_line.is_none()
            && is_unknown_memory_swap_error(&attempt.stderr_text)
        {
            tracing::debug!(
                runtime = inv.name,
                preset = spec.id,
                "runtime rejected --memory-swap; retrying without it"
            );
            let retry_name = harness::generate_container_name()?;
            let mut retry_args = harness::build_run_args(spec, &retry_name);
            retry_args = strip_memory_swap_arg(&retry_args);
            attempt =
                spawn_container_once(&inv, &retry_args, &retry_name, &marker, &tar_bytes, timeout)?;
        }

        let duration_ms = attempt.duration_ms;
        if attempt.timed_out {
            tracing::warn!(preset = spec.id, duration_ms, "sandbox execution timed out");
            return Ok(ExecResult {
                preset: spec.id.to_owned(),
                status: "timeout".to_owned(),
                duration_ms,
                compile_stderr: Some(format!("execution exceeded {}s limit", spec.timeout_secs)),
                cases: Vec::new(),
            });
        }

        if let Some(line) = attempt.matched_line
            && let Some(mut parsed) = harness::parse_nonce_result(&line, &nonce)
        {
            parsed.preset = spec.id.to_owned();
            parsed.duration_ms = duration_ms;
            return Ok(parsed);
        }

        let combined = if attempt.stderr_text.trim().is_empty() {
            attempt.stdout_diag
        } else {
            attempt.stderr_text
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
        let Some((inv, check, _)) = select_runtime(discover_runtimes()) else {
            return Err(SandboxError::Unavailable(
                "no container runtime (kiri, podman, or docker) found on PATH".to_owned(),
            ));
        };
        if !check.running {
            return Err(SandboxError::Unavailable(format!(
                "{} daemon is not running",
                inv.label()
            )));
        }
        let ok = run_with_timeout(&inv, &["pull", spec.image], PULL_TIMEOUT)
            .map_err(|e| SandboxError::PullFailed(e.to_string()))?;
        invalidate_cache();
        if !ok {
            return Err(SandboxError::PullFailed(format!(
                "{} pull {} failed",
                inv.label(),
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
        let reason = if cached_presets.is_empty() {
            "no_images_cached"
        } else {
            "ready"
        };
        let details = preset_details(&cached_presets);
        Self {
            status: SandboxStatus {
                available: true,
                runtime: Some("podman".to_owned()),
                context: None,
                daemon_running: true,
                os: host_os().to_owned(),
                reason: reason.to_owned(),
                error_detail: None,
                cached_presets,
                presets: preset_ids(),
                detected_runtimes: vec![DetectedRuntime {
                    name: "podman".to_owned(),
                    context: None,
                    daemon_running: true,
                    error: None,
                }],
                preset_details: details,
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

/// Format a concise, actionable one-line status for CLI and `carrel-rs doctor`.
pub fn format_status_line(status: &SandboxStatus) -> String {
    let runtime = status.runtime.as_deref().unwrap_or("runtime");
    let runtime_label = match &status.context {
        Some(ctx) => format!("{runtime} (context: {ctx})"),
        None => runtime.to_owned(),
    };
    if !status.available {
        return match status.reason.as_str() {
            "daemon_stopped" => {
                format!("UNAVAILABLE ({runtime_label} daemon is not running)")
            }
            "permission_denied" => match &status.error_detail {
                Some(detail) => {
                    format!("UNAVAILABLE ({runtime_label} permission denied: {detail})")
                }
                None => format!("UNAVAILABLE ({runtime_label} socket permission denied)"),
            },
            "error" => match &status.error_detail {
                Some(detail) => format!("UNAVAILABLE ({runtime_label}: {detail})"),
                None => format!("UNAVAILABLE ({runtime_label} error)"),
            },
            _ => "UNAVAILABLE (install Kiri, Podman, or Docker and start its daemon)".to_owned(),
        };
    }
    let cached = if status.cached_presets.is_empty() {
        "none cached — run: carrel-rs sandbox pull python".to_owned()
    } else {
        status.cached_presets.join(", ")
    };
    format!("OK ({runtime_label}, cached: {cached})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_daemon_error_distinguishes_causes_and_redacts_home() {
        let (reason, detail) =
            classify_daemon_error("permission denied while trying to connect to socket", false);
        assert_eq!(reason, "permission_denied");
        assert!(detail.is_some());

        let (reason, _) = classify_daemon_error(
            "Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?",
            false,
        );
        assert_eq!(reason, "daemon_stopped");

        let (reason, _) = classify_daemon_error("No such file or directory", false);
        assert_eq!(reason, "daemon_stopped");

        let (reason, detail) = classify_daemon_error("", true);
        assert_eq!(reason, "error");
        assert_eq!(detail.as_deref(), Some("daemon check timed out"));

        let (reason, detail) = classify_daemon_error("unexpected TLS handshake failure", false);
        assert_eq!(reason, "error");
        assert!(detail.unwrap().contains("TLS"));
    }

    #[test]
    fn memory_swap_fallback_only_matches_unknown_flag_errors() {
        assert!(is_unknown_memory_swap_error("unknown flag: --memory-swap"));
        assert!(is_unknown_memory_swap_error(
            "Error: unsupported option --memory-swap"
        ));
        assert!(!is_unknown_memory_swap_error("out of memory"));
        assert!(!is_unknown_memory_swap_error("unknown flag: --network"));

        let args = vec![
            "run".to_owned(),
            "--network=none".to_owned(),
            "--read-only".to_owned(),
            "--cap-drop=ALL".to_owned(),
            "--memory=256m".to_owned(),
            "--memory-swap=256m".to_owned(),
            "--pids-limit=64".to_owned(),
        ];
        let stripped = strip_memory_swap_arg(&args);
        assert!(!stripped.iter().any(|a| a.starts_with("--memory-swap")));
        for kept in [
            "--network=none",
            "--read-only",
            "--cap-drop=ALL",
            "--memory=256m",
            "--pids-limit=64",
        ] {
            assert!(stripped.iter().any(|a| a == kept));
        }
    }

    #[test]
    fn status_json_matches_shared_contract_without_paths() {
        let sandbox = OfflineSandbox::with_handler(
            vec!["python".to_owned()],
            Arc::new(|req| Ok(ExecResult::unavailable(&req.preset, "test"))),
        );
        let status = sandbox.detect(false);
        let json = serde_json::to_value(&status).unwrap();
        assert_eq!(json["available"], true);
        assert_eq!(json["runtime"], "podman");
        assert_eq!(json["daemon_running"], true);
        assert_eq!(json["reason"], "ready");
        assert!(json["os"].is_string());
        assert!(json["detected_runtimes"].is_array());
        assert_eq!(
            json["preset_details"].as_array().unwrap().len(),
            PRESETS.len()
        );
        assert!(json.get("path").is_none());
        assert!(json.get("binary").is_none());
    }

    #[test]
    fn format_status_line_mentions_kiri_podman_docker_and_context() {
        let unavail = SandboxStatus::unavailable();
        let line = format_status_line(&unavail);
        assert!(line.contains("Kiri"));
        assert!(line.contains("Podman"));
        assert!(line.contains("Docker"));

        let stopped = SandboxStatus {
            runtime: Some("kiri".to_owned()),
            context: Some("kiri".to_owned()),
            reason: "daemon_stopped".to_owned(),
            ..SandboxStatus::unavailable()
        };
        assert!(format_status_line(&stopped).contains("kiri (context: kiri)"));
        assert!(format_status_line(&stopped).contains("daemon is not running"));
    }
}
