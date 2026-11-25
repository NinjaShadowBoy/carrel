//! Tailscale setup/funnel with injectable browser, log and CLI seams.
//!
//! The state flow mirrors Go's `SetupTailscale`/`SetupFunnel`: detect first,
//! install only when the CLI is missing, sign in, then run `serve`/`funnel`
//! until the JSON status confirms the address (opening a consent URL once).

use super::{
    CliRunner, CliTailscaleProbe, FUNNEL_PORT, TailscaleProbe, TailscaleStatus,
    cli::{find_tailscale_binary, run_cli},
};
use std::{
    path::PathBuf,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

/// Browser and progress hooks, supplied by a job in Go and by tests here.
pub struct SetupHooks {
    pub log: Arc<dyn Fn(&str) + Send + Sync>,
    #[allow(clippy::type_complexity)] // the browser seam is intentionally one boxed closure
    pub open_url: Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>,
}

impl Default for SetupHooks {
    fn default() -> Self {
        Self {
            log: Arc::new(|_| {}),
            open_url: Arc::new(|_| Ok(())),
        }
    }
}

impl std::fmt::Debug for SetupHooks {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("SetupHooks").finish_non_exhaustive()
    }
}

/// What the setup job reports to the caller.
#[derive(Clone, Debug, Default)]
pub struct SetupOutcome {
    pub summary: String,
}

/// Setup seam installed on `RemoteState`; the default is the offline stub.
pub trait TailscaleSetup: Send + Sync + std::fmt::Debug {
    /// Lets the route keep the historical stub job shape without downgrading
    /// a real setup result to a stub.
    fn is_stub(&self) -> bool {
        false
    }
    fn setup(&self, port: u16) -> Result<SetupOutcome, String>;
    fn funnel(&self, port: u16, on: bool) -> Result<SetupOutcome, String>;
}

#[derive(Debug, Default)]
pub struct StubTailscaleSetup;

impl TailscaleSetup for StubTailscaleSetup {
    fn is_stub(&self) -> bool {
        true
    }

    fn setup(&self, _port: u16) -> Result<SetupOutcome, String> {
        Ok(SetupOutcome {
            summary: "Tailscale is stubbed in the Rust port; no CLI runs".to_owned(),
        })
    }

    fn funnel(&self, _port: u16, _on: bool) -> Result<SetupOutcome, String> {
        Ok(SetupOutcome {
            summary: "Funnel is stubbed in the Rust port; no CLI runs".to_owned(),
        })
    }
}

type WindowsInstaller = Arc<dyn Fn(&dyn Fn(&str)) -> Result<(), String> + Send + Sync>;
type BinaryFinder = Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>;

pub struct CliTailscaleSetup {
    binary: Option<PathBuf>,
    runner: CliRunner,
    probe: Arc<dyn TailscaleProbe>,
    hooks: SetupHooks,
    wait: Duration,
    retry: Duration,
    windows_installer: Option<WindowsInstaller>,
    binary_finder: BinaryFinder,
}

impl std::fmt::Debug for CliTailscaleSetup {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CliTailscaleSetup")
            .field("binary", &self.binary)
            .field("wait", &self.wait)
            .finish_non_exhaustive()
    }
}

impl CliTailscaleSetup {
    /// Production constructor for Wave E to install on `RemoteState`.
    #[allow(dead_code)] // wired by the entry point, not by the test harness
    pub fn new(hooks: SetupHooks) -> Self {
        let binary = find_tailscale_binary();
        let runner: CliRunner = Arc::new(run_cli);
        let mut setup = Self::with_runner(
            binary.clone(),
            runner.clone(),
            Arc::new(CliTailscaleProbe::with_runner(binary, runner)),
            hooks,
        );
        #[cfg(windows)]
        {
            setup.windows_installer = Some(Arc::new(download_and_run_windows_installer));
        }
        setup
    }

