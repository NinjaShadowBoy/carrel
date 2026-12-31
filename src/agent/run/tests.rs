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
    // No installed CLI to ask: neither generation's flag may be guessed.
    assert!(!opencode.contains(&"--pure".to_owned()));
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
    assert!(no_tools("qwen").args.contains(&"dont_ask".to_owned()));
    assert!(no_tools("qwen").args.contains(&"--tools".to_owned()));
    assert!(!no_tools("qwen").args.contains(&"--add-dir".to_owned()));
    assert!(
        !no_tools("qwen")
            .args
            .contains(&"--approval-mode".to_owned())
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

#[test]
fn humanizes_all_common_provider_errors_actionably() {
    // 1. Missing Node.js runtime (kilo, crush, cline).
    for id in ["kilo", "crush", "cline"] {
        let msg = super::humanize_provider_error(
            id,
            &format!(
                "{id} exited (exit status: 127): env: 'node': No such file or directory env: use -[v]S to pass options in shebang lines"
            ),
        );
        assert!(msg.contains("Node.js"), "{id}: {msg}");
        assert!(!msg.contains("shebang"), "{id}: {msg}");
        assert!(!msg.contains("exit status: 127"), "{id}: {msg}");
        // Idempotent.
        assert_eq!(super::humanize_provider_error(id, &msg), msg);
    }

    // 2. Removed/unknown CLI flag (qwen).
    let qwen_flag = super::humanize_provider_error(
        "qwen",
        "qwen ended without output: error: unknown option '--approval-mode'",
    );
    assert!(qwen_flag.contains("--approval-mode"), "{qwen_flag}");
    assert!(qwen_flag.contains("Update Qwen Code"), "{qwen_flag}");

    // 3. Not logged in (kiro) — actionable + preserves FailKind::Auth.
    let kiro_auth = super::humanize_provider_error(
        "kiro",
        "kiro exited (exit status: 1): Not logged in. Set the KIRO_API_KEY environment variable or run `kiro-cli login` first.",
    );
    assert!(kiro_auth.contains("Sign in"), "{kiro_auth}");
    assert!(kiro_auth.contains("kiro-cli login"), "{kiro_auth}");
    assert_eq!(
        crate::agent::fallback::classify(Some(&kiro_auth)),
        crate::agent::fallback::FailKind::Auth
    );

    // 4. Malformed request / wrong model (kiro) — strips sandbox & JSON blob.
    let kiro_req = super::humanize_provider_error(
        "kiro",
        "kiro exited (exit status: 1): [sandbox] Sandbox is off; network policy is not enforced by the local sandbox. Error: Improperly formed request. (Request ID: 614cc1f2-a5b6-43c1-a8a0-21390b39e71b) (code -32000): {\"errorType\":\"GenericValidationError\",\"retryErrorType\":\"CLIENT_ERROR\",\"requestId\":\"614cc1f2-a5b6-43c1-a8a0-21390b39e71b\"}",
    );
    assert!(kiro_req.contains("rejected the request"), "{kiro_req}");
    assert!(!kiro_req.contains("[sandbox]"), "{kiro_req}");
    assert!(!kiro_req.contains("GenericValidationError"), "{kiro_req}");

    // 5. Disabled model (qwen JSON errors array).
    let qwen_model = super::humanize_provider_error("qwen", "Model 'qmodel_latest' is disabled.");
    assert!(qwen_model.contains("qmodel_latest"), "{qwen_model}");
    assert!(qwen_model.contains("Settings"), "{qwen_model}");

    // 6. Rate limits keep FailKind::Limit and preserve workspace limit distinction.
    let limit = super::humanize_provider_error("opencode", "Error 429: Free usage limit");
    assert!(
        crate::agent::fallback::is_free_model_limit(&limit),
        "{limit}"
    );
    let ws_limit = super::humanize_provider_error("opencode", "workspace usage limit reached");
    assert!(
        !crate::agent::fallback::is_free_model_limit(&ws_limit),
        "{ws_limit}"
    );
    assert_eq!(
        crate::agent::fallback::classify(Some(&ws_limit)),
        crate::agent::fallback::FailKind::Limit
    );

    // 7. OpenCode server error preserves failover trigger keyword.
    let oc = super::humanize_provider_error("opencode", "Unexpected server error.");
    assert!(
        oc.to_lowercase().contains("unexpected server error"),
        "{oc}"
    );
}

#[test]
fn uses_env_node_detects_shebang_scripts_only() {
    let dir = tempfile::tempdir().unwrap();
    let env_node = dir.path().join("env-node");
    fs::write(&env_node, "#!/usr/bin/env node\nconsole.log(1)\n").unwrap();
    assert!(crate::agent::detect::uses_env_node(&env_node));

    let env_s_node = dir.path().join("env-s-node");
    fs::write(&env_s_node, "#!/usr/bin/env -S node --experimental\n").unwrap();
    assert!(crate::agent::detect::uses_env_node(&env_s_node));

    let sh = dir.path().join("sh-script");
    fs::write(&sh, "#!/bin/sh\necho hi\n").unwrap();
    assert!(!crate::agent::detect::uses_env_node(&sh));

    let elf = dir.path().join("bin");
    fs::write(&elf, b"\x7fELF\x02\x01\x01\x00").unwrap();
    assert!(!crate::agent::detect::uses_env_node(&elf));
}

#[test]
fn claude_may_run_carrel_and_other_commands_only_when_allowed() {
    let tmp = tempfile::tempdir().unwrap();
    let mut spec = spec("claude");
    spec.carrel = PathBuf::from("/opt/my apps/carrel");
    let has = |spec: &Spec, rule: &str| {
        let args = command_line(spec, tmp.path()).unwrap().args;
        args.iter().any(|arg| arg == rule)
    };
    assert!(has(&spec, "Bash(/opt/my apps/carrel *)"));
    assert!(has(&spec, "Bash(\"/opt/my apps/carrel\" *)"));
    assert!(!has(&spec, "Bash"));
    spec.allow_commands = true;
    assert!(has(&spec, "Bash"));
    spec.no_tools = true;
    assert!(!has(&spec, "Bash"));
    assert!(!has(&spec, "Bash(/opt/my apps/carrel *)"));
}
