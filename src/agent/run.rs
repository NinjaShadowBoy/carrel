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

struct CommandPlan {
    args: Vec<String>,
    stdin: Vec<u8>,
    last_file: Option<PathBuf>,
}

fn schema_note(schema: &str) -> String {
    let compact = serde_json::from_str::<Value>(schema)
        .ok()
        .and_then(|v| serde_json::to_string(&v).ok())
        .unwrap_or_else(|| schema.trim().to_owned());
    format!(
        "\n\n## Output format\n\nWhen the work is done, your final message must be only a JSON object that matches this JSON schema, with no text and no code fence around it:\n\n{compact}\n"
    )
}

const CLAUDE_KEPT_KEYS: &[&str] = &[
    "env",
    "apiKeyHelper",
    "awsAuthRefresh",
    "awsCredentialExport",
    "forceLoginMethod",
    "forceLoginOrgUUID",
    "model",
];

fn claude_kept_settings() -> Option<String> {
    let home = crate::fsutil::home_dir()?;
    let raw = fs::read_to_string(home.join(".claude").join("settings.json")).ok()?;
    let all = serde_json::from_str::<serde_json::Map<String, Value>>(&raw).ok()?;
    let mut kept = serde_json::Map::new();
    for &key in CLAUDE_KEPT_KEYS {
        if let Some(val) = all.get(key) {
            kept.insert(key.to_owned(), val.clone());
        }
    }
    if kept.is_empty() {
        return None;
    }
    serde_json::to_string(&Value::Object(kept)).ok()
}