    /// Offline constructor: every CLI result, detection and browser click is injected.
    pub fn with_runner(
        binary: Option<PathBuf>,
        runner: CliRunner,
        probe: Arc<dyn TailscaleProbe>,
        hooks: SetupHooks,
    ) -> Self {
        Self {
            binary,
            runner,
            probe,
            hooks,
            wait: Duration::from_secs(600),
            retry: Duration::from_secs(5),
            windows_installer: None,
            binary_finder: Arc::new(find_tailscale_binary),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_windows_installer(
        mut self,
        installer: WindowsInstaller,
        finder: BinaryFinder,
    ) -> Self {
        self.windows_installer = Some(installer);
        self.binary_finder = finder;
        self
    }

    /// Shorten the human-wait/retry loops in deterministic tests.
    #[allow(dead_code)] // Wave E wires the Tailscale setup into main.
    pub fn with_timings(mut self, wait: Duration, retry: Duration) -> Self {
        self.wait = wait;
        self.retry = retry;
        self
    }

    fn detect(&self, port: u16) -> TailscaleStatus {
        self.probe.detect(port)
    }

    fn wait_until_installed(&self) -> Result<PathBuf, String> {
        let deadline = Instant::now() + self.wait;
        let poll = self.retry.min(Duration::from_secs(2));
        loop {
            if let Some(found) = (self.binary_finder)() {
                return Ok(found);
            }
            if Instant::now() >= deadline {
                return Err("Tailscale is not installed yet".to_owned());
            }
            thread::sleep(poll);
        }
    }

    fn ensure_binary(&self) -> Result<PathBuf, String> {
        if let Some(binary) = &self.binary {
            return Ok(binary.clone());
        }
        if let Some(installer) = &self.windows_installer {
            installer(&|message| (self.hooks.log)(message))?;
            return self.wait_until_installed();
        }
        // shortcut: no downloader or Authenticode check; open the vendor page
        // and wait for the learner to install the CLI (upgrade with an HTTP client).
        let (message, url) = if cfg!(windows) {
            (
                "Downloading Tailscale: accept the Windows prompt and finish the installer",
                "https://pkgs.tailscale.com/stable/tailscale-setup-latest.exe",
            )
        } else if cfg!(target_os = "macos") {
            (
                "Install Tailscale from the page that opened, then open it once",
                "https://tailscale.com/download/mac",
            )
        } else {
            (
                "Install Tailscale with: curl -fsSL https://tailscale.com/install.sh | sh ; then run: sudo tailscale set --operator=$USER",
                "https://tailscale.com/download/linux",
            )
        };
        (self.hooks.log)(message);
        (self.hooks.open_url)(url)?;
        let deadline = Instant::now() + self.wait;
        while Instant::now() < deadline {
            if let Some(binary) = find_tailscale_binary() {
                return Ok(binary);
            }
            thread::sleep(self.retry);
        }
        Err("Tailscale is still not installed".to_owned())
    }

    /// Open a Tailscale consent URL once; never anything else.
    fn open_consent(&self, output: &[u8], message: &str) -> bool {
        let text = String::from_utf8_lossy(output);
        for token in text.split_whitespace() {
            let url = token.trim_matches(|ch| matches!(ch, '"' | '\'' | '<' | '>'));
            let Some(host) = url
                .strip_prefix("https://")
                .map(|rest| rest.split('/').next().unwrap_or(""))
                .map(|authority| authority.split(':').next().unwrap_or(""))
            else {
                continue;
            };
            let host = host.to_ascii_lowercase();
            if host == "tailscale.com" || host.ends_with(".tailscale.com") {
                (self.hooks.log)(message);
                let _ = (self.hooks.open_url)(url);
                return true;
            }
        }
        false
    }

    fn tailscale_up(&self, binary: &std::path::Path, port: u16) -> Result<(), String> {
        if self.detect(port).running {
            (self.hooks.log)("Tailscale is connected");
            return Ok(());
        }
        (self.hooks.log)("Signing in to Tailscale");
        let output = (self.runner)(binary, &["up"])?;
        self.open_consent(
            &output,
            "Sign in to Tailscale in the browser window that opened (create a free account if you have none)",
        );
        let deadline = Instant::now() + self.wait;
        loop {
            if self.detect(port).running {
                (self.hooks.log)("Tailscale is connected");
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err("Tailscale sign-in did not finish in time; try again".to_owned());
            }
            thread::sleep(self.retry.min(Duration::from_secs(1)));
        }
    }

    fn run_with_consent<Ready, Message>(
        &self,
        binary: &std::path::Path,
        port: u16,
        args: &[&str],
        ready: Ready,
        consent_message: &str,
        ready_message: Message,
    ) -> Result<TailscaleStatus, String>
    where
        Ready: Fn(&TailscaleStatus) -> bool,
        Message: Fn(&TailscaleStatus) -> String,
    {
        let name = args.first().copied().unwrap_or("tailscale");
        let deadline = Instant::now() + self.wait;
        loop {
            let output = (self.runner)(binary, args)?;
            let opened = self.open_consent(&output, consent_message);
            let status = self.detect(port);
            if ready(&status) {
                (self.hooks.log)(&ready_message(&status));
                return Ok(status);
            }
            if Instant::now() >= deadline {
                return Err(format!("{name} did not finish: {}", tail(&output)));
            }
            if !opened {
                return Err(format!(
                    "{name} ran, but the address does not lead to Carrel: {}",
                    tail(&output)
                ));
            }
            thread::sleep(self.retry);
        }
    }

    fn stop_funnel(&self, port: u16) -> Result<SetupOutcome, String> {
        let Some(binary) = self.binary.clone() else {
            return Err("Tailscale is not installed".to_owned());
        };
        let https = format!("--https={FUNNEL_PORT}");
        (self.runner)(&binary, &["funnel", &https, "off"])?;
        if self.detect(port).funnel {
            return Err("the guest address is still open".to_owned());
        }
        Ok(SetupOutcome {
            summary: "Guest address closed".to_owned(),
        })
    }
}

impl TailscaleSetup for CliTailscaleSetup {
    fn setup(&self, port: u16) -> Result<SetupOutcome, String> {
        let current = self.detect(port);
        if current.serving {
            (self.hooks.log)("Tailscale HTTPS is already on");
            return Ok(SetupOutcome {
                summary: format!("Tailscale HTTPS is on: {}", current.url.unwrap_or_default()),
            });
        }
        let binary = self.ensure_binary()?;
        self.tailscale_up(&binary, port)?;
        let target = format!("http://127.0.0.1:{port}");
        let status = self.run_with_consent(
            &binary,
            port,
            &["serve", "--bg", &target],
            |status| status.serving,
            "Allow HTTPS for your tailnet in the browser window that opened",
            |status| {
                format!(
                    "HTTPS address ready: {}",
                    status.url.clone().unwrap_or_default()
                )
            },
        )?;
        Ok(SetupOutcome {
            summary: format!("Tailscale HTTPS is on: {}", status.url.unwrap_or_default()),
        })
    }

    fn funnel(&self, port: u16, on: bool) -> Result<SetupOutcome, String> {
        if !on {
            return self.stop_funnel(port);
        }
        self.setup(port)?;
        let current = self.detect(port);
        if current.funnel {
            let url = current.funnel_url.unwrap_or_default();
            (self.hooks.log)(&format!("The guest address is already on: {url}"));
            return Ok(SetupOutcome {
                summary: format!("Guest address open: {url}"),
            });
        }
        let binary = self.ensure_binary()?;
        let https = format!("--https={FUNNEL_PORT}");
        let target = format!("http://127.0.0.1:{port}");
        let status = self.run_with_consent(
            &binary,
            port,
            &["funnel", "--bg", "--yes", &https, &target],
            |status| status.funnel,
            "Allow Funnel for your tailnet in the browser window that opened",
            |status| {
                format!(
                    "Guest address ready: {}",
                    status.funnel_url.clone().unwrap_or_default()
                )
            },
        )?;
        Ok(SetupOutcome {
            summary: format!(
                "Guest address open: {}",
                status.funnel_url.unwrap_or_default()
            ),
        })
    }
}

fn tail(output: &[u8]) -> String {
    let text = String::from_utf8_lossy(output);
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    lines[lines.len().saturating_sub(3)..].join(" / ")
}

const TAILSCALE_WINDOWS_INSTALLER: &str =
    "https://pkgs.tailscale.com/stable/tailscale-setup-latest.exe";

/// Validates `Get-AuthenticodeSignature` stdout formatted as `<Status>|<Subject>`.
pub fn parse_authenticode_output(stdout: &str) -> Result<(), String> {
    let trimmed = stdout.trim();
    let (status, subject) = trimmed.split_once('|').unwrap_or((trimmed, ""));
    let status = status.trim();
    let subject = subject.trim();
    if status != "Valid" || !subject.contains("Tailscale Inc") {
        return Err(format!(
            "the downloaded installer is not signed by Tailscale ({status}, {subject}); not running it"
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn download_and_run_windows_installer(log: &dyn Fn(&str)) -> Result<(), String> {
    use std::io::Read;
    use std::process::Command;

    let dir = std::env::temp_dir().join("carrel-tailscale");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let exe = dir.join("tailscale-setup.exe");
    log("Downloading Tailscale");
    let response = ureq::get(TAILSCALE_WINDOWS_INSTALLER)
        .header("User-Agent", "carrel")
        .call()
        .map_err(|e| format!("cannot reach tailscale.com: {e}"))?;
    let mut file = std::fs::File::create(&exe).map_err(|e| e.to_string())?;
    let mut reader = response.into_body().into_reader().take(200 * 1024 * 1024);
    std::io::copy(&mut reader, &mut file).map_err(|e| e.to_string())?;
    drop(file);

    let ps = "$s = Get-AuthenticodeSignature -LiteralPath $env:CARREL_SIGNED_FILE; $s.Status.ToString() + '|' + $s.SignerCertificate.Subject";
    let mut sig_cmd = Command::new("powershell");
    sig_cmd
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            ps,
        ])
        .env("CARREL_SIGNED_FILE", &exe);
    crate::procutil::hide_window(&mut sig_cmd);
    let output = sig_cmd
        .output()
        .map_err(|e| format!("cannot check the installer signature: {e}"))?;
    if !output.status.success() {
        let _ = std::fs::remove_file(&exe);
        return Err("cannot check the installer signature".to_owned());
    }
    if let Err(error) = parse_authenticode_output(&String::from_utf8_lossy(&output.stdout)) {
        let _ = std::fs::remove_file(&exe);
        return Err(error);
    }

    log("Installing Tailscale: accept the Windows prompt and finish the installer");
    let mut install_cmd = Command::new("cmd");
    install_cmd.args(["/c", "start", "", "/wait"]).arg(&exe);
    crate::procutil::hide_window(&mut install_cmd);
    let status = install_cmd
        .status()
        .map_err(|e| format!("the Tailscale installer did not finish ({e}); run it again"))?;
    if !status.success() {
        return Err(format!(
            "the Tailscale installer did not finish ({status}); run it again"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod setup_authenticode_tests {
    use super::*;
    use crate::remote::TailscaleStatus;
    use std::sync::Mutex;

    #[test]
    fn parse_authenticode_accepts_valid_tailscale_and_rejects_others() {
        assert!(parse_authenticode_output("Valid|CN=Tailscale Inc., O=Tailscale Inc.").is_ok());
        assert!(
            parse_authenticode_output("NotSigned|CN=Tailscale Inc.")
                .unwrap_err()
                .contains("not signed by Tailscale")
        );
        assert!(
            parse_authenticode_output("Valid|CN=Evil Corp")
                .unwrap_err()
                .contains("not signed by Tailscale")
        );
    }

    #[test]
    fn windows_installer_seam_runs_before_polling_binary() {
        #[derive(Debug)]
        struct ReadyProbe;
        impl TailscaleProbe for ReadyProbe {
            fn detect(&self, _port: u16) -> TailscaleStatus {
                TailscaleStatus {
                    installed: true,
                    running: true,
                    serving: true,
                    url: Some("https://box.tail.ts.net/".to_owned()),
                    ..Default::default()
                }
            }
        }
        let installed = Arc::new(Mutex::new(false));
        let installed_flag = installed.clone();
        let setup = CliTailscaleSetup::with_runner(
            None,
            Arc::new(|_, _| Ok(Vec::new())),
            Arc::new(ReadyProbe),
            SetupHooks::default(),
        )
        .with_windows_installer(
            Arc::new(move |log| {
                log("Downloading Tailscale");
                *installed_flag.lock().unwrap() = true;
                Ok(())
            }),
            Arc::new(move || (*installed.lock().unwrap()).then(|| PathBuf::from("tailscale.exe"))),
        )
        .with_timings(Duration::from_millis(50), Duration::from_millis(1));
        assert_eq!(
            setup.ensure_binary().unwrap(),
            PathBuf::from("tailscale.exe")
        );
    }
}
