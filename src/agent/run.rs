//! Subprocess execution for provider CLIs, ported from Go's `agent/run.go`.
//! `RealRunner` is the only production path; tests inject a scripted runner.

use super::fallback::strip_ansi;
use super::stream::{Log, StreamResult, Usage};
use crate::procutil;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

mod command;

use command::{command_line, path_text};

const ERROR_TAIL: usize = 800;

/// One CLI invocation. Paths are supplied by the caller, never built from URLs.
#[derive(Clone, Debug, Default)]
pub struct Spec {
    pub provider: String,
    pub bin: PathBuf,
    pub model: String,
    pub effort: String,
    pub prompt: String,
    pub course_dir: PathBuf,
    pub study_dir: PathBuf,
    pub work_dir: PathBuf,
    pub session: String,
    pub resume: bool,
    pub no_tools: bool,
    /// The Carrel binary the prompt tells the agent to call; empty = none.
    pub carrel: PathBuf,
    /// The learner allowed AI tasks to run any shell command.
    pub allow_commands: bool,
    pub schema: String,
    pub system_prompt: String,
    pub timeout: Option<Duration>,
    pub cancel: Option<procutil::CancelToken>,
}

#[derive(Clone, Debug, Default)]
pub struct Result {
    pub text: String,
    pub structured: Option<Value>,
    pub session: String,
    pub model: String,
    pub usage: Option<Usage>,
    pub usage_by_model: BTreeMap<String, Usage>,
}

pub trait Runner: Send + Sync {
    fn run(&self, spec: Spec, emit: &mut dyn FnMut(Log)) -> std::result::Result<Result, String>;

    fn run_with_usage(
        &self,
        spec: Spec,
        emit: &mut dyn FnMut(Log),
        _emit_usage: &mut dyn FnMut(Usage),
    ) -> std::result::Result<Result, String> {
        self.run(spec, emit)
    }
}

pub fn is_managed(bin: &Path) -> bool {
    super::opencode::is_managed(bin)
}

pub(crate) fn apply_managed_env(command: &mut Command, provider: &str, bin: &Path) {
    command.env("CARREL", "1");
    if super::opencode::is_managed_for(provider, bin) {
        let home = crate::config::config_dir()
            .join("tools")
            .join(provider)
            .join("home");
        for key in ["config", "data", "state", "cache"] {
            command.env(format!("XDG_{}_HOME", key.to_uppercase()), home.join(key));
        }
    }
}

fn prepend_path_dir(command: &mut Command, dir: &Path) {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if dirs.iter().any(|existing| existing == dir) {
        return;
    }
    dirs.insert(0, dir.to_path_buf());
    if let Ok(joined) = std::env::join_paths(dirs) {
        command.env("PATH", joined);
    }
}

pub(super) fn provider_env(command: &mut Command, spec: &Spec) {
    apply_managed_env(command, &spec.provider, &spec.bin);
    command.env("PWD", path_text(&spec.course_dir));
    // Provider self-updaters spawn detached child processes that can flash a console window.
    command.env("DISABLE_AUTOUPDATER", "1");
    if super::detect::uses_env_node(&spec.bin)
        && let Some(node_dir) = super::detect::find_node_dir()
    {
        prepend_path_dir(command, &node_dir);
    }
}

fn model_note(model: &str, effort: &str) -> String {
    let mut parts = Vec::new();
    if !model.is_empty() {
        parts.push(format!("model {model}"));
    }
    if !effort.is_empty() {
        parts.push(format!("{effort} effort"));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" ({})", parts.join(", "))
    }
}

fn looks_like_usage_help(cleaned: &str) -> bool {
    let has_options = cleaned.contains("\nOptions:") || cleaned.starts_with("Options:");
    let has_help_flag = cleaned.contains("--help") && cleaned.contains("--version");
    let has_type_cols = cleaned.contains("[boolean]")
        || cleaned.contains("[string]")
        || cleaned.contains("[array]");
    has_options && (has_help_flag || has_type_cols)
}