fn command_line(spec: &Spec, work_dir: &Path) -> std::result::Result<CommandPlan, String> {
    let model = spec.model.as_str();
    let session = spec.session.as_str();
    let has_schema = !spec.schema.trim().is_empty();
    let schema_file = if has_schema && matches!(spec.provider.as_str(), "codex" | "antigravity") {
        let path = work_dir.join("schema.json");
        fs::write(&path, spec.schema.as_bytes())
            .map_err(|error| format!("writing schema file: {error}"))?;
        Some(path)
    } else {
        None
    };
    let mut prompt = spec.prompt.clone();
    if has_schema
        && matches!(
            spec.provider.as_str(),
            "opencode"
                | "copilot"
                | "kilo"
                | "cursor"
                | "cline"
                | "kiro"
                | "qwen"
                | "aider"
                | "goose"
                | "crush"
                | "amp"
                | "deepseek"
                | "hermes"
                | "pi"
                | "grok"
        )
    {
        prompt.push_str(&schema_note(&spec.schema));
    }

    let mut last_file = None;
    let args: Vec<String> = match spec.provider.as_str() {
        "claude" => {
            let mut args = vec![
                "-p".into(),
                "--output-format".into(),
                "stream-json".into(),
                "--verbose".into(),
                "--include-partial-messages".into(),
                "--permission-mode".into(),
                "acceptEdits".into(),
            ];
            if !model.is_empty() {
                args.extend(["--model".into(), model.into()]);
            }
            if !session.is_empty() {
                let flag = if spec.resume {
                    "--resume"
                } else {
                    "--session-id"
                };
                args.extend([flag.into(), session.into()]);
            }
            if has_schema {
                let compact = serde_json::from_str::<Value>(&spec.schema)
                    .ok()
                    .and_then(|v| serde_json::to_string(&v).ok())
                    .unwrap_or_else(|| spec.schema.trim().to_owned());
                args.extend(["--json-schema".into(), compact]);
            }
            args.extend([
                "--setting-sources".into(),
                String::new(),
                "--strict-mcp-config".into(),
            ]);
            if let Some(kept) = claude_kept_settings() {
                args.extend(["--settings".into(), kept]);
            }
            if !spec.system_prompt.is_empty() {
                args.extend(["--system-prompt".into(), spec.system_prompt.clone()]);
            }
            if spec.no_tools {
                args.extend(["--tools".into(), String::new()]);
            } else {
                args.extend([
                    "--add-dir".into(),
                    path_text(&spec.study_dir),
                    "--allowedTools".into(),
                    "Read".into(),
                    "Write".into(),
                    "Edit".into(),
                    "Glob".into(),
                    "Grep".into(),
                    "WebSearch".into(),
                    "WebFetch".into(),
                ]);
            }
            args
        }
        "codex" => {
            let mut args = if spec.resume && !session.is_empty() {
                vec![
                    "exec".into(),
                    "resume".into(),
                    "--json".into(),
                    "--skip-git-repo-check".into(),
                    "-c".into(),
                    "sandbox_mode=\"workspace-write\"".into(),
                ]
            } else {
                vec![
                    "exec".into(),
                    "--json".into(),
                    "-C".into(),
                    path_text(&spec.course_dir),
                    "--sandbox".into(),
                    "workspace-write".into(),
                    "--skip-git-repo-check".into(),
                ]
            };
            if !model.is_empty() {
                args.extend(["-m".into(), model.into()]);
            }
            if !spec.effort.is_empty() {
                args.extend([
                    "-c".into(),
                    format!("model_reasoning_effort=\"{}\"", spec.effort),
                ]);
            }
            if let Some(ref sf) = schema_file {
                args.extend(["--output-schema".into(), path_text(sf)]);
            }
            if !work_dir.as_os_str().is_empty() {
                let lf = work_dir.join("last-message.txt");
                args.extend(["-o".into(), path_text(&lf)]);
                last_file = Some(lf);
            }
            if spec.resume && !session.is_empty() {
                args.push(session.to_owned());
            }
            args.push("-".into());
            args
        }
        "antigravity" => {
            let mut args = vec![
                "--input-format".into(),
                "stream-json".into(),
                "--output-format".into(),
                "stream-json".into(),
                "--disable-slash-commands".into(),
            ];
            if spec.no_tools {
                args.push("--sandbox".into());
            } else {
                args.extend([
                    "--mode".into(),
                    "accept-edits".into(),
                    "--dangerously-skip-permissions".into(),
                ]);
            }
            if !model.is_empty() {
                args.extend(["--model".into(), model.into()]);
            }
            if !spec.effort.is_empty() {
                args.extend(["--effort".into(), spec.effort.clone()]);
            }
            if spec.resume && !session.is_empty() {
                args.extend(["--conversation".into(), session.into()]);
            }
            if let Some(ref sf) = schema_file {
                args.extend(["--json-schema".into(), path_text(sf)]);
            }
            let add_dir = if spec.study_dir.as_os_str().is_empty() {
                &spec.course_dir
            } else {
                &spec.study_dir
            };
            if !add_dir.as_os_str().is_empty() {
                args.extend(["--add-dir".into(), path_text(add_dir)]);
            }
            args.push("-p=".into());
            let stdin =
                serde_json::json!({"event":"user","message":{"role":"user","content":prompt}})
                    .to_string()
                    + "\n";
            return Ok(CommandPlan {
                args,
                stdin: stdin.into_bytes(),
                last_file,
            });
        }
        "opencode" => {
            let mut args = vec![
                "run".into(),
                "--pure".into(),
                "--format".into(),
                "json".into(),
                "--thinking".into(),
                "--auto".into(),
            ];
            if !model.is_empty() {
                args.extend(["-m".into(), model.into()]);
            }
            if spec.resume && !session.is_empty() {
                args.extend(["-s".into(), session.into()]);
            }
            args
        }
        "kilo" => {
            let mut args = vec![
                "run".into(),
                "--format".into(),
                "json".into(),
                "--auto".into(),
            ];
            if !model.is_empty() {
                args.extend(["-m".into(), model.into()]);
            }
            if spec.resume && !session.is_empty() {
                args.extend(["-s".into(), session.into()]);
            }
            args
        }
        "cursor" | "cline" => {
            let prompt_file = work_dir.join("prompt.md");
            fs::write(&prompt_file, &prompt)
                .map_err(|error| format!("writing prompt file: {error}"))?;
            let note = format!(
                "Your full instructions for this task are in the file {}. Read that whole file first, then do exactly what it says.",
                path_text(&prompt_file)
            );
            let mut args = if spec.provider == "cursor" {
                vec![
                    "-p".into(),
                    "--output-format".into(),
                    "stream-json".into(),
                    "--force".into(),
                    "--trust".into(),
                    "--workspace".into(),
                    path_text(&spec.course_dir),
                ]
            } else {
                vec!["--json".into(), "--cwd".into(), path_text(&spec.course_dir)]
            };
            if !model.is_empty() {
                let flag = if spec.provider == "cursor" {
                    "--model"
                } else {
                    "-m"
                };
                args.extend([flag.into(), model.into()]);
            }
            if spec.resume && !session.is_empty() {
                let flag = if spec.provider == "cursor" {
                    "--resume"
                } else {
                    "--id"
                };
                args.extend([flag.into(), session.into()]);
            }
            args.push(note);
            return Ok(CommandPlan {
                args,
                stdin: Vec::new(),
                last_file,
            });
        }
        "kiro" => {
            let mut args = vec![
                "chat".into(),
                "--no-interactive".into(),
                "--trust-all-tools".into(),
            ];
            if !model.is_empty() && model != "auto" {
                args.extend(["--model".into(), model.into()]);
            }
            if spec.resume && !session.is_empty() {
                args.extend(["--resume-id".into(), session.into()]);
            }
            args
        }
        "copilot" => {
            let add_dir = if spec.study_dir.as_os_str().is_empty() {
                &spec.course_dir
            } else {
                &spec.study_dir
            };
            let mut args = vec![
                "--output-format".into(),
                "json".into(),
                "--allow-all-tools".into(),
                "--allow-all-urls".into(),
                "--no-ask-user".into(),
                "--no-color".into(),
                "--no-auto-update".into(),
                "--disable-builtin-mcps".into(),
                "--add-dir".into(),
                path_text(add_dir),
            ];
            if !model.is_empty() {
                args.extend(["--model".into(), model.into()]);
            }
            if spec.resume && !session.is_empty() {
                args.push(format!("--resume={session}"));
            }
            args
        }
        "qwen" => {
            // The prompt goes over stdin: Qwen reads piped input in headless
            // mode, and argv is capped at ~32 KiB on Windows.
            if !spec.system_prompt.is_empty() {
                prompt = format!("{}\n\n{prompt}", spec.system_prompt);
            }
            let mut args = vec![
                "--output-format".into(),
                "json".into(),
                "--approval-mode".into(),
                if spec.no_tools { "plan" } else { "yolo" }.into(),
            ];
            if !model.is_empty() {
                args.extend(["-m".into(), model.into()]);
            }
            if spec.resume && !session.is_empty() {
                args.extend(["--resume".into(), session.into()]);
            }
            let add_dir = if spec.study_dir.as_os_str().is_empty() {
                &spec.course_dir
            } else {
                &spec.study_dir
            };
            if !spec.no_tools && !add_dir.as_os_str().is_empty() {
                args.extend(["--include-directories".into(), path_text(add_dir)]);
            }
            return Ok(CommandPlan {
                args,
                stdin: format!("{prompt}\n").into_bytes(),
                last_file,
            });
        }
        "deepseek" => {
            // `dsh --profile headless` answers one task; the task comes from
            // stdin when the positional argument is omitted.
            let mut args = vec![
                "--profile".into(),
                "headless".into(),
                "--approval-policy".into(),
                "never".into(),
            ];
            if spec.resume && !session.is_empty() {
                args.extend(["--session-id".into(), session.into()]);
            }
            let add_dir = if spec.study_dir.as_os_str().is_empty() {
                &spec.course_dir
            } else {
                &spec.study_dir
            };
            if !spec.no_tools && !add_dir.as_os_str().is_empty() {
                args.extend([
                    "--permission-mode".into(),
                    "workspace-write".into(),
                    "--add-dir".into(),
                    path_text(add_dir),
                ]);
            }
            return Ok(CommandPlan {
                args,
                stdin: format!("{prompt}\n").into_bytes(),
                last_file,
            });
        }
        "hermes" => {
            let mut args = Vec::new();
            if spec.resume && !session.is_empty() {
                args.extend(["--resume".into(), session.into()]);
            }
            args.extend([
                "chat".into(),
                "--query-file".into(),
                "-".into(),
                "-Q".into(),
            ]);
            if !model.is_empty() {
                args.extend(["--model".into(), model.into()]);
            }
            if !spec.no_tools {
                args.push("--yolo".into());
            }
            return Ok(CommandPlan {
                args,
                stdin: format!("{prompt}\n").into_bytes(),
                last_file,
            });
        }
        "pi" => {
            // Print mode: final assistant text only. Piped stdin becomes the
            // first prompt, so long prompts never hit argv limits.
            let mut args = vec!["--print".into()];
            if !model.is_empty() {
                args.extend(["--model".into(), model.into()]);
            }
            return Ok(CommandPlan {
                args,
                stdin: format!("{prompt}\n").into_bytes(),
                last_file,
            });
        }
        "grok" => {
            // `-p` is required in headless mode, so the prompt stays in argv
            // (Grok also reads piped stdin as extra context).
            let mut args = vec![
                "-p".into(),
                prompt.clone(),
                "--output-format".into(),
                "json".into(),
                "--no-auto-update".into(),
            ];
            if !model.is_empty() {
                args.extend(["-m".into(), model.into()]);
            }
            if !spec.effort.is_empty() {
                args.extend(["--effort".into(), spec.effort.clone()]);
            }
            if spec.resume && !session.is_empty() {
                args.extend(["-r".into(), session.into()]);
            }
            if spec.no_tools {
                args.extend(["--max-turns".into(), "1".into()]);
            } else {
                args.push("--always-approve".into());
            }
            return Ok(CommandPlan {
                args,
                stdin: Vec::new(),
                last_file,
            });
        }
        "aider" => {
            let prompt_file = work_dir.join("aider-message.md");
            fs::write(&prompt_file, &prompt)
                .map_err(|error| format!("writing aider prompt file: {error}"))?;
            let mut args = vec![
                "--message-file".into(),
                path_text(&prompt_file),
                "--no-auto-commits".into(),
                "--no-stream".into(),
                "--no-pretty".into(),
                "--no-suggest-shell-commands".into(),
                "--no-check-update".into(),
            ];
            if spec.no_tools {
                // Dry run: Aider still plans edits but never writes them.
                args.push("--dry-run".into());
            } else {
                args.push("--yes-always".into());
            }
            if !model.is_empty() {
                args.extend(["--model".into(), model.into()]);
            }
            return Ok(CommandPlan {
                args,
                stdin: Vec::new(),
                last_file,
            });
        }
        "goose" => {
            if !spec.system_prompt.is_empty() {
                prompt = format!("{}\n\n{prompt}", spec.system_prompt);
            }
            let mut args = vec![
                "run".into(),
                "-i".into(),
                "-".into(),
                "--output-format".into(),
                "text".into(),
                "--no-session".into(),
            ];
            if !model.is_empty() {
                args.extend(["--model".into(), model.into()]);
            }
            return Ok(CommandPlan {
                args,
                stdin: format!("{prompt}\n").into_bytes(),
                last_file,
            });
        }
        "crush" => {
            let mut args = Vec::new();
            if !spec.no_tools {
                args.push("-y".into());
            }
            args.push("run".into());
            if !model.is_empty() {
                args.extend(["-m".into(), model.into()]);
            }
            if !spec.effort.is_empty() {
                args.extend(["--reasoning-effort".into(), spec.effort.clone()]);
            }
            if spec.resume && !session.is_empty() {
                args.extend(["-s".into(), session.into()]);
            }
            args.push("--quiet".into());
            return Ok(CommandPlan {
                args,
                stdin: format!("{prompt}\n").into_bytes(),
                last_file,
            });
        }
        "amp" => {
            let mut args = vec!["-x".into()];
            if !spec.no_tools {
                args.push("--dangerously-allow-all".into());
            }
            if !spec.system_prompt.is_empty() {
                prompt.push_str("\n\n");
                prompt.push_str(&spec.system_prompt);
            }
            return Ok(CommandPlan {
                args,
                stdin: format!("{prompt}\n").into_bytes(),
                last_file,
            });
        }
        other => return Err(format!("unknown provider {other:?}")),
    };
    Ok(CommandPlan {
        args,
        stdin: prompt.into_bytes(),
        last_file,
    })
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

pub fn is_managed(bin: &Path) -> bool {
    super::opencode::is_managed(bin)
}

pub(crate) fn apply_managed_env(command: &mut Command, provider: &str, bin: &Path) {
    command.env("CARREL", "1");
    if is_managed(bin) {
        let home = crate::config::config_dir()
            .join("tools")
            .join(provider)
            .join("home");
        for key in ["config", "data", "state", "cache"] {
            command.env(format!("XDG_{}_HOME", key.to_uppercase()), home.join(key));
        }
    }
}

fn provider_env(command: &mut Command, spec: &Spec) {
    apply_managed_env(command, &spec.provider, &spec.bin);
    command.env("PWD", path_text(&spec.course_dir));
    // Provider self-updaters spawn detached child processes that can flash a console window.
    command.env("DISABLE_AUTOUPDATER", "1");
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
            return Err(format!("{} CLI not found", spec.provider));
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
                return Err(with_stderr(
                    format!("{} timed out", spec.provider),
                    &stderr_text,
                ));
            }
            if let Some(error) = error {
                let is_generic_empty =
                    !status.success() && error.ends_with("ended without an answer");
                let msg = if is_generic_empty {
                    format!("{} exited ({status})", spec.provider)
                } else {
                    error
                };
                return Err(with_stderr(msg, &stderr_text));
            }
            if !status.success() {
                return Err(with_stderr(
                    format!("{} exited ({status})", spec.provider),
                    &stderr_text,
                ));
            }
            Ok(result)
        };
        run()
    }
}

