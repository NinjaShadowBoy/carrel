//! Remote pairing/invite/guest state, persisted as `<config dir>/devices.json`.
//!
//! Only secret hashes are written; pairing QR codes stay in memory. Real
//! listener/Tailscale implementations live behind injectable seams; the entry
//! point opts in later, so tests stay offline.

mod cli;
mod controller;
mod setup;

// Production constructors are wired by the entry point in a later wave.
#[allow(unused_imports)]
pub use cli::{CliRunner, CliTailscaleProbe};
#[allow(unused_imports)]
pub use controller::LiveListenerController;
#[allow(unused_imports)]
pub use setup::{CliTailscaleSetup, SetupHooks, SetupOutcome, StubTailscaleSetup, TailscaleSetup};

use crate::{fsutil, timeutil};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};
use subtle::ConstantTimeEq;
use tracing::warn;

const SCOPE_READ: &str = "read";
const SCOPE_STUDY: &str = "study";
const SCOPE_GUEST: &str = "guest";

const PAIRING_TTL_MS: u64 = 5 * 60 * 1000;
const INVITE_TTL_MS: u64 = 7 * 24 * 60 * 60 * 1000;
const IDLE_EXPIRY_MS: u64 = 30 * 24 * 60 * 60 * 1000;
const SEEN_EVERY_MS: u64 = 5 * 60 * 1000;
const FAILURE_WINDOW_MS: u64 = 10 * 60 * 1000;
const MAX_FAILURES: usize = 10;
const MAX_DEVICES: usize = 20;
const MAX_INVITES: usize = 20;
pub const FUNNEL_PORT: u16 = 8443;

/// The in-memory stand-in for the Go app's saved `remote` config and listener.
#[derive(Clone, Debug)]
pub struct TestRemoteRuntime {
    pub enabled: bool,
    pub port: u16,
    pub hosts: Vec<String>,
    pub local_only: bool,
    /// `--lan-bind` override; empty means derive from `local_only`.
    pub bind: String,
}

impl Default for TestRemoteRuntime {
    fn default() -> Self {
        Self {
            enabled: false,
            port: 4580,
            hosts: Vec::new(),
            local_only: true,
            bind: String::new(),
        }
    }
}

