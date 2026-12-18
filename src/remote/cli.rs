//! Real Tailscale CLI discovery and JSON probes.
//!
//! The command runner is injectable: tests hand it canned JSON, so no test
//! ever starts a binary. Production uses a bounded (4s) `std::process` call.

use super::{TailscaleProbe, TailscaleStatus, parse_tailscale_status};
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tracing::warn;

const CLI_TIMEOUT: Duration = Duration::from_secs(4);

/// One CLI invocation: binary, arguments, stdout JSON or an error message.
pub type CliRunner = Arc<dyn Fn(&Path, &[&str]) -> Result<Vec<u8>, String> + Send + Sync>;

/// Go's `tailscaleBinary`: env override, PATH, then the default install place.
pub fn find_tailscale_binary() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("CARREL_TAILSCALE")
        && !path.is_empty()
    {
        return Some(PathBuf::from(path));
    }
    let executable = if cfg!(windows) {
        "tailscale.exe"
    } else {
        "tailscale"
    };
    if let Some(candidate) = crate::procutil::find_in_path(&[executable]) {
        return Some(candidate);
    }
    #[cfg(windows)]
    if let Some(program_files) = std::env::var_os("ProgramFiles") {
        let candidate = PathBuf::from(program_files)
            .join("Tailscale")
            .join("tailscale.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    #[cfg(target_os = "macos")]
    {
        let candidate = PathBuf::from("/Applications/Tailscale.app/Contents/MacOS/Tailscale");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Run a CLI with Go's 4s timeout, killing a child that never exits.
pub fn run_cli(binary: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut command = std::process::Command::new(binary);
    command
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    crate::procutil::hide_window(&mut command);
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    let Some(stdout) = child.stdout.take() else {
        return Err("tailscale produced no stdout".to_owned());
    };
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.take(1024 * 1024).read_to_end(&mut bytes);
        bytes
    });
    let deadline = Instant::now() + CLI_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "tailscale {} timed out",
                    args.first().copied().unwrap_or("command")
                ));
            }
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(reader.join().unwrap_or_default())
}

#[derive(Clone)]
pub struct CliTailscaleProbe {
    binary: Option<PathBuf>,
    dynamic: bool,
    runner: CliRunner,
}

impl std::fmt::Debug for CliTailscaleProbe {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CliTailscaleProbe")
            .field("binary", &self.binary)
            .finish_non_exhaustive()
    }
}

impl Default for CliTailscaleProbe {
    fn default() -> Self {
        Self::new()
    }
}

impl CliTailscaleProbe {
    /// Production constructor, exposed for Wave E to install on `RemoteState`.
    #[allow(dead_code)]
    pub fn new() -> Self {
        Self {
            binary: find_tailscale_binary(),
            dynamic: true,
            runner: Arc::new(run_cli),
        }
    }

    /// Offline constructor: inject the binary path and command results.
    pub fn with_runner(binary: Option<PathBuf>, runner: CliRunner) -> Self {
        Self {
            binary,
            dynamic: false,
            runner,
        }
    }
}

impl TailscaleProbe for CliTailscaleProbe {
    fn detect(&self, port: u16) -> TailscaleStatus {
        let base = TailscaleStatus {
            command: Some(format!("tailscale serve --bg http://127.0.0.1:{port}")),
            ..Default::default()
        };
        let discovered = if self.binary.is_none() && self.dynamic {
            find_tailscale_binary()
        } else {
            None
        };
        let Some(binary) = self.binary.as_deref().or(discovered.as_deref()) else {
            return base;
        };
        let status = match (self.runner)(binary, &["status", "--json"]) {
            Ok(bytes) => bytes,
            Err(error) => {
                warn!(%error, "tailscale status failed");
                return base;
            }
        };
        let first = parse_tailscale_status(&status, b"{}", port);
        let serve = if first.running && !first.dns_name.as_deref().unwrap_or_default().is_empty() {
            match (self.runner)(binary, &["serve", "status", "--json"]) {
                Ok(bytes) => bytes,
                Err(error) => {
                    warn!(%error, "tailscale serve status failed");
                    Vec::new()
                }
            }
        } else {
            Vec::new()
        };
        parse_tailscale_status(&status, &serve, port)
    }
}