#[cfg(test)]
mod tests {
    use super::{Spec, command_line};
    use std::{
        ffi::OsString,
        fs,
        path::{Path, PathBuf},
        sync::{Mutex, MutexGuard},
    };

    static CONFIG_ENV_LOCK: Mutex<()> = Mutex::new(());

    struct ConfigEnv {
        _guard: MutexGuard<'static, ()>,
        previous: Option<OsString>,
    }

    impl ConfigEnv {
        fn set(path: &Path) -> Self {
            let guard = CONFIG_ENV_LOCK
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            let previous = std::env::var_os("CARREL_CONFIG_DIR");
            // SAFETY: the lock above serialises every writer in this test binary.
            unsafe { std::env::set_var("CARREL_CONFIG_DIR", path) };
            Self {
                _guard: guard,
                previous,
            }
        }
    }

    impl Drop for ConfigEnv {
        fn drop(&mut self) {
            match &self.previous {
                Some(value) => unsafe { std::env::set_var("CARREL_CONFIG_DIR", value) },
                None => unsafe { std::env::remove_var("CARREL_CONFIG_DIR") },
            }
        }
    }

    fn spec(provider: &str) -> Spec {
        Spec {
            provider: provider.to_owned(),
            course_dir: PathBuf::from("C/course"),
            study_dir: PathBuf::from("C/course/study"),
            model: "m-1".into(),
            effort: "high".into(),
            session: "s-1".into(),
            resume: true,
            ..Spec::default()
        }
    }

