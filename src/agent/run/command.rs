//! Command lines for the provider CLIs: one function per provider.
//!
//! Each function returns the arguments and what goes to stdin. The prompt goes
//! over stdin wherever the CLI allows it, because argv is capped at about
//! 32 KiB on Windows.

use super::Spec;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) struct CommandPlan {
    pub(super) args: Vec<String>,
    pub(super) stdin: Vec<u8>,
    pub(super) last_file: Option<PathBuf>,
}

impl CommandPlan {
    fn with_stdin(args: Vec<String>, stdin: String) -> Self {
        Self {
            args,
            stdin: stdin.into_bytes(),
            last_file: None,
        }
    }
}

/// Providers without a schema flag: the schema is described in the prompt.
const SCHEMA_IN_PROMPT: &[&str] = &[
    "opencode", "copilot", "kilo", "cursor", "cline", "kiro", "qwen", "aider", "goose", "crush",
    "amp", "deepseek", "hermes", "pi", "grok",
];

/// Providers that read the schema from a file.
const SCHEMA_IN_FILE: &[&str] = &["codex", "antigravity"];

pub(super) fn command_line(spec: &Spec, work_dir: &Path) -> Result<CommandPlan, String> {
    let provider = spec.provider.as_str();
    let has_schema = !spec.schema.trim().is_empty();
    let schema_file = if has_schema && SCHEMA_IN_FILE.contains(&provider) {
        let path = work_dir.join("schema.json");
        fs::write(&path, spec.schema.as_bytes())
            .map_err(|error| format!("writing schema file: {error}"))?;
        Some(path)
    } else {
        None
    };
    let mut prompt = spec.prompt.clone();
    if has_schema && SCHEMA_IN_PROMPT.contains(&provider) {
        prompt.push_str(&schema_note(&spec.schema));
    }
    Ok(match provider {
        "claude" => claude(spec, prompt),
        "codex" => codex(spec, prompt, work_dir, schema_file.as_deref()),
        "antigravity" => antigravity(spec, prompt, schema_file.as_deref()),
        "opencode" => opencode(spec, prompt),
        "kilo" => kilo(spec, prompt),
        "cursor" | "cline" => cursor_or_cline(spec, prompt, work_dir)?,
        "kiro" => kiro(spec, prompt),
        "copilot" => copilot(spec, prompt),
        "qwen" => qwen(spec, prompt),
        "deepseek" => deepseek(spec, prompt),
        "hermes" => hermes(spec, prompt),
        "pi" => pi(spec, prompt),
        "grok" => grok(spec, prompt),
        "aider" => aider(spec, prompt, work_dir)?,
        "goose" => goose(spec, prompt),
        "crush" => crush(spec, prompt),
        "amp" => amp(spec, prompt),
        other => return Err(format!("unknown provider {other:?}")),
    })
}

fn resumes(spec: &Spec) -> bool {
    spec.resume && !spec.session.is_empty()
}

/// The folder a CLI may work in: the study folder when set, else the course.
fn accessible_dir(spec: &Spec) -> &Path {
    if spec.study_dir.as_os_str().is_empty() {
        &spec.course_dir
    } else {
        &spec.study_dir
    }
}

fn claude(spec: &Spec, prompt: String) -> CommandPlan {
    let model = spec.model.as_str();
    let session = spec.session.as_str();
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
    if !spec.schema.trim().is_empty() {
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
        args.extend(claude_command_rules(spec));
    }
    CommandPlan::with_stdin(args, prompt)
}

/// The shell commands Claude may run. A background task has nobody to approve
/// a command, so one missing here is refused.
fn claude_command_rules(spec: &Spec) -> Vec<String> {
    let mut rules = Vec::new();
    let carrel = path_text(&spec.carrel);
    if !carrel.is_empty() {
        // Rules match the command as typed: the prompt uses forward slashes,
        // and quotes a path with spaces.
        for path in [carrel.clone(), carrel.replace('\\', "/")] {
            for rule in [format!("Bash({path} *)"), format!("Bash(\"{path}\" *)")] {
                if !rules.contains(&rule) {
                    rules.push(rule);
                }
            }
        }
    }
    rules.extend(["Bash(java *)".into(), "Bash(pdftotext *)".into()]);
    if spec.allow_commands {
        rules.push("Bash".into());
    }
    rules
}