impl TestRemoteRuntime {
    /// The `remote` object saved in config.json; `--lan-bind` stays process-only.
    pub fn config_value(&self) -> Value {
        json!({
            "enabled": self.enabled,
            "port": self.port,
            "hosts": self.hosts,
            "local_only": self.local_only,
        })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub scope: String,
    pub created: String,
    pub last_seen: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_ip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub learner: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Pairing {
    pub code: String,
    pub scope: String,
    pub expires: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub learner: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct InviteInfo {
    pub id: String,
    pub scope: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub learner: Option<String>,
    pub created: String,
    pub expires: String,
}

/// On-disk shape from Go `internal/remote`: `devices.json` keeps hashes only.
#[derive(Clone, Debug, Deserialize, Serialize)]
struct SavedDevice {
    id: String,
    name: String,
    scope: String,
    created: String,
    last_seen: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_ip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    user_agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    learner: Option<String>,
    hash: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct SavedInvite {
    id: String,
    scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    learner: Option<String>,
    created: String,
    expires: String,
    hash: String,
}

#[derive(Debug, Default, Serialize)]
struct SavedFile {
    schema_version: u32,
    devices: Vec<SavedDevice>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    invites: Vec<SavedInvite>,
}

/// An invite response is the only place the code is ever shown.
#[derive(Clone, Debug, Serialize)]
pub struct NewInvite {
    #[serde(flatten)]
    pub info: InviteInfo,
    pub code: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct GuestInfo {
    pub learner: String,
    pub devices: Vec<DeviceInfo>,
    pub ai_used_today: i64,
    pub has_data: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct TailscalePhone {
    pub name: String,
    pub os: String,
    pub online: bool,
}

/// Snapshot from `tailscale status --json` / `serve status --json`; the fake
/// probe and the real CLI both fill the same shape.
#[derive(Clone, Debug, Default, Serialize)]
pub struct TailscaleStatus {
    pub installed: bool,
    pub running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dns_name: Option<String>,
    pub serving: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    pub funnel: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub funnel_url: Option<String>,
    pub phones: Vec<TailscalePhone>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Address {
    pub url: String,
    pub ip: String,
    pub interface: String,
    pub kind: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct RemoteStatus {
    pub enabled: bool,
    pub running: bool,
    pub port: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub local_only: bool,
    pub lan: bool,
    pub hosts: Vec<String>,
    pub addresses: Vec<Address>,
    pub tailscale: TailscaleStatus,
    pub devices: Vec<DeviceInfo>,
    pub invites: Vec<InviteInfo>,
}

/// Lifecycle seam for the phone listener. The default is boot-only because
/// `main` still owns the socket; tests inject a recorder instead of binding.
pub trait ListenerController: Send + Sync + std::fmt::Debug {
    fn start(&self, port: u16, bind: &str);
    fn stop(&self);
    fn running(&self) -> bool;
    #[allow(dead_code)] // Wave E wiring will expose the bound address.
    fn address(&self) -> Option<String>;
    fn error(&self) -> Option<String>;
}

#[derive(Clone, Debug, Default)]
enum ListenerControl {
    #[default]
    BootOnly,
    Injected(Arc<dyn ListenerController>),
}

#[derive(Clone, Debug, Default)]
enum SetupControl {
    #[default]
    Stub,
    Injected(Arc<dyn TailscaleSetup>),
}

/// Injected stand-in for `net.Interfaces()` plus `os.Hostname()`.
#[derive(Clone, Debug, Default)]
pub struct InterfaceAddress {
    pub interface: String,
    pub ip: String,
    pub physical_hint: bool,
}

#[derive(Clone, Debug, Default)]
pub struct OsSnapshot {
    pub interfaces: Vec<InterfaceAddress>,
    pub hostname: String,
    pub tailscale_name: String,
}

pub fn physical_hint(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["wi-fi", "wifi", "wlan", "wireless", "ethernet"]
        .iter()
        .any(|needle| lower.contains(needle))
        || ["wl", "en", "eth"]
            .iter()
            .any(|prefix| lower.starts_with(prefix))
}

impl OsSnapshot {
    /// Collects all non-loopback interface addresses and OS hostname.
    pub fn collect() -> Self {
        let interfaces = if_addrs::get_if_addrs()
            .unwrap_or_default()
            .into_iter()
            .filter(|iface| !iface.is_loopback())
            .map(|iface| {
                let ip = iface.ip().to_string();
                let physical_hint = physical_hint(&iface.name);
                InterfaceAddress {
                    interface: iface.name,
                    ip,
                    physical_hint,
                }
            })
            .collect();
        let hostname = hostname::get()
            .ok()
            .map(|os| os.to_string_lossy().into_owned())
            .unwrap_or_default();
        Self {
            interfaces,
            hostname,
            tailscale_name: String::new(),
        }
    }
}

/// Injected stand-in for the Tailscale CLI's JSON snapshots.
pub trait TailscaleProbe: Send + Sync + std::fmt::Debug {
    fn detect(&self, port: u16) -> TailscaleStatus;
}

#[derive(Clone, Debug, Default)]
struct TailscaleCache {
    probe: Option<Arc<dyn TailscaleProbe>>,
    at_ms: Option<u64>,
    port: u16,
    value: TailscaleStatus,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteError {
    Off,
    BadCode,
    Locked,
    Full,
    TooManyInvites,
    InvalidLearner,
    InvalidPort,
    Forbidden,
    Store,
    Entropy,
}

impl RemoteError {
    pub fn message(&self) -> &'static str {
        match self {
            Self::Off => "phone access is off",
            Self::BadCode => {
                "this pairing code or link is wrong, used or expired; ask the PC for a new one"
            }
            Self::Locked => "too many wrong pairing codes; try again in a few minutes",
            Self::Full => "too many paired devices; revoke one on the PC first",
            Self::TooManyInvites => "too many invite links are waiting; cancel one first",
            Self::InvalidLearner => "invalid guest profile",
            Self::InvalidPort => "port must be between 1024 and 65535",
            Self::Forbidden => "not allowed from a paired device; use the PC",
            Self::Store => "remote device store is unavailable",
            Self::Entropy => "cannot generate a secure remote token",
        }
    }
}

#[derive(Clone, Debug)]
struct Device {
    id: String,
    name: String,
    scope: String,
    created_ms: u64,
    last_seen_ms: u64,
    last_ip: Option<String>,
    user_agent: Option<String>,
    learner: Option<String>,
    hash: String,
}

impl DeviceInfo {
    pub fn is_guest(&self) -> bool {
        self.scope == SCOPE_GUEST
    }

    pub fn into_public(self) -> crate::model::PublicDevice {
        crate::model::PublicDevice {
            id: self.id,
            name: self.name,
            scope: self.scope,
            created: self.created,
            last_seen: self.last_seen,
            last_ip: self.last_ip,
            user_agent: self.user_agent,
            learner: self.learner,
        }
    }
}

impl Device {
    fn public(&self) -> DeviceInfo {
        DeviceInfo {
            id: self.id.clone(),
            name: self.name.clone(),
            scope: self.scope.clone(),
            created: timeutil::format_utc_ms(self.created_ms),
            last_seen: timeutil::format_utc_ms(self.last_seen_ms),
            last_ip: self.last_ip.clone(),
            user_agent: self.user_agent.clone(),
            learner: self.learner.clone(),
        }
    }
}

#[derive(Clone, Debug)]
struct ActivePairing {
    code: String,
    scope: String,
    learner: Option<String>,
    expires_ms: u64,
}

#[derive(Clone, Debug)]
struct Invite {
    id: String,
    scope: String,
    learner: Option<String>,
    created_ms: u64,
    expires_ms: u64,
    hash: String,
}

impl From<&Device> for SavedDevice {
    fn from(device: &Device) -> Self {
        Self {
            id: device.id.clone(),
            name: device.name.clone(),
            scope: device.scope.clone(),
            created: timeutil::format_utc_ms(device.created_ms),
            last_seen: timeutil::format_utc_ms(device.last_seen_ms),
            last_ip: device.last_ip.clone(),
            user_agent: device.user_agent.clone(),
            learner: device.learner.clone(),
            hash: device.hash.clone(),
        }
    }
}

impl Invite {
    fn public(&self) -> InviteInfo {
        InviteInfo {
            id: self.id.clone(),
            scope: self.scope.clone(),
            learner: self.learner.clone(),
            created: timeutil::format_utc_ms(self.created_ms),
            expires: timeutil::format_utc_ms(self.expires_ms),
        }
    }
}

impl From<&Invite> for SavedInvite {
    fn from(invite: &Invite) -> Self {
        Self {
            id: invite.id.clone(),
            scope: invite.scope.clone(),
            learner: invite.learner.clone(),
            created: timeutil::format_utc_ms(invite.created_ms),
            expires: timeutil::format_utc_ms(invite.expires_ms),
            hash: invite.hash.clone(),
        }
    }
}

#[derive(Clone, Debug, Default)]
struct RemoteInner {
    runtime: TestRemoteRuntime,
    control: ListenerControl,
    setup: SetupControl,
    os_snapshot: OsSnapshot,
    live_os: bool,
    os_snapshot_at: Option<std::time::Instant>,
    ts_cache: TailscaleCache,
    path: Option<PathBuf>,
    error: Option<String>,
    devices: Vec<Device>,
    pairing: Option<ActivePairing>,
    invites: Vec<Invite>,
    guests: BTreeMap<String, (i64, bool)>,
    // "" is the PC's own network; "guest" is the public funnel address.
    failures: BTreeMap<String, Vec<u64>>,
    // Last `last_seen` written for each device, to throttle devices.json writes.
    saved: BTreeMap<String, u64>,
    clock_ms: Option<u64>,
    codes: VecDeque<String>,
}

/// Shared, injectable state behind `Extension<Arc<RemoteState>>`.
/// Lock ordering: always acquire `ts_probe_lock` or `os_refresh_lock` BEFORE
/// `inner` (never while holding `inner`), and always drop `inner` before
/// running external Tailscale probes or OS interface discovery.
#[derive(Debug, Default)]
pub struct RemoteState {
    inner: Mutex<RemoteInner>,
    ts_probe_lock: Mutex<()>,
    os_refresh_lock: Mutex<()>,
}

impl RemoteState {
    fn lock(&self) -> MutexGuard<'_, RemoteInner> {
        self.inner.lock().unwrap_or_else(|err| err.into_inner())
    }

    /// Open `<config>/devices.json`. A missing file is empty; a broken one
    /// fails closed, reports its error in `status()` and rejects all mutations.
    pub fn open(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref().to_path_buf();
        let mut inner = RemoteInner {
            path: Some(path.clone()),
            ..Default::default()
        };
        match fs::read(&path) {
            Ok(bytes) => match parse_saved_file(&bytes) {
                Ok((devices, invites)) => {
                    inner.saved = devices
                        .iter()
                        .map(|device| (device.id.clone(), device.last_seen_ms))
                        .collect();
                    inner.devices = devices;
                    inner.invites = invites;
                }
                Err(message) => inner.error = Some(message),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => inner.error = Some(format!("devices.json: {error}")),
        }
        Self {
            inner: Mutex::new(inner),
            ts_probe_lock: Mutex::new(()),
            os_refresh_lock: Mutex::new(()),
        }
    }

    fn store_ok(inner: &RemoteInner) -> Result<(), RemoteError> {
        if inner.error.is_some() {
            Err(RemoteError::Store)
        } else {
            Ok(())
        }
    }

    // Injection hooks used by tests/remote_contract.rs, not by the binary.
    #[allow(dead_code)]
    /// Pin `now` for deterministic expiry tests; `None` restores wall time.
    pub fn set_clock_ms(&self, ms: Option<u64>) {
        self.lock().clock_ms = ms;
    }

    #[allow(dead_code)]
    pub fn advance_clock_ms(&self, delta: u64) {
        let mut inner = self.lock();
        let now = clock(&inner) + delta;
        inner.clock_ms = Some(now);
    }

    /// Codes handed out next, in order, instead of generated ones.
    #[allow(dead_code)]
    pub fn set_codes<I, S>(&self, codes: I)
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.lock().codes = codes.into_iter().map(Into::into).collect();
    }

    #[allow(dead_code)]
    pub fn device_hashes(&self) -> Vec<String> {
        self.lock()
            .devices
            .iter()
            .map(|device| device.hash.clone())
            .collect()
    }

    #[allow(dead_code)]
    pub fn invite_hashes(&self) -> Vec<String> {
        self.lock()
            .invites
            .iter()
            .map(|invite| invite.hash.clone())
            .collect()
    }

    pub fn runtime(&self) -> TestRemoteRuntime {
        self.lock().runtime.clone()
    }

    pub fn set_bind(&self, bind: impl Into<String>) {
        self.lock().runtime.bind = bind.into();
    }

    /// Replace the boot-only listener with an injected lifecycle seam.
    #[allow(dead_code)]
    pub fn set_controller(&self, controller: Arc<dyn ListenerController>) {
        self.lock().control = ListenerControl::Injected(controller);
    }

    /// Replace the offline Tailscale stubs with a real or fake setup seam.
    #[allow(dead_code)]
    pub fn set_tailscale_setup(&self, setup: Arc<dyn TailscaleSetup>) {
        self.lock().setup = SetupControl::Injected(setup);
    }

    /// The seam used by the setup/funnel routes; default is the offline stub.
    pub fn tailscale_setup(&self) -> Arc<dyn TailscaleSetup> {
        match &self.lock().setup {
            SetupControl::Injected(setup) => setup.clone(),
            SetupControl::Stub => Arc::new(StubTailscaleSetup),
        }
    }

    /// Injected OS view used by pure address ranking and the host gate.
    #[allow(dead_code)]
    pub fn set_os_snapshot(&self, snapshot: OsSnapshot) {
        let mut inner = self.lock();
        inner.os_snapshot = snapshot;
        inner.os_snapshot_at = Some(std::time::Instant::now());
    }

    /// Enables live OS NIC & hostname discovery cached with a 30s TTL.
    pub fn enable_live_os(&self) {
        let mut inner = self.lock();
        inner.live_os = true;
        inner.os_snapshot_at = None;
    }

    fn os_snapshot_needs_refresh(inner: &RemoteInner) -> bool {
        inner.live_os
            && inner
                .os_snapshot_at
                .is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(30))
    }

    /// Fast-path cached OS snapshot if no live refresh is due (never blocks on I/O).
    pub fn current_os_snapshot_if_fresh(&self) -> Option<OsSnapshot> {
        let inner = self.lock();
        (!Self::os_snapshot_needs_refresh(&inner)).then(|| inner.os_snapshot.clone())
    }

    pub fn current_os_snapshot(&self) -> OsSnapshot {
        if let Some(snapshot) = self.current_os_snapshot_if_fresh() {
            return snapshot;
        }
        let _os_guard = self
            .os_refresh_lock
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        {
            let inner = self.lock();
            if !Self::os_snapshot_needs_refresh(&inner) {
                return inner.os_snapshot.clone();
            }
        }
        let collected = OsSnapshot::collect();
        let mut inner = self.lock();
        inner.os_snapshot = collected.clone();
        inner.os_snapshot_at = Some(std::time::Instant::now());
        collected
    }

    #[allow(dead_code)]
    pub fn set_tailscale_probe(&self, probe: Arc<dyn TailscaleProbe>) {
        self.lock().ts_cache = TailscaleCache {
            probe: Some(probe),
            ..Default::default()
        };
    }

    /// Go's `putRemote`: stop on disable, start on enable, restart a running
    /// listener after other updates. The boot-only controller ignores all of it.
    pub fn sync_controller(&self, enabled: Option<bool>) {
        let (control, port, bind) = {
            let inner = self.lock();
            (
                inner.control.clone(),
                inner.runtime.port,
                effective_bind_for(&inner.runtime.bind, inner.runtime.local_only),
            )
        };
        if let ListenerControl::Injected(controller) = control {
            if enabled == Some(false) {
                controller.stop();
            } else if enabled == Some(true) || controller.running() {
                controller.start(port, &bind);
            }
        }
    }

    /// Fast-path cached Tailscale MagicDNS name (returns `None` on cache miss so
    /// async callers can offload probing to `spawn_blocking`).
    pub fn tailscale_dns_name_if_fresh(&self) -> Option<String> {
        let inner = self.lock();
        let port = inner.runtime.port;
        cached_tailscale_status(&inner, port).map(|status| {
            if status.running {
                status.dns_name.unwrap_or_default()
            } else {
                String::new()
            }
        })
    }

    /// MagicDNS name accepted by the host gate while Tailscale is running.
    pub fn tailscale_dns_name(&self) -> String {
        let port = self.lock().runtime.port;
        let status = self.resolve_tailscale_status(port, false);
        if status.running {
            status.dns_name.unwrap_or_default()
        } else {
            String::new()
        }
    }

    fn resolve_tailscale_status(&self, port: u16, refresh: bool) -> TailscaleStatus {
        if !refresh {
            let inner = self.lock();
            if let Some(value) = cached_tailscale_status(&inner, port) {
                return value;
            }
        }
        let _probe_guard = self
            .ts_probe_lock
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let probe = {
            let inner = self.lock();
            if !refresh && let Some(value) = cached_tailscale_status(&inner, port) {
                return value;
            }
            inner.ts_cache.probe.clone()
        };
        let value = probe.map_or_else(TailscaleStatus::default, |probe| probe.detect(port));
        let mut inner = self.lock();
        inner.ts_cache.value = value.clone();
        inner.ts_cache.at_ms = Some(clock(&inner));
        inner.ts_cache.port = port;
        value
    }

    pub fn effective_bind(&self) -> String {
        let inner = self.lock();
        effective_bind_for(&inner.runtime.bind, inner.runtime.local_only)
    }

    pub fn set_runtime(&self, update: RuntimeUpdate) -> Result<(), RemoteError> {
        let mut inner = self.lock();
        Self::store_ok(&inner)?;
        if let Some(port) = update.port
            && !(1024..=65535).contains(&port)
        {
            return Err(RemoteError::InvalidPort);
        }
        if let Some(enabled) = update.enabled {
            inner.runtime.enabled = enabled;
        }
        if let Some(port) = update.port {
            inner.runtime.port = port;
        }
        if let Some(local_only) = update.local_only {
            inner.runtime.local_only = local_only;
        }
        if let Some(hosts) = update.hosts {
            inner.runtime.hosts = hosts
                .into_iter()
                .map(|host| host.trim().to_owned())
                .filter(|host| !host.is_empty())
                .collect();
        }
        Ok(())
    }

    /// Persist the runtime from PUT /api/remote. Test stores outside the app
    /// config dir stay process-local, so tests never write the real config.
    pub fn persist_config(&self) -> Result<(), RemoteError> {
        let inner = self.lock();
        let app_store = crate::config::config_dir().join("devices.json");
        if inner.path.as_deref() != Some(app_store.as_path()) {
            return Ok(());
        }
        crate::config::Config::save_remote_config(Some(inner.runtime.config_value())).map_err(
            |error| {
                warn!(?error, "cannot persist remote config");
                RemoteError::Store
            },
        )
    }

    pub fn status(&self) -> RemoteStatus {
        self.status_impl(false)
    }

    /// Go's `getRemote`: a non-empty `refresh` query re-detects Tailscale now.
    pub fn status_refreshed(&self, refresh: bool) -> RemoteStatus {
        self.status_impl(refresh)
    }

    fn status_impl(&self, refresh: bool) -> RemoteStatus {
        let os_snapshot = self.current_os_snapshot();
        let port = self.lock().runtime.port;
        let tailscale = self.resolve_tailscale_status(port, refresh);
        let mut inner = self.lock();
        let before = inner.invites.clone();
        prune_invites(&mut inner);
        if before.len() != inner.invites.len()
            && let Err(error) = save(&inner)
        {
            inner.invites = before;
            warn!(?error, "cannot persist expired invite pruning");
        }
        let control = inner.control.clone();
        let runtime = &inner.runtime;
        let port = runtime.port;
        let lan = effective_bind_for(&runtime.bind, runtime.local_only).is_empty();
        let (running, controller_error) = match &control {
            ListenerControl::BootOnly => (runtime.enabled, None),
            ListenerControl::Injected(controller) => (controller.running(), controller.error()),
        };
        let mut addresses: Vec<Address> = Vec::new();
        if tailscale.serving {
            addresses.push(Address {
                url: tailscale.url.clone().unwrap_or_else(|| {
                    format!(
                        "https://{}/",
                        tailscale.dns_name.clone().unwrap_or_default()
                    )
                }),
                ip: String::new(),
                interface: "Tailscale HTTPS".to_owned(),
                kind: "tailscale-https".to_owned(),
            });
        }
        if lan {
            addresses.extend(rank_addresses(port, &os_snapshot, &runtime.hosts));
        }
        RemoteStatus {
            enabled: runtime.enabled,
            running,
            port,
            error: controller_error.or_else(|| inner.error.clone()),
            local_only: runtime.local_only,
            lan,
            hosts: runtime.hosts.clone(),
            addresses,
            tailscale,
            devices: {
                let mut devices: Vec<(u64, DeviceInfo)> = inner
                    .devices
                    .iter()
                    .map(|device| (device.last_seen_ms, device.public()))
                    .collect();
                devices.sort_by_key(|(seen, _)| std::cmp::Reverse(*seen));
                devices.into_iter().map(|(_, device)| device).collect()
            },
            invites: {
                let mut invites: Vec<InviteInfo> =
                    inner.invites.iter().map(Invite::public).collect();
                invites.sort_by_key(|invite| std::cmp::Reverse(invite.created.clone()));
                invites
            },
        }
    }

    pub fn new_pairing(&self, scope: &str, learner: &str) -> Result<Pairing, RemoteError> {
        let mut inner = self.lock();
        Self::store_ok(&inner)?;
        if !inner.runtime.enabled {
            return Err(RemoteError::Off);
        }
        let scope = normalize_scope(scope);
        let learner = (scope == SCOPE_GUEST && valid_learner(learner)).then(|| learner.to_owned());
        let code = next_code(&mut inner)?;
        let expires_ms = clock(&inner) + PAIRING_TTL_MS;
        inner.pairing = Some(ActivePairing {
            code: code.clone(),
            scope: scope.clone(),
            learner: learner.clone(),
            expires_ms,
        });
        Ok(Pairing {
            code,
            scope,
            expires: timeutil::format_utc_ms(expires_ms),
            learner,
        })
    }

    pub fn cancel_pairing(&self) {
        let mut inner = self.lock();
        if inner.error.is_none() {
            inner.pairing = None;
        }
    }

    pub fn new_invite(&self, scope: &str, learner: &str) -> Result<NewInvite, RemoteError> {
        let mut inner = self.lock();
        Self::store_ok(&inner)?;
        if !inner.runtime.enabled {
            return Err(RemoteError::Off);
        }
        let scope = normalize_scope(scope);
        let learner = (scope == SCOPE_GUEST && valid_learner(learner)).then(|| learner.to_owned());
        prune_invites(&mut inner);
        if inner.invites.len() >= MAX_INVITES {
            return Err(RemoteError::TooManyInvites);
        }
        let before = inner.invites.clone();
        let code = next_code(&mut inner)?;
        let now = clock(&inner);
        let invite = Invite {
            id: random_token(&mut inner, 12)?,
            scope,
            learner,
            created_ms: now,
            expires_ms: now + INVITE_TTL_MS,
            hash: hash_secret(&code),
        };
        let info = invite.public();
        inner.invites.push(invite);
        if let Err(error) = save(&inner) {
            inner.invites = before;
            return Err(error);
        }
        Ok(NewInvite { info, code })
    }

    pub fn revoke_invite(&self, id: &str) -> Result<bool, RemoteError> {
        let mut inner = self.lock();
        Self::store_ok(&inner)?;
        let before = inner.invites.clone();
        inner.invites.retain(|invite| invite.id != id);
        if inner.invites.len() == before.len() {
            return Ok(false);
        }
        if let Err(error) = save(&inner) {
            inner.invites = before;
            return Err(error);
        }
        Ok(true)
    }

    pub fn revoke_device(&self, id: &str) -> Result<bool, RemoteError> {
        let mut inner = self.lock();
        Self::store_ok(&inner)?;
        let before = inner.devices.clone();
        let saved = inner.saved.clone();
        inner.devices.retain(|device| device.id != id);
        if inner.devices.len() == before.len() {
            return Ok(false);
        }
        inner.saved.remove(id);
        if let Err(error) = save(&inner) {
            inner.devices = before;
            inner.saved = saved;
            return Err(error);
        }
        Ok(true)
    }

    pub fn rename_device(&self, id: &str, name: &str) -> Result<Option<DeviceInfo>, RemoteError> {
        let trimmed: String = name.trim().chars().take(60).collect();
        if trimmed.is_empty() {
            return Err(RemoteError::InvalidLearner);
        }
        let mut inner = self.lock();
        Self::store_ok(&inner)?;
        let Some(index) = inner.devices.iter().position(|device| device.id == id) else {
            return Ok(None);
        };
        let previous = inner.devices[index].name.clone();
        inner.devices[index].name = trimmed;
        if let Err(error) = save(&inner) {
            inner.devices[index].name = previous;
            return Err(error);
        }
        Ok(Some(inner.devices[index].public()))
    }

    /// Stream cutoff check: a revoked device disappears within one tick.
    pub fn has_device(&self, id: &str) -> bool {
        self.lock().devices.iter().any(|device| device.id == id)
    }

    /// Redeem a pairing or invite code. `only = Some("guest")` is the public
    /// funnel address and accepts guest codes alone.
    pub fn pair(
        &self,
        code: &str,
        name: &str,
        user_agent: &str,
        ip: &str,
        only: Option<&str>,
    ) -> Result<(DeviceInfo, String), RemoteError> {
        let mut inner = self.lock();
        Self::store_ok(&inner)?;
        let now = clock(&inner);
        let bucket = only.unwrap_or("").to_owned();
        let recent = inner.failures.entry(bucket.clone()).or_default();
        // Go's now.Sub: a future timestamp has no age and never expires.
        recent.retain(|at| now.saturating_sub(*at) < FAILURE_WINDOW_MS);
        if recent.len() >= MAX_FAILURES {
            // A home lockout burns the code on screen; an internet lockout
            // leaves the owner's code alone.
            if bucket.is_empty() {
                inner.pairing = None;
            }
            return Err(RemoteError::Locked);
        }

        let code = code.trim().to_ascii_lowercase();
        let mut matched: Option<(String, Option<String>, Option<usize>)> = None;
        if let Some(pairing) = &inner.pairing
            && pairing.expires_ms > now
            && constant_eq(&code, &pairing.code)
        {
            matched = Some((pairing.scope.clone(), pairing.learner.clone(), None));
        }
        if matched.is_none() && !code.is_empty() {
            let hash = hash_secret(&code);
            for (index, invite) in inner.invites.iter().enumerate() {
                if invite.expires_ms > now && constant_eq(&hash, &invite.hash) {
                    matched = Some((invite.scope.clone(), invite.learner.clone(), Some(index)));
                    break;
                }
            }
        }
        let Some((scope, mut learner, invite_index)) = matched else {
            inner.failures.entry(bucket).or_default().push(now);
            return Err(RemoteError::BadCode);
        };
        if only.is_some_and(|required| required != scope) {
            inner.failures.entry(bucket).or_default().push(now);
            return Err(RemoteError::BadCode);
        }

        let pruned = inner.devices.clone();
        inner
            .devices
            .retain(|device| now.saturating_sub(device.last_seen_ms) < IDLE_EXPIRY_MS);
        if pruned.len() != inner.devices.len()
            && let Err(error) = save(&inner)
        {
            inner.devices = pruned;
            return Err(error);
        }
        if inner.devices.len() >= MAX_DEVICES {
            return Err(RemoteError::Full);
        }

        let before = inner.clone();
        let id = random_token(&mut inner, 12)?;
        let secret = random_token(&mut inner, 64)?;
        if scope == SCOPE_GUEST && learner.is_none() {
            learner = Some(format!("g-{}", random_learner_id(&mut inner)?));
        }
        if let Some(learner) = &learner {
            inner.guests.entry(learner.clone()).or_insert((0, false));
        }
        let device = Device {
            name: clean_name(name, user_agent),
            id: id.clone(),
            scope,
            created_ms: now,
            last_seen_ms: now,
            last_ip: (!ip.is_empty()).then(|| ip.to_owned()),
            user_agent: (!user_agent.is_empty()).then(|| user_agent.chars().take(200).collect()),
            learner,
            hash: hash_secret(&secret),
        };
        let public = device.public();
        inner.devices.push(device);
        inner.saved.insert(id.clone(), now);
        if let Some(index) = invite_index {
            inner.invites.remove(index);
        } else {
            inner.pairing = None;
        }
        if let Err(error) = save(&inner) {
            *inner = before;
            return Err(error);
        }
        Ok((public, format!("{id}.{secret}")))
    }

    /// Verify a cookie value and refresh its last seen time (saved every five minutes).
    pub fn authenticate(&self, cookie: &str, ip: &str) -> Option<DeviceInfo> {
        let (id, secret) = cookie.split_once('.')?;
        if id.is_empty() || secret.is_empty() {
            return None;
        }
        let mut inner = self.lock();
        if inner.error.is_some() {
            return None;
        }
        let now = clock(&inner);
        let hash = hash_secret(secret);
        let index = inner.devices.iter().position(|device| device.id == id)?;
        if !constant_eq(&hash, &inner.devices[index].hash) {
            return None;
        }
        if now.saturating_sub(inner.devices[index].last_seen_ms) >= IDLE_EXPIRY_MS {
            let before = inner.devices.clone();
            let saved = inner.saved.clone();
            inner.devices.remove(index);
            if let Err(error) = save(&inner) {
                inner.devices = before;
                inner.saved = saved;
                warn!(?error, "cannot persist idle device removal");
            }
            return None;
        }
        let previous_seen = inner.devices[index].last_seen_ms;
        let previous_ip = inner.devices[index].last_ip.clone();
        let previous_saved = inner.saved.get(id).copied();
        {
            let device = &mut inner.devices[index];
            device.last_seen_ms = now;
            if !ip.is_empty() {
                device.last_ip = Some(ip.to_owned());
            }
        }
        if previous_saved.is_none_or(|at| now.saturating_sub(at) >= SEEN_EVERY_MS) {
            let device_id = inner.devices[index].id.clone();
            inner.saved.insert(device_id.clone(), now);
            if let Err(error) = save(&inner) {
                {
                    let device = &mut inner.devices[index];
                    device.last_seen_ms = previous_seen;
                    device.last_ip = previous_ip;
                }
                match previous_saved {
                    Some(at) => {
                        inner.saved.insert(device_id, at);
                    }
                    None => {
                        inner.saved.remove(&device_id);
                    }
                }
                warn!(?error, "cannot persist device last_seen");
            }
        }
        Some(inner.devices[index].public())
    }

    pub fn guests(&self) -> Vec<GuestInfo> {
        let inner = self.lock();
        let mut out: BTreeMap<String, GuestInfo> = inner
            .guests
            .iter()
            .map(|(learner, (ai_used, has_data))| {
                (
                    learner.clone(),
                    GuestInfo {
                        learner: learner.clone(),
                        devices: Vec::new(),
                        ai_used_today: *ai_used,
                        has_data: *has_data,
                    },
                )
            })
            .collect();
        // Go's getGuests walks Devices.List(), which is newest-first by the
        // full timestamp; the public ISO strings only carry whole seconds.
        let mut devices: Vec<&Device> = inner.devices.iter().collect();
        devices.sort_by_key(|device| std::cmp::Reverse(device.last_seen_ms));
        for device in devices {
            if device.scope == SCOPE_GUEST
                && let Some(learner) = &device.learner
            {
                out.entry(learner.clone())
                    .or_insert_with(|| GuestInfo {
                        learner: learner.clone(),
                        devices: Vec::new(),
                        ai_used_today: 0,
                        has_data: false,
                    })
                    .devices
                    .push(device.public());
            }
        }
        // A profile can outlive all its devices: its folder is the remaining
        // truth, as in Go's getGuests.
        for learner in guest_data_dirs() {
            let info = out.entry(learner.clone()).or_insert_with(|| GuestInfo {
                learner: learner.clone(),
                devices: Vec::new(),
                ai_used_today: 0,
                has_data: false,
            });
            info.has_data = true;
        }
        out.into_values().collect()
    }

    pub fn delete_guest(&self, learner: &str) -> Result<bool, RemoteError> {
        let mut inner = self.lock();
        Self::store_ok(&inner)?;
        let data_dir = guest_data_dir(learner);
        let had_data = data_dir.is_dir();
        let existed = had_data
            || inner.guests.contains_key(learner)
            || inner.devices.iter().any(|device| {
                device.scope == SCOPE_GUEST && device.learner.as_deref() == Some(learner)
            });
        if !existed {
            return Ok(false);
        }
        // Remove the profile first so a failed save cannot orphan guest data.
        if let Err(error) = fs::remove_dir_all(&data_dir)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            warn!(?error, "cannot remove guest data");
            return Err(RemoteError::Store);
        }
        let before = inner.clone();
        inner.devices.retain(|device| {
            device.scope != SCOPE_GUEST || device.learner.as_deref() != Some(learner)
        });
        inner.guests.remove(learner);
        inner
            .invites
            .retain(|invite| invite.learner.as_deref() != Some(learner));
        if let Err(error) = save(&inner) {
            *inner = before;
            return Err(error);
        }
        Ok(true)
    }
}

/// Go's `Remote.bindAddr()`: an explicit `--lan-bind` wins, then local_only,
/// then all interfaces. An empty string is Go's all-interfaces listen address.
pub fn effective_bind_for(bind: &str, local_only: bool) -> String {
    match bind.trim() {
        "" if local_only => "127.0.0.1".to_owned(),
        "" => String::new(),
        "0.0.0.0" | "::" => String::new(),
        other => other.to_owned(),
    }
}

/// Socket host for an effective bind: Go's empty all-interfaces address is
/// spelled explicitly for `tokio::net::TcpListener`.
pub fn listen_host(bind: &str) -> &str {
    match bind.trim() {
        "" | "0.0.0.0" => "0.0.0.0",
        "::" => "[::]",
        other => other,
    }
}

const TAILSCALE_TTL_MS: u64 = 30_000;

/// Fresh cached probe result for `port`, if within `TAILSCALE_TTL_MS`.
fn cached_tailscale_status(inner: &RemoteInner, port: u16) -> Option<TailscaleStatus> {
    let cache = &inner.ts_cache;
    (cache.port == port
        && cache
            .at_ms
            .is_some_and(|at| clock(inner).saturating_sub(at) < TAILSCALE_TTL_MS))
    .then(|| cache.value.clone())
}

#[derive(Debug, Deserialize)]
struct TsStatusJson {
    #[serde(rename = "BackendState", default)]
    backend_state: String,
    #[serde(rename = "Self", default)]
    self_peer: Option<TsPeerJson>,
    #[serde(rename = "User", default)]
    user: BTreeMap<String, TsUserJson>,
    #[serde(rename = "Peer", default)]
    peer: BTreeMap<String, Option<TsPeerJson>>,
}

#[derive(Debug, Deserialize)]
struct TsPeerJson {
    #[serde(rename = "HostName", default)]
    host_name: String,
    #[serde(rename = "DNSName", default)]
    dns_name: String,
    #[serde(rename = "OS", default)]
    os: String,
    #[serde(rename = "UserID", default)]
    user_id: u64,
    #[serde(default)]
    online: bool,
}

#[derive(Debug, Deserialize)]
struct TsUserJson {
    #[serde(rename = "LoginName", default)]
    login_name: String,
}

#[derive(Debug, Default, Deserialize)]
struct TsServeJson {
    #[serde(rename = "Web", default)]
    web: BTreeMap<String, TsWebJson>,
    #[serde(rename = "AllowFunnel", default)]
    allow_funnel: BTreeMap<String, bool>,
}

#[derive(Debug, Default, Deserialize)]
struct TsWebJson {
    #[serde(rename = "Handlers", default)]
    handlers: BTreeMap<String, TsHandlerJson>,
}

#[derive(Debug, Default, Deserialize)]
struct TsHandlerJson {
    #[serde(rename = "Proxy", default)]
    proxy: String,
}

impl TsServeJson {
    fn proxies(&self, host_port: &str, port: u16) -> bool {
        self.web
            .get(host_port)
            .and_then(|web| web.handlers.get("/"))
            .is_some_and(|handler| proxies_to(&handler.proxy, port))
    }
}

/// Go's `proxiesTo`: a serve target may be a bare port, a host:port or a URL.
fn proxies_to(target: &str, port: u16) -> bool {
    let wanted = port.to_string();
    if target == wanted {
        return true;
    }
    let rest = target.split_once("://").map_or(target, |(_, rest)| rest);
    let authority = rest.split('/').next().unwrap_or("");
    let Some((host, given_port)) = authority.rsplit_once(':') else {
        return false;
    };
    given_port == wanted
        && matches!(
            host.trim_start_matches('[')
                .trim_end_matches(']')
                .to_ascii_lowercase()
                .as_str(),
            "127.0.0.1" | "localhost" | "::1"
        )
}

fn clean_dns(name: &str) -> String {
    name.trim().trim_end_matches('.').to_ascii_lowercase()
}

/// Parse injected `tailscale status --json` / `serve status --json` output.
/// No CLI is spawned: the caller supplies both snapshots.
pub fn parse_tailscale_status(status_json: &[u8], serve_json: &[u8], port: u16) -> TailscaleStatus {
    let mut out = TailscaleStatus {
        installed: true,
        command: Some(format!("tailscale serve --bg http://127.0.0.1:{port}")),
        ..Default::default()
    };
    let Ok(status) = serde_json::from_slice::<TsStatusJson>(status_json) else {
        return out;
    };
    out.state = Some(status.backend_state.clone());
    out.running = status.backend_state == "Running";
    if let Some(peer) = &status.self_peer {
        out.dns_name = Some(clean_dns(&peer.dns_name));
        if let Some(user) = status.user.get(&peer.user_id.to_string()) {
            out.account = Some(user.login_name.clone());
        }
    }
    out.phones = status
        .peer
        .values()
        .flatten()
        .filter(|peer| matches!(peer.os.to_ascii_lowercase().as_str(), "android" | "ios"))
        .map(|peer| TailscalePhone {
            name: peer.host_name.clone(),
            os: peer.os.clone(),
            online: peer.online,
        })
        .collect();
    out.phones.sort_by_key(|phone| phone.name.clone());
    let Some(dns_name) = out.dns_name.clone() else {
        return out;
    };
    if !out.running || dns_name.is_empty() {
        return out;
    }
    let Ok(serve) = serde_json::from_slice::<TsServeJson>(serve_json) else {
        return out;
    };
    let private_key = format!("{dns_name}:443");
    if serve.proxies(&private_key, port)
        && !serve
            .allow_funnel
            .get(&private_key)
            .copied()
            .unwrap_or(false)
    {
        out.serving = true;
        out.url = Some(format!("https://{dns_name}/"));
    }
    let funnel_key = format!("{dns_name}:{FUNNEL_PORT}");
    if serve.proxies(&funnel_key, port)
        && serve
            .allow_funnel
            .get(&funnel_key)
            .copied()
            .unwrap_or(false)
    {
        out.funnel = true;
        out.funnel_url = Some(format!("https://{funnel_key}/"));
    }
    out
}

/// Go's `remote.Addresses`: best first, with configured names last. Pure so
/// tests inject interface data instead of enumerating the real OS.
pub fn rank_addresses(port: u16, snapshot: &OsSnapshot, configured: &[String]) -> Vec<Address> {
    let mut ranked: Vec<(u8, bool, u8, Address)> = snapshot
        .interfaces
        .iter()
        .filter_map(|entry| {
            let ip: Ipv4Addr = entry.ip.trim().parse().ok()?;
            if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() || ip.is_multicast() {
                return None;
            }
            let octets = ip.octets();
            let kind = if (octets[0] == 100 && (64..=127).contains(&octets[1]))
                || entry.interface.to_ascii_lowercase().contains("tailscale")
            {
                1 // tailscale
            } else if virtual_interface(&entry.interface) || !private_ip(&octets) {
                2 // virtual
            } else {
                0 // lan
            };
            let preference = if octets[0] == 192 && octets[1] == 168 {
                0
            } else if octets[0] == 10 {
                1
            } else {
                2
            };
            let text = ip.to_string();
            Some((
                kind,
                entry.physical_hint,
                preference,
                Address {
                    url: format!("http://{text}:{port}/"),
                    ip: text,
                    interface: entry.interface.clone(),
                    kind: ["lan", "tailscale", "virtual"][kind as usize].to_owned(),
                },
            ))
        })
        .collect();
    ranked.sort_by_key(|(kind, physical, preference, _)| (*kind, !*physical, *preference));
    let mut out: Vec<Address> = ranked
        .into_iter()
        .map(|(_, _, _, address)| address)
        .collect();
    for host in configured {
        let host = host.trim();
        if host.is_empty() {
            continue;
        }
        let url = if host.contains(':') {
            format!("http://{host}/")
        } else {
            format!("http://{host}:{port}/")
        };
        out.push(Address {
            url,
            ip: String::new(),
            interface: host.to_owned(),
            kind: "name".to_owned(),
        });
    }
    out
}

fn virtual_interface(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [
        "vethernet",
        "virtual",
        "vmware",
        "vbox",
        "docker",
        "wsl",
        "hyper-v",
        "loopback",
        "bluetooth",
    ]
    .iter()
    .any(|word| name.contains(word))
}

fn private_ip(octets: &[u8; 4]) -> bool {
    octets[0] == 10
        || (octets[0] == 172 && (16..=31).contains(&octets[1]))
        || (octets[0] == 192 && octets[1] == 168)
}

#[derive(Clone, Debug)]
pub struct SavedRemoteConfig {
    pub enabled: bool,
    pub port: u16,
    pub hosts: Vec<String>,
    pub local_only: bool,
}

impl Default for SavedRemoteConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: 4580,
            hosts: Vec::new(),
            local_only: false,
        }
    }
}

/// Parse the `remote` object from config.json; missing/invalid values take Go's
/// `RemoteOrDefault()` defaults. Pure so tests never touch the real config.
pub fn parse_saved_runtime(bytes: &[u8]) -> SavedRemoteConfig {
    let bytes = fsutil::strip_bom(bytes);
    let Ok(document) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return SavedRemoteConfig::default();
    };
    let Some(remote) = document.get("remote") else {
        return SavedRemoteConfig::default();
    };
    let port = remote
        .get("port")
        .and_then(serde_json::Value::as_u64)
        .filter(|port| (1024..=65535).contains(port))
        .map(|port| port as u16)
        .unwrap_or(4580);
    let hosts = remote
        .get("hosts")
        .and_then(serde_json::Value::as_array)
        .map(|hosts| {
            hosts
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|host| !host.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    SavedRemoteConfig {
        enabled: remote
            .get("enabled")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        port,
        hosts,
        local_only: remote
            .get("local_only")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
    }
}

pub fn load_saved_runtime() -> SavedRemoteConfig {
    let bytes = std::fs::read(crate::config::config_dir().join("config.json")).unwrap_or_default();
    parse_saved_runtime(&bytes)
}

#[derive(Clone, Debug, Default)]
pub struct RuntimeUpdate {
    pub enabled: Option<bool>,
    pub port: Option<u16>,
    pub hosts: Option<Vec<String>>,
    pub local_only: Option<bool>,
}

// Request and response bodies stay local to the remote feature: model.rs is
// shared with the frontend contract and must not grow stub-only shapes.
#[derive(Debug, Default, Deserialize)]
pub struct PutRemoteBody {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub hosts: Option<Vec<String>>,
    #[serde(default)]
    pub local_only: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
pub struct ScopeBody {
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub learner: String,
}

#[derive(Debug, Default, Deserialize)]
pub struct PairBody {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Default, Deserialize)]
pub struct FunnelBody {
    #[serde(default)]
    pub on: bool,
}

#[derive(Debug, Serialize)]
pub struct GuestsResponse {
    pub guests: Vec<GuestInfo>,
    pub daily_ai: i64,
}

fn clock(inner: &RemoteInner) -> u64 {
    inner.clock_ms.unwrap_or_else(system_ms)
}

fn system_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

/// Whole-file replace through a temp file in the same directory, like Go's
/// `WriteFileAtomic`. No fsync: a crash may lose the last write, never corrupt it.
fn save(inner: &RemoteInner) -> Result<(), RemoteError> {
    let Some(path) = &inner.path else {
        return Ok(());
    };
    let file = SavedFile {
        schema_version: crate::schema::CURRENT_SCHEMA_VERSION,
        devices: inner.devices.iter().map(SavedDevice::from).collect(),
        invites: inner.invites.iter().map(SavedInvite::from).collect(),
    };
    let bytes = match serde_json::to_vec_pretty(&file) {
        Ok(bytes) => bytes,
        Err(error) => {
            warn!(?error, "cannot encode remote store");
            return Err(RemoteError::Store);
        }
    };
    if let Err(error) = fsutil::write_atomic(path, &bytes) {
        warn!(?error, "cannot write remote store");
        return Err(RemoteError::Store);
    }
    Ok(())
}

fn parse_saved_file(bytes: &[u8]) -> Result<(Vec<Device>, Vec<Invite>), String> {
    let bytes = fsutil::strip_bom(bytes);
    let document: Value =
        serde_json::from_slice(bytes).map_err(|e| format!("devices.json: {e}"))?;
    if let Err(err) = crate::schema::check_schema_version(Path::new("devices.json"), &document) {
        return Err(err.to_string());
    }
    let object = document
        .as_object()
        .ok_or("devices.json: expected a JSON object")?;
    let device_values = match object.get("devices") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items.iter().collect::<Vec<_>>(),
        Some(_) => return Err("devices.json: devices must be an array".to_owned()),
    };
    let invite_values = match object.get("invites") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items.iter().collect::<Vec<_>>(),
        Some(_) => return Err("devices.json: invites must be an array".to_owned()),
    };
    Ok((
        device_values
            .iter()
            .filter_map(|value| load_device(value))
            .collect(),
        invite_values
            .iter()
            .filter_map(|value| load_invite(value))
            .collect(),
    ))
}

fn load_device(value: &Value) -> Option<Device> {
    let saved: SavedDevice = serde_json::from_value(value.clone()).ok()?;
    if saved.id.is_empty()
        || saved.hash.is_empty()
        || !matches!(saved.scope.as_str(), SCOPE_READ | SCOPE_STUDY | SCOPE_GUEST)
    {
        return None;
    }
    Some(Device {
        id: saved.id,
        name: saved.name,
        scope: saved.scope,
        created_ms: timeutil::parse_rfc3339_u64_ms(&saved.created)?,
        last_seen_ms: timeutil::parse_rfc3339_u64_ms(&saved.last_seen)?,
        last_ip: saved.last_ip.filter(|ip| !ip.is_empty()),
        user_agent: saved.user_agent.filter(|user_agent| !user_agent.is_empty()),
        learner: saved.learner.filter(|learner| valid_learner(learner)),
        hash: saved.hash,
    })
}

fn load_invite(value: &Value) -> Option<Invite> {
    let saved: SavedInvite = serde_json::from_value(value.clone()).ok()?;
    if saved.id.is_empty()
        || saved.hash.is_empty()
        || !matches!(saved.scope.as_str(), SCOPE_READ | SCOPE_STUDY | SCOPE_GUEST)
    {
        return None;
    }
    Some(Invite {
        id: saved.id,
        scope: saved.scope,
        learner: saved.learner.filter(|learner| valid_learner(learner)),
        created_ms: timeutil::parse_rfc3339_u64_ms(&saved.created)?,
        expires_ms: timeutil::parse_rfc3339_u64_ms(&saved.expires)?,
        hash: saved.hash,
    })
}

fn hash_secret(secret: &str) -> String {
    fsutil::sha256_hex(secret.as_bytes())
}

fn constant_eq(left: &str, right: &str) -> bool {
    bool::from(left.as_bytes().ct_eq(right.as_bytes()))
}

/// OS randomness, matching Go's `rand.Read`; no CSPRNG is hand-rolled here.
fn fill_random(bytes: &mut [u8]) -> Result<(), RemoteError> {
    getrandom::fill(bytes).map_err(|error| {
        warn!(?error, "OS CSPRNG failed");
        RemoteError::Entropy
    })
}

/// Go's auto guest id: six random bytes as lowercase hex (a valid learner id).
fn random_learner_id(_inner: &mut RemoteInner) -> Result<String, RemoteError> {
    let mut bytes = [0u8; 6];
    fill_random(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn random_token(_inner: &mut RemoteInner, length: usize) -> Result<String, RemoteError> {
    let mut bytes = vec![0u8; length];
    fill_random(&mut bytes)?;
    Ok(base64_url(&bytes))
}

fn next_code(inner: &mut RemoteInner) -> Result<String, RemoteError> {
    if let Some(code) = inner.codes.pop_front() {
        return Ok(code);
    }
    // Go encodes 16 random bytes as lowercase base32 without padding: 26 chars.
    let mut bytes = [0u8; 16];
    fill_random(&mut bytes)?;
    Ok(base32_lower(&bytes))
}

fn base32_lower(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    let mut out = String::with_capacity((bytes.len() * 8).div_ceil(5));
    let (mut bits, mut count) = (0u32, 0u8);
    for byte in bytes {
        bits = (bits << 8) | u32::from(*byte);
        count += 8;
        while count >= 5 {
            count -= 5;
            out.push(ALPHABET[((bits >> count) & 31) as usize] as char);
        }
    }
    if count > 0 {
        out.push(ALPHABET[((bits << (5 - count)) & 31) as usize] as char);
    }
    out
}

fn base64_url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn normalize_scope(scope: &str) -> String {
    if matches!(scope, SCOPE_READ | SCOPE_STUDY | SCOPE_GUEST) {
        scope.to_owned()
    } else {
        SCOPE_STUDY.to_owned()
    }
}

fn guest_data_dir(learner: &str) -> PathBuf {
    crate::config::config_dir().join("guests").join(learner)
}

/// Valid guest folders under `<config>/guests`, even with no paired device.
fn guest_data_dirs() -> Vec<String> {
    let Ok(entries) = fs::read_dir(crate::config::config_dir().join("guests")) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            if !entry.file_type().ok()?.is_dir() {
                return None;
            }
            let name = entry.file_name().into_string().ok()?;
            valid_learner(&name).then_some(name)
        })
        .collect()
}

/// Guest learner ids become folder names, so match Go's anchored regex.
pub fn valid_learner(id: &str) -> bool {
    let bytes = id.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes[1..]
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
}

fn clean_name(name: &str, user_agent: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .filter(|ch| *ch >= ' ' && *ch != '\u{7f}')
        .collect();
    let trimmed = cleaned.trim();
    if !trimmed.is_empty() {
        return trimmed.chars().take(40).collect();
    }
    if user_agent.contains("iPhone") {
        "iPhone".to_owned()
    } else if user_agent.contains("iPad") {
        "iPad".to_owned()
    } else if user_agent.contains("Android") {
        "Android phone".to_owned()
    } else {
        "Device".to_owned()
    }
}

fn prune_invites(inner: &mut RemoteInner) {
    let now = clock(inner);
    inner.invites.retain(|invite| invite.expires_ms > now);
}

#[cfg(test)]
mod nic_tests {
    use super::*;

    #[test]
    fn physical_hint_and_os_collect_work() {
        assert!(physical_hint("Wi-Fi"));
        assert!(physical_hint("wlp2s0"));
        assert!(physical_hint("Ethernet 2"));
        assert!(!physical_hint("tailscale0"));
        assert!(virtual_interface("vEthernet (WSL)"));

        let snap = OsSnapshot::collect();
        for entry in &snap.interfaces {
            assert!(!entry.ip.is_empty());
        }
    }
}