fn stderr_tail(text: &str) -> String {
    let cleaned = strip_ansi(text);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if looks_like_usage_help(trimmed) {
        if let Some(err_line) = trimmed.lines().rev().map(str::trim).find(|line| {
            let lower = line.to_ascii_lowercase();
            lower.starts_with("error:")
                || lower.starts_with("unknown argument")
                || lower.starts_with("unknown option")
                || lower.starts_with("invalid value")
                || lower.starts_with("missing required")
        }) {
            return format!("{err_line} (CLI printed usage help)");
        }
        return "CLI rejected its command-line flags (printed usage help; update the CLI or Carrel)"
            .to_owned();
    }
    let lines: Vec<&str> = trimmed.lines().rev().take(5).collect();
    let tail: String = lines.into_iter().rev().collect::<Vec<_>>().join("\n");
    let count = tail.chars().count();
    if count > ERROR_TAIL {
        tail.chars().skip(count - ERROR_TAIL).collect()
    } else {
        tail
    }
}

fn node_install_hint() -> &'static str {
    if cfg!(windows) {
        "winget install OpenJS.NodeJS.LTS"
    } else if cfg!(target_os = "macos") {
        "brew install node"
    } else {
        "sudo apt install nodejs"
    }
}

fn strip_cli_noise(text: &str) -> String {
    let mut cleaned = strip_ansi(text);
    // Remove harmless CLI preamble / env secondary hint substrings without
    // discarding real errors that share the same line (e.g. single-line logs).
    for needle in [
        "[sandbox] Sandbox is off; network policy is not enforced by the local sandbox.",
        "env: use -[v]S to pass options in shebang lines",
    ] {
        cleaned = cleaned.replace(needle, " ");
    }
    let kept: Vec<&str> = cleaned
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    kept.join(" ")
}

fn extract_unknown_flag(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    for needle in [
        "unknown option",
        "unknown argument",
        "unrecognized argument",
        "unexpected argument",
    ] {
        if let Some(pos) = lower.find(needle) {
            let after = text[pos + needle.len()..]
                .trim_start_matches([':', ' ', 's'])
                .trim_start();
            let token = after
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(|c: char| matches!(c, '\'' | '"' | '`' | ',' | '.' | ')' | '('));
            if token.starts_with('-') {
                return Some(token.to_owned());
            }
        }
    }
    None
}

fn extract_disabled_model_clause(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let idx = lower.find("model '").or_else(|| lower.find("model \""))?;
    let tail = &text[idx..];
    let end = tail.find('.').map_or(tail.len(), |p| p + 1);
    let clause = tail[..end].trim();
    let clause_lower = clause.to_ascii_lowercase();
    if clause_lower.contains("disabled")
        || clause_lower.contains("not found")
        || clause_lower.contains("invalid")
        || clause_lower.contains("unsupported")
        || clause_lower.contains("unknown")
    {
        return Some(clause.trim_end_matches('.').to_owned());
    }
    None
}

fn strip_json_error_blob(text: &str) -> String {
    let mut s = text.trim().to_owned();
    // Drop trailing `(Request ID: ...) (code -32000): {"errorType":...}` noise.
    if let Some(pos) = s.find(" (Request ID:") {
        s.truncate(pos);
    } else if let Some(pos) = s.find(" (code -") {
        s.truncate(pos);
    } else if let Some(pos) = s.find(": {\"errorType\"") {
        s.truncate(pos);
    }
    s.trim().trim_end_matches([':', '.']).to_owned()
}

