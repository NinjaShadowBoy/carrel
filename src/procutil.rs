//! Shared subprocess execution, window suppression and PATH discovery.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub stdin: Option<Vec<u8>>,
    pub cwd: Option<PathBuf>,
}

impl CommandSpec {
    pub fn new(program: impl Into<String>, args: impl IntoIterator<Item = String>) -> Self {
        Self {
            program: program.into(),
            args: args.into_iter().collect(),
            stdin: None,
            cwd: None,
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CommandOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub success: bool,
}

pub trait CommandRunner: Send + Sync {
    fn run(&self, spec: &CommandSpec) -> io::Result<CommandOutput>;
}

/// Real helper runner; suppresses Windows console popups unconditionally.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemCommandRunner;

impl CommandRunner for SystemCommandRunner {
    fn run(&self, spec: &CommandSpec) -> io::Result<CommandOutput> {
        let mut cmd = Command::new(&spec.program);
        cmd.args(&spec.args)
            .stdin(if spec.stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(dir) = &spec.cwd {
            cmd.current_dir(dir);
        }
        hide_window(&mut cmd);
        let mut child = cmd.spawn()?;
        if let Some(bytes) = &spec.stdin
            && let Some(mut stdin) = child.stdin.take()
        {
            stdin.write_all(bytes)?;
        }
        let output = child.wait_with_output()?;
        Ok(CommandOutput {
            stdout: output.stdout,
            stderr: output.stderr,
            success: output.status.success(),
        })
    }
}

/// CREATE_NO_WINDOW on Windows (ConPTY reports a dummy console); no-op elsewhere.
pub fn hide_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    let _ = command;
}

/// Search `PATH` for the first existing file matching any candidate name in `names`.
pub fn find_in_path(names: &[&str]) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Probe `base` for `name`, preferring `.exe` on Windows and caching the first `.cmd`/`.bat` shim.
pub fn check_executable(base: &Path, name: &str, shim: &mut Option<PathBuf>) -> Option<PathBuf> {
    if cfg!(windows) {
        let exe = base.join(format!("{name}.exe"));
        if exe.is_file() {
            return Some(exe);
        }
        if shim.is_none() {
            for ext in ["cmd", "bat"] {
                let candidate = base.join(format!("{name}.{ext}"));
                if candidate.is_file() {
                    *shim = Some(candidate);
                    break;
                }
            }
        }
        None
    } else {
        let candidate = base.join(name);
        candidate.is_file().then_some(candidate)
    }
}

/// Build an outbound HTTP agent with explicit connect and global timeouts.
pub fn http_agent(timeout_secs: u64) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(std::time::Duration::from_secs(10)))
        .timeout_global(Some(std::time::Duration::from_secs(timeout_secs.max(5))))
        .build();
    ureq::Agent::new_with_config(config)
}

/// Perform an outbound HTTP GET with explicit timeouts and bounded retries with
/// backoff on transient network or 5xx errors (never retrying 4xx).
pub fn http_get_retry(
    url: &str,
    accept: Option<&str>,
    timeout_secs: u64,
) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    let agent = http_agent(timeout_secs);
    let backoffs_ms = [250_u64, 750_u64];
    let mut attempt = 0usize;
    loop {
        let mut req = agent.get(url).header("User-Agent", "carrel");
        if let Some(a) = accept {
            req = req.header("Accept", a);
        }
        match req.call() {
            Ok(resp) => return Ok(resp),
            Err(err) => {
                let retryable = match &err {
                    ureq::Error::StatusCode(code) => *code >= 500 || *code == 429,
                    ureq::Error::Timeout(_)
                    | ureq::Error::Io(_)
                    | ureq::Error::HostNotFound
                    | ureq::Error::ConnectionFailed => true,
                    _ => false,
                };
                if retryable && attempt < backoffs_ms.len() {
                    std::thread::sleep(std::time::Duration::from_millis(backoffs_ms[attempt]));
                    attempt += 1;
                    continue;
                }
                return Err(err);
            }
        }
    }
}