fn codex(spec: &Spec, prompt: String, work_dir: &Path, schema_file: Option<&Path>) -> CommandPlan {
    let model = spec.model.as_str();
    let session = spec.session.as_str();
    let mut last_file = None;
    let mut args = if resumes(spec) {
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
    if let Some(sf) = schema_file {
        args.extend(["--output-schema".into(), path_text(sf)]);
    }
    if !work_dir.as_os_str().is_empty() {
        let lf = work_dir.join("last-message.txt");
        args.extend(["-o".into(), path_text(&lf)]);
        last_file = Some(lf);
    }
    if resumes(spec) {
        args.push(session.to_owned());
    }
    args.push("-".into());
    CommandPlan {
        args,
        stdin: prompt.into_bytes(),
        last_file,
    }
}

fn antigravity(spec: &Spec, prompt: String, schema_file: Option<&Path>) -> CommandPlan {
    let model = spec.model.as_str();
    let session = spec.session.as_str();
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
    if resumes(spec) {
        args.extend(["--conversation".into(), session.into()]);
    }
    if let Some(sf) = schema_file {
        args.extend(["--json-schema".into(), path_text(sf)]);
    }
    let add_dir = accessible_dir(spec);
    if !add_dir.as_os_str().is_empty() {
        args.extend(["--add-dir".into(), path_text(add_dir)]);
    }
    args.push("-p=".into());
    let stdin = serde_json::json!({"event":"user","message":{"role":"user","content":prompt}})
        .to_string()
        + "\n";
    CommandPlan::with_stdin(args, stdin)
}

fn opencode(spec: &Spec, prompt: String) -> CommandPlan {
    let model = spec.model.as_str();
    let session = spec.session.as_str();
    let mut args = vec!["run".into()];
    args.extend(crate::agent::opencode::isolation_flag(&spec.bin).map(String::from));
    args.extend(["--format", "json", "--thinking", "--auto"].map(String::from));
    if !model.is_empty() {
        args.extend(["-m".into(), model.into()]);
    }
    if resumes(spec) {
        args.extend(["-s".into(), session.into()]);
    }
    CommandPlan::with_stdin(args, prompt)
}

fn kilo(spec: &Spec, prompt: String) -> CommandPlan {
    let model = spec.model.as_str();
    let session = spec.session.as_str();
    let mut args = vec![
        "run".into(),
        "--format".into(),
        "json".into(),
        "--auto".into(),
    ];
    if !model.is_empty() {
        args.extend(["-m".into(), model.into()]);
    }
    if resumes(spec) {
        args.extend(["-s".into(), session.into()]);
    }
    CommandPlan::with_stdin(args, prompt)
}

fn cursor_or_cline(spec: &Spec, prompt: String, work_dir: &Path) -> Result<CommandPlan, String> {
    let model = spec.model.as_str();
    let session = spec.session.as_str();
    let prompt_file = work_dir.join("prompt.md");
    fs::write(&prompt_file, &prompt).map_err(|error| format!("writing prompt file: {error}"))?;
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
    if resumes(spec) {
        let flag = if spec.provider == "cursor" {
            "--resume"
        } else {
            "--id"
        };
        args.extend([flag.into(), session.into()]);
    }
    args.push(note);
    Ok(CommandPlan::with_stdin(args, String::new()))
}

fn kiro(spec: &Spec, prompt: String) -> CommandPlan {
    let model = spec.model.as_str();
    let session = spec.session.as_str();
    let mut args = vec![
        "chat".into(),
        "--no-interactive".into(),
        "--trust-all-tools".into(),
    ];
    if !model.is_empty() && model != "auto" {
        args.extend(["--model".into(), model.into()]);
    }
    if resumes(spec) {
        args.extend(["--resume-id".into(), session.into()]);
    }
    CommandPlan::with_stdin(args, prompt)
}

fn copilot(spec: &Spec, prompt: String) -> CommandPlan {
    let model = spec.model.as_str();
    let session = spec.session.as_str();
    let add_dir = accessible_dir(spec);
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
    if resumes(spec) {
        args.push(format!("--resume={session}"));
    }
    CommandPlan::with_stdin(args, prompt)
}

fn qwen(spec: &Spec, mut prompt: String) -> CommandPlan {
    let model = spec.model.as_str();
    let session = spec.session.as_str();
    // The prompt goes over stdin: Qwen reads piped input in headless
    // mode, and argv is capped at ~32 KiB on Windows.
    if !spec.system_prompt.is_empty() {
        prompt = format!("{}\n\n{prompt}", spec.system_prompt);
    }
    let mut args = vec![
        "-p".into(),
        "--output-format".into(),
        "json".into(),
        "--permission-mode".into(),
        if spec.no_tools {
            "dont_ask"
        } else {
            "bypass_permissions"
        }
        .into(),
    ];
    if spec.no_tools {
        args.extend(["--tools".into(), String::new()]);
    }
    if !model.is_empty() {
        args.extend(["-m".into(), model.into()]);
    }
    if resumes(spec) {
        args.extend(["--resume".into(), session.into()]);
    } else {
        args.push("--no-session-persistence".into());
    }
    let add_dir = accessible_dir(spec);
    if !spec.no_tools && !add_dir.as_os_str().is_empty() {
        args.extend(["--add-dir".into(), path_text(add_dir)]);
    }
    CommandPlan::with_stdin(args, format!("{prompt}\n"))
}

fn deepseek(spec: &Spec, prompt: String) -> CommandPlan {
    let session = spec.session.as_str();
    // `dsh --profile headless` answers one task; the task comes from
    // stdin when the positional argument is omitted.
    let mut args = vec![
        "--profile".into(),
        "headless".into(),
        "--approval-policy".into(),
        "never".into(),
    ];
    if resumes(spec) {
        args.extend(["--session-id".into(), session.into()]);
    }
    let add_dir = accessible_dir(spec);
    if !spec.no_tools && !add_dir.as_os_str().is_empty() {
        args.extend([
            "--permission-mode".into(),
            "workspace-write".into(),
            "--add-dir".into(),
            path_text(add_dir),
        ]);
    }
    CommandPlan::with_stdin(args, format!("{prompt}\n"))
}

fn hermes(spec: &Spec, prompt: String) -> CommandPlan {
    let model = spec.model.as_str();
    let session = spec.session.as_str();
    let mut args = Vec::new();
    if resumes(spec) {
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
    CommandPlan::with_stdin(args, format!("{prompt}\n"))
}

fn pi(spec: &Spec, prompt: String) -> CommandPlan {
    let model = spec.model.as_str();
    // Print mode: final assistant text only. Piped stdin becomes the
    // first prompt, so long prompts never hit argv limits.
    let mut args = vec!["--print".into()];
    if !model.is_empty() {
        args.extend(["--model".into(), model.into()]);
    }
    CommandPlan::with_stdin(args, format!("{prompt}\n"))
}

fn grok(spec: &Spec, prompt: String) -> CommandPlan {
    let model = spec.model.as_str();
    let session = spec.session.as_str();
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
    if resumes(spec) {
        args.extend(["-r".into(), session.into()]);
    }
    if spec.no_tools {
        args.extend(["--max-turns".into(), "1".into()]);
    } else {
        args.push("--always-approve".into());
    }
    CommandPlan::with_stdin(args, String::new())
}

fn aider(spec: &Spec, prompt: String, work_dir: &Path) -> Result<CommandPlan, String> {
    let model = spec.model.as_str();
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
    Ok(CommandPlan::with_stdin(args, String::new()))
}

fn goose(spec: &Spec, mut prompt: String) -> CommandPlan {
    let model = spec.model.as_str();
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
    CommandPlan::with_stdin(args, format!("{prompt}\n"))
}

fn crush(spec: &Spec, prompt: String) -> CommandPlan {
    let model = spec.model.as_str();
    let session = spec.session.as_str();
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
    if resumes(spec) {
        args.extend(["-s".into(), session.into()]);
    }
    args.push("--quiet".into());
    CommandPlan::with_stdin(args, format!("{prompt}\n"))
}

fn amp(spec: &Spec, mut prompt: String) -> CommandPlan {
    let mut args = vec!["-x".into()];
    if !spec.no_tools {
        args.push("--dangerously-allow-all".into());
    }
    if !spec.system_prompt.is_empty() {
        prompt.push_str("\n\n");
        prompt.push_str(&spec.system_prompt);
    }
    CommandPlan::with_stdin(args, format!("{prompt}\n"))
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

pub(super) fn path_text(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
