//! Shared subprocess execution, window suppression and PATH discovery.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
#[cfg(not(windows))]
use std::time::{Duration, Instant};

/// Cooperative cancellation token shared between job cancellation and child watchdogs.
#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Place a child subprocess into its own process group on Unix so cancelling
/// or timing out can tear down the entire subtree cleanly (no `unsafe`/`libc`).
pub fn configure_process_group(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(not(unix))]
    let _ = command;
}

/// Terminate a subprocess and its children. On Unix, sends `SIGTERM` to the
/// process group, waits up to 300 ms for exit, then escalates to `SIGKILL`.
pub fn kill_process_group(pid: u32) {
    #[cfg(windows)]
    {
        let mut k = Command::new("taskkill");
        k.args(["/T", "/F", "/PID", &pid.to_string()]);
        hide_window(&mut k);
        let _ = k.output();
    }
    #[cfg(not(windows))]
    {
        let pgid = format!("-{pid}");
        let _ = Command::new("kill")
            .args(["-TERM", &pgid])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let deadline = Instant::now() + Duration::from_millis(300);
        while Instant::now() < deadline {
            let alive = Command::new("kill")
                .args(["-0", &pgid])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            if !alive {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = Command::new("kill")
            .args(["-KILL", &pgid])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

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
        let stdin_pipe = child.stdin.take();
        let (output_res, write_res) = std::thread::scope(|scope| {
            let writer = spec
                .stdin
                .as_deref()
                .zip(stdin_pipe)
                .map(|(bytes, mut stdin)| {
                    scope.spawn(move || {
                        let res = stdin.write_all(bytes);
                        drop(stdin);
                        res
                    })
                });
            let output_res = child.wait_with_output();
            let write_res = writer.map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|_| Err(io::Error::other("stdin writer thread panicked")))
            });
            (output_res, write_res)
        });
        let output = output_res?;
        if let Some(Err(err)) = write_res
            && !(err.kind() == io::ErrorKind::BrokenPipe && !output.status.success())
        {
            return Err(err);
        }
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

/// Close the console window that Windows opened only for this process, which is
/// what a double-click on `carrel.exe` does. A console shared with a shell is
/// kept, so a launch from a terminal still prints its log. No-op elsewhere.
pub fn close_own_console() {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetConsoleProcessList(ids: *mut u32, capacity: u32) -> u32;
            fn FreeConsole() -> i32;
            fn SetStdHandle(which: u32, handle: *mut c_void) -> i32;
        }
        // STD_INPUT_HANDLE, STD_OUTPUT_HANDLE and STD_ERROR_HANDLE: -10 to -12.
        const STD_HANDLES: [u32; 3] = [u32::MAX - 9, u32::MAX - 10, u32::MAX - 11];
        let mut ids = [0u32; 2];
        // SAFETY: the buffer is a live local of the stated length; the other
        // calls only change this process's console and standard handles.
        unsafe {
            if GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) != 1 || FreeConsole() == 0
            {
                return;
            }
            // The old handles are dead. Rust discards output to a null handle,
            // as it does in a program that never had a console.
            for which in STD_HANDLES {
                SetStdHandle(which, std::ptr::null_mut());
            }
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_runner_echoes_large_stdin_without_deadlock() {
        let payload = vec![b'A'; 192 * 1024];
        #[cfg(windows)]
        let mut spec = CommandSpec::new(
            "powershell",
            [
                "-NoProfile".to_owned(),
                "-NonInteractive".to_owned(),
                "-Command".to_owned(),
                "[Console]::OpenStandardInput().CopyTo([Console]::OpenStandardOutput())".to_owned(),
            ],
        );
        #[cfg(not(windows))]
        let mut spec = CommandSpec::new("cat", Vec::<String>::new());
        spec.stdin = Some(payload.clone());

        let out = SystemCommandRunner.run(&spec).unwrap();
        assert!(
            out.success,
            "stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(out.stdout, payload);
    }

    #[test]
    fn system_runner_returns_child_stderr_when_early_exit_breaks_stdin_pipe() {
        let payload = vec![b'Z'; 256 * 1024];
        #[cfg(windows)]
        let mut spec = CommandSpec::new(
            "cmd",
            [
                "/C".to_owned(),
                "echo early-pipe-failure 1>&2 & exit /B 7".to_owned(),
            ],
        );
        #[cfg(not(windows))]
        let mut spec = CommandSpec::new(
            "sh",
            [
                "-c".to_owned(),
                "echo early-pipe-failure >&2; exit 7".to_owned(),
            ],
        );
        spec.stdin = Some(payload);

        let out = SystemCommandRunner.run(&spec).unwrap();
        assert!(!out.success);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("early-pipe-failure"),
            "got stderr: {stderr}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn cancel_token_and_process_group_kill_terminates_subtree() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "sleep 30 & echo $!; wait"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        configure_process_group(&mut cmd);
        let mut child = cmd.spawn().unwrap();
        let pid = child.id();
        let tok = CancelToken::new();
        assert!(!tok.is_cancelled());
        tok.cancel();
        assert!(tok.is_cancelled());
        let start = Instant::now();
        kill_process_group(pid);
        let _ = child.wait();
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "process group kill took too long"
        );
    }
}