/// Converts raw CLI stderr/exit output into a concise, actionable, plain-English
/// message for both Settings → Test and background job toasts.
///
/// Idempotent and preserves keywords used by `agent::fallback::classify` and
/// OpenCode free-model failover (`not signed in`, `rate limit` / `usage limit`,
/// `workspace usage limit`, `unexpected server error`).
pub fn humanize_provider_error(provider: &str, raw: &str) -> String {
    let name = super::detect::provider_name(provider);
    let cleaned = strip_cli_noise(raw);
    let lower = cleaned.to_ascii_lowercase();

    // Missing Node.js runtime (e.g. bun-installed `#!/usr/bin/env node` shims).
    if lower.contains("env: 'node': no such file")
        || lower.contains("env: node: no such file")
        || lower.contains("env: 'node':")
        || lower.contains("node: not found")
        || lower.contains("'node' is not recognized")
    {
        return format!(
            "{name} needs Node.js, which isn't installed or on PATH. Install Node.js 20+ (e.g. `{}`) and try again, or switch to a provider that doesn't need Node.js.",
            node_install_hint()
        );
    }

    // CLI binary not installed / ENOENT at spawn.
    if lower.contains("cli not found")
        || lower.contains("cannot start ")
        || lower.contains("no such file or directory (os error 2)")
        || lower.contains("program not found")
    {
        return format!(
            "{name} isn't installed or couldn't be started. Reinstall {name} or check its setup in Settings."
        );
    }

    // Authentication / sign-in required (keeps "not signed in" for FailKind::Auth).
    if super::fallback::classify(Some(&cleaned)) == super::fallback::FailKind::Auth
        || lower.contains("kiro-cli login")
        || lower.contains("kiro_api_key")
        || lower.contains("cline auth")
    {
        let login = super::detect::setup(provider)
            .map(|s| s.login_cmd)
            .filter(|c| !c.is_empty());
        return match login {
            Some(cmd) => format!(
                "{name} is not signed in. Click Sign in in Settings (or run `{cmd}` in a terminal), then try again."
            ),
            None => format!(
                "{name} is not signed in. Check your API key or sign-in status in Settings, then try again."
            ),
        };
    }

    // Rate / quota limits (keeps "rate limit" / "usage limit" for FailKind::Limit,
    // and preserves "workspace usage limit" when present).
    if super::fallback::classify(Some(&cleaned)) == super::fallback::FailKind::Limit {
        if lower.contains("workspace usage limit") {
            return format!(
                "{name} hit a workspace usage limit. Wait for it to reset or switch to another provider in Settings."
            );
        }
        return format!(
            "{name} hit a rate limit or usage limit. Wait a moment and retry, or switch to another model or provider in Settings."
        );
    }

    // CLI flag mismatch / usage dump.
    if lower.contains("unknown option")
        || lower.contains("unknown argument")
        || lower.contains("unrecognized argument")
        || lower.contains("unexpected argument")
        || lower.contains("rejected its command-line flags")
        || lower.contains("printed usage help")
    {
        return match extract_unknown_flag(&cleaned) {
            Some(flag) => format!(
                "{name} doesn't support the flag `{flag}` in this version. Update {name} or Carrel, or switch to another provider in Settings."
            ),
            None => format!(
                "{name} doesn't match the command-line flags Carrel expected. Update {name} or Carrel, or switch to another provider in Settings."
            ),
        };
    }

    // Bad / disabled / unsupported model or malformed request payload.
    if lower.contains("improperly formed request")
        || lower.contains("genericvalidationerror")
        || lower.contains("model not found")
        || lower.contains("unknown model")
        || lower.contains("invalid model")
        || lower.contains("unsupported model")
        || lower.contains("is not a valid model")
        || (lower.contains("model '") && lower.contains("disabled"))
        || (lower.contains("model \"") && lower.contains("disabled"))
    {
        if let Some(clause) = extract_disabled_model_clause(&cleaned) {
            return format!(
                "{name} rejected the request ({clause}). Pick one of {name}'s available models in Settings or clear the model override to use its default."
            );
        }
        return format!(
            "{name} rejected the request or selected model. Pick one of {name}'s available models in Settings (or reset it to the default) and try again."
        );
    }

    // OpenCode transient backend failure (preserves "unexpected server error" for failover).
    if lower.contains("unexpected server error") {
        return format!(
            "{name} hit an unexpected server error. Retry in a moment or switch to another model or provider in Settings."
        );
    }

    // Timeout.
    if lower.contains("timed out") {
        return format!(
            "{name} timed out before finishing. Check your connection or try a faster model in Settings."
        );
    }

    // Clean generic fallback without noisy shebang/sandbox/JSON dumps.
    if cleaned.is_empty() {
        return format!(
            "{name} stopped without returning an answer. Check its sign-in status and selected model in Settings, then try again."
        );
    }
    // Avoid double-wrapping already-humanized messages.
    if cleaned.contains("in Settings.")
        || cleaned.contains("in Settings,")
        || cleaned.ends_with("doesn't need Node.js.")
        || cleaned.ends_with("to use its default.")
        || cleaned.ends_with("and try again.")
    {
        return cleaned;
    }
    let trimmed = strip_json_error_blob(&cleaned);
    let summary = if trimmed.is_empty() { cleaned } else { trimmed };
    let clipped: String = if summary.chars().count() > 260 {
        let mut s: String = summary.chars().take(257).collect();
        s.push_str("...");
        s
    } else {
        summary
    };
    format!("{clipped}. Check {name}'s sign-in status and model in Settings, then try again.")
}