    #[test]
    fn args_follow_each_cli_contract() {
        let tmp = tempfile::tempdir().unwrap();
        let mut codex_spec = spec("codex");
        codex_spec.schema = r#"{ "type": "object" }"#.into();
        codex_spec.no_tools = true;
        let codex = command_line(&codex_spec, tmp.path()).unwrap().args;
        assert_eq!(codex[..3], ["exec", "resume", "--json"]);
        assert!(codex.contains(&"--output-schema".to_owned()));
        assert!(codex.contains(&"s-1".to_owned()));
        assert_eq!(codex.last().map(String::as_str), Some("-"));
        assert!(tmp.path().join("schema.json").is_file());

        let mut claude_spec = spec("claude");
        claude_spec.schema = r#"{ "type": "object" }"#.into();
        let claude = command_line(&claude_spec, tmp.path()).unwrap().args;
        assert!(claude.contains(&"--include-partial-messages".to_owned()));
        assert!(claude.contains(&"--json-schema".to_owned()));
        assert!(claude.contains(&r#"{"type":"object"}"#.to_owned()));

        let opencode = command_line(&spec("opencode"), PathBuf::new().as_path())
            .unwrap()
            .args;
        assert!(opencode.contains(&"--pure".to_owned()));
        assert!(opencode.contains(&"--thinking".to_owned()));
        assert!(!opencode.contains(&"--standalone".to_owned()));
        assert!(opencode.contains(&"-s".to_owned()));

        let mut agy_spec = spec("antigravity");
        agy_spec.schema = r#"{"type":"object"}"#.into();
        let agy = command_line(&agy_spec, tmp.path()).unwrap().args;
        assert!(agy.contains(&"--output-format".to_owned()));
        assert!(agy.contains(&"stream-json".to_owned()));
        assert!(agy.contains(&"--json-schema".to_owned()));
        let kilo = command_line(&spec("kilo"), tmp.path()).unwrap().args;
        assert!(kilo.contains(&"--format".to_owned()));
        let copilot = command_line(&spec("copilot"), tmp.path()).unwrap().args;
        assert!(copilot.contains(&"--output-format".to_owned()));
        let cursor = command_line(&spec("cursor"), tmp.path()).unwrap().args;
        assert!(cursor.contains(&"--workspace".to_owned()));
        let cline = command_line(&spec("cline"), tmp.path()).unwrap().args;
        assert!(cline.contains(&"--cwd".to_owned()));
        let kiro = command_line(&spec("kiro"), tmp.path()).unwrap().args;
        assert!(kiro.contains(&"--no-interactive".to_owned()));

        let qwen = command_line(&spec("qwen"), tmp.path()).unwrap();
        assert!(qwen.args.contains(&"--output-format".to_owned()));
        assert!(qwen.args.contains(&"--resume".to_owned()));
        assert!(qwen.args.contains(&"s-1".to_owned()));
        assert!(!qwen.stdin.is_empty());

        let aider = command_line(&spec("aider"), tmp.path()).unwrap();
        assert!(aider.args.contains(&"--message-file".to_owned()));
        assert!(aider.args.contains(&"--yes-always".to_owned()));
        assert!(tmp.path().join("aider-message.md").is_file());
        let mut aider_no_tools = spec("aider");
        aider_no_tools.no_tools = true;
        let aider_no_tools = command_line(&aider_no_tools, tmp.path()).unwrap().args;
        assert!(aider_no_tools.contains(&"--dry-run".to_owned()));
        assert!(!aider_no_tools.contains(&"--yes-always".to_owned()));

        let goose = command_line(&spec("goose"), tmp.path()).unwrap();
        assert_eq!(goose.args[..2], ["run", "-i"]);
        assert!(!goose.stdin.is_empty());

        let crush = command_line(&spec("crush"), tmp.path()).unwrap();
        assert!(crush.args.contains(&"run".to_owned()));
        assert!(crush.args.contains(&"-y".to_owned()));
        assert!(crush.args.contains(&"-s".to_owned()));

        let amp = command_line(&spec("amp"), tmp.path()).unwrap();
        assert!(amp.args.contains(&"-x".to_owned()));
        assert!(amp.args.contains(&"--dangerously-allow-all".to_owned()));
        assert!(!amp.stdin.is_empty());

        let deepseek = command_line(&spec("deepseek"), tmp.path()).unwrap();
        assert_eq!(deepseek.args[..2], ["--profile", "headless"]);
        assert!(!deepseek.stdin.is_empty());

        let hermes = command_line(&spec("hermes"), tmp.path()).unwrap();
        assert!(hermes.args.contains(&"chat".to_owned()));
        assert!(hermes.args.contains(&"--query-file".to_owned()));
        assert!(hermes.args.contains(&"--yolo".to_owned()));

        let pi = command_line(&spec("pi"), tmp.path()).unwrap();
        assert!(pi.args.contains(&"--print".to_owned()));
        assert!(!pi.stdin.is_empty());

        let grok = command_line(&spec("grok"), tmp.path()).unwrap();
        assert!(grok.args.contains(&"-p".to_owned()));
        assert!(grok.args.contains(&"--output-format".to_owned()));
        assert!(grok.args.contains(&"--always-approve".to_owned()));
        assert!(grok.args.contains(&"-r".to_owned()));
        assert!(grok.stdin.is_empty());

        assert!(command_line(&spec("unknown-cli"), tmp.path()).is_err());
    }

    #[test]
    fn no_tools_flags_follow_each_adapter() {
        let tmp = tempfile::tempdir().unwrap();
        let no_tools = |provider: &str| {
            let mut spec = spec(provider);
            spec.no_tools = true;
            command_line(&spec, tmp.path()).unwrap()
        };

        let claude = no_tools("claude");
        assert!(
            claude
                .args
                .windows(2)
                .any(|pair| pair[0] == "--tools" && pair[1].is_empty())
        );
        assert!(!claude.args.contains(&"--add-dir".to_owned()));
        assert!(
            no_tools("antigravity")
                .args
                .contains(&"--sandbox".to_owned())
        );
        assert!(no_tools("qwen").args.contains(&"plan".to_owned()));
        assert!(
            !no_tools("qwen")
                .args
                .contains(&"--include-directories".to_owned())
        );
        assert!(!no_tools("hermes").args.contains(&"--yolo".to_owned()));
        assert!(!no_tools("crush").args.contains(&"-y".to_owned()));
        assert!(
            !no_tools("amp")
                .args
                .contains(&"--dangerously-allow-all".to_owned())
        );
        assert!(
            !no_tools("deepseek")
                .args
                .contains(&"--permission-mode".to_owned())
        );
        let aider = no_tools("aider");
        assert!(aider.args.contains(&"--dry-run".to_owned()));
        assert!(!aider.args.contains(&"--yes-always".to_owned()));
        let grok = no_tools("grok");
        assert!(grok.args.contains(&"--max-turns".to_owned()));
        assert!(!grok.args.contains(&"--always-approve".to_owned()));
    }

    #[test]
    fn resume_flags_only_fire_when_requested() {
        let tmp = tempfile::tempdir().unwrap();
        for (provider, flag) in [
            ("qwen", "--resume"),
            ("grok", "-r"),
            ("deepseek", "--session-id"),
            ("hermes", "--resume"),
            ("crush", "-s"),
        ] {
            let args = command_line(&spec(provider), tmp.path()).unwrap().args;
            assert!(args.contains(&flag.to_owned()), "{provider} missing {flag}");
            assert!(
                args.contains(&"s-1".to_owned()),
                "{provider} missing session"
            );
            let mut fresh = spec(provider);
            fresh.resume = false;
            let args = command_line(&fresh, tmp.path()).unwrap().args;
            assert!(
                !args.contains(&"s-1".to_owned()),
                "{provider} resumed anyway"
            );
        }
    }

    #[test]
    fn every_registered_cli_provider_has_an_adapter_and_parser() {
        let tmp = tempfile::tempdir().unwrap();
        for id in crate::model::PROVIDER_IDS
            .iter()
            .filter(|id| **id != "http")
        {
            assert!(
                command_line(&spec(id), tmp.path()).is_ok(),
                "missing command_line adapter for {id}"
            );
            let _ = crate::agent::stream::parser(id);
        }
    }

    #[test]
    fn job_temp_dir_sits_under_config_runtime_jobs() {
        // Keep the test independent of the flaky OS temp root under test here.
        let scratch_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        fs::create_dir_all(&scratch_root).unwrap();
        let root = tempfile::Builder::new()
            .prefix("config-root-")
            .tempdir_in(scratch_root)
            .unwrap();
        let _env = ConfigEnv::set(root.path());
        let work = super::job_temp_dir().unwrap();
        let jobs = root.path().join("runtime").join("jobs");
        assert!(jobs.is_dir());
        assert!(work.path().is_dir());
        assert!(work.path().starts_with(&jobs));
        assert!(
            work.path()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("carrel-job-")
        );
    }

    #[test]
    fn stderr_tail_summarizes_yargs_usage_dumps_and_keeps_tail() {
        let usage = "opencode run [message..]\n\nOptions:\n  -h, --help      show help  [boolean]\n  -v, --version   show version [boolean]\n      --thinking  show thinking blocks [boolean]\n  -i, --interactive run interactive [boolean] [default: false]";
        let msg = super::stderr_tail(usage);
        assert!(msg.contains("rejected its command-line flags"), "{msg}");
        assert!(!msg.contains("--thinking"), "{msg}");

        let usage_with_err = format!("{usage}\n\nUnknown argument: --standalone");
        let msg2 = super::stderr_tail(&usage_with_err);
        assert!(msg2.contains("Unknown argument: --standalone"), "{msg2}");

        let long = format!("{}FINAL_ERROR_TOKEN", "x".repeat(super::ERROR_TAIL + 120));
        let tail = super::stderr_tail(&long);
        assert!(tail.ends_with("FINAL_ERROR_TOKEN"), "{tail}");
        assert_eq!(tail.chars().count(), super::ERROR_TAIL);
    }
}