fn with_stderr(error: String, stderr: &str) -> String {
    let tail = stderr_tail(stderr);
    if tail.is_empty() {
        strip_ansi(&error)
    } else {
        format!("{}: {tail}", strip_ansi(&error))
    }
}

pub(crate) fn kill_tree(pid: u32) {
    procutil::kill_process_group(pid);
}

/// Job workdirs live under the writable config dir so a hostile OS temp root
/// (e.g. an unwritable `%TEMP%`) cannot break provider runs. If the config
/// root is denied too, fall back to the OS temp dir instead of failing.
fn job_temp_dir() -> std::io::Result<tempfile::TempDir> {
    let root = crate::config::config_dir().join("runtime").join("jobs");
    let in_config = fs::create_dir_all(&root).and_then(|()| {
        tempfile::Builder::new()
            .prefix("carrel-job-")
            .tempdir_in(&root)
    });
    match in_config {
        Ok(dir) => Ok(dir),
        Err(error) => {
            tracing::warn!(
                root = %root.display(),
                error = %error,
                "config scratch dir unusable; falling back to the OS temp dir"
            );
            tempfile::Builder::new().prefix("carrel-job-").tempdir()
        }
    }
}

#[derive(Default)]
pub struct RealRunner;

impl Runner for RealRunner {
    fn run(&self, spec: Spec, emit: &mut dyn FnMut(Log)) -> std::result::Result<Result, String> {
        self.run_with_usage(spec, emit, &mut |_| {})
    }

    fn run_with_usage(
        &self,
        spec: Spec,
        emit: &mut dyn FnMut(Log),
        emit_usage: &mut dyn FnMut(Usage),
    ) -> std::result::Result<Result, String> {
        if spec.provider == "http" {
            return super::http::run_http(spec, emit, emit_usage);
        }
        if spec.bin.as_os_str().is_empty() {
            return Err(humanize_provider_error(
                &spec.provider,
                &format!("{} CLI not found", spec.provider),
            ));
        }
        if super::detect::uses_env_node(&spec.bin) && super::detect::find_node_dir().is_none() {
            return Err(humanize_provider_error(
                &spec.provider,
                "env: 'node': No such file or directory",
            ));
        }
        let _temp_work = if spec.work_dir.as_os_str().is_empty() {
            Some(job_temp_dir().map_err(|error| format!("creating work dir: {error}"))?)
        } else {
            None
        };
        let work_dir = _temp_work
            .as_ref()
            .map_or_else(|| spec.work_dir.clone(), |dir| dir.path().to_path_buf());
        if spec
            .cancel
            .as_ref()
            .is_some_and(procutil::CancelToken::is_cancelled)
        {
            return Err("cancelled".to_owned());
        }
        let mut run = || {
            let plan = command_line(&spec, &work_dir)?;
            let args = plan.args;
            let stdin = plan.stdin;
            let last_file = plan.last_file;
            let mut command = Command::new(&spec.bin);
            command
                .args(&args)
                .current_dir(&spec.course_dir)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            provider_env(&mut command, &spec);
            procutil::hide_window(&mut command);
            procutil::configure_process_group(&mut command);
            let mut child = command
                .spawn()
                .map_err(|error| format!("cannot start {}: {error}", spec.provider))?;
            let child_pid = child.id();
            let done_flag = Arc::new(AtomicBool::new(false));
            struct DoneGuard(Arc<AtomicBool>);
            impl Drop for DoneGuard {
                fn drop(&mut self) {
                    self.0.store(true, Ordering::Relaxed);
                }
            }
            let _done_guard = DoneGuard(Arc::clone(&done_flag));
            let timed_out = Arc::new(AtomicBool::new(false));
            let cancelled = Arc::new(AtomicBool::new(false));
            let _watchdog = (spec.timeout.is_some() || spec.cancel.is_some()).then(|| {
                let done = Arc::clone(&done_flag);
                let hit = Arc::clone(&timed_out);
                let was_cancelled = Arc::clone(&cancelled);
                let cancel_tok = spec.cancel.clone();
                let deadline = spec.timeout.map(|limit| Instant::now() + limit);
                std::thread::spawn(move || {
                    while !done.load(Ordering::Relaxed) {
                        if cancel_tok
                            .as_ref()
                            .is_some_and(procutil::CancelToken::is_cancelled)
                        {
                            was_cancelled.store(true, Ordering::Relaxed);
                            kill_tree(child_pid);
                            break;
                        }
                        if let Some(limit_at) = deadline {
                            let now = Instant::now();
                            if now >= limit_at {
                                hit.store(true, Ordering::Relaxed);
                                kill_tree(child_pid);
                                break;
                            }
                            let step = (limit_at - now).min(Duration::from_millis(100));
                            std::thread::sleep(step);
                        } else {
                            std::thread::sleep(Duration::from_millis(100));
                        }
                    }
                })
            });
            let stdout = child.stdout.take().ok_or("missing stdout pipe")?;
            let stderr = child.stderr.take().ok_or("missing stderr pipe")?;
            let stdin_writer = child.stdin.take().map(|mut input| {
                std::thread::spawn(move || {
                    // Ignore broken pipe if CLI exited early (e.g. auth/flag error);
                    // stdout/stderr will explain why.
                    let _ = input.write_all(&stdin);
                    drop(input);
                })
            });
            let stderr_reader = std::thread::spawn(move || {
                let mut text = String::new();
                let _ = BufReader::new(stderr).read_to_string(&mut text);
                text
            });
            let bin_name = spec
                .bin
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&spec.provider);
            emit(Log::new(
                "info",
                &format!(
                    "Starting {bin_name}{}",
                    model_note(&spec.model, &spec.effort)
                ),
            ));
            let strip = vec![path_text(&spec.study_dir), path_text(&spec.course_dir)];
            let started_at = Instant::now();
            let mut parser = super::stream::parser_with_strip(&spec.provider, strip);
            for line in BufReader::new(stdout).lines() {
                let line = match line {
                    Ok(l) => l,
                    Err(error) => {
                        emit(Log::new("error", &format!("reading output: {error}")));
                        break;
                    }
                };
                if line.trim().is_empty() {
                    continue;
                }
                parser.line(&line);
                for log in parser.take_logs() {
                    emit(log);
                }
                if let Some(mut usage) = parser.take_usage() {
                    if usage.duration_ms.is_none() {
                        usage.duration_ms = Some(started_at.elapsed().as_millis() as i64);
                    }
                    emit_usage(usage);
                }
            }
            let status = child
                .wait()
                .map_err(|error| format!("waiting for CLI: {error}"))?;
            done_flag.store(true, Ordering::Relaxed);
            if let Some(writer) = stdin_writer {
                let _ = writer.join();
            }
            let stderr_text = stderr_reader.join().unwrap_or_default();
            let StreamResult {
                mut text,
                mut structured,
                session,
                model,
                usage,
                usage_by_model,
                error,
            } = super::stream::Parser::finish(parser);
            if let Some(lf) = last_file
                && let Ok(raw) = fs::read_to_string(&lf)
                && !raw.trim().is_empty()
            {
                text = raw.trim().to_owned();
                if !spec.schema.trim().is_empty() {
                    let stripped = text
                        .trim()
                        .trim_start_matches("```json")
                        .trim_start_matches("```")
                        .trim_end_matches("```")
                        .trim();
                    if let Ok(parsed) = serde_json::from_str::<Value>(stripped) {
                        structured = Some(parsed);
                    }
                }
            }
            let session = if session.is_empty() {
                spec.session.clone()
            } else {
                session
            };
            let model = if model.is_empty() {
                spec.model.clone()
            } else {
                model
            };
            let result = Result {
                text,
                structured,
                session,
                model,
                usage,
                usage_by_model,
            };
            if cancelled.load(Ordering::Relaxed) {
                return Err("cancelled".to_owned());
            }
            if timed_out.load(Ordering::Relaxed) {
                let raw = with_stderr(format!("{} timed out", spec.provider), &stderr_text);
                return Err(humanize_provider_error(&spec.provider, &raw));
            }
            if let Some(error) = error {
                let is_generic_empty =
                    !status.success() && error.ends_with("ended without an answer");
                let msg = if is_generic_empty {
                    format!("{} exited ({status})", spec.provider)
                } else {
                    error
                };
                let raw = with_stderr(msg, &stderr_text);
                return Err(humanize_provider_error(&spec.provider, &raw));
            }
            if !status.success() {
                let raw = with_stderr(format!("{} exited ({status})", spec.provider), &stderr_text);
                return Err(humanize_provider_error(&spec.provider, &raw));
            }
            Ok(result)
        };
        run()
    }
}

#[cfg(test)]
mod tests;
