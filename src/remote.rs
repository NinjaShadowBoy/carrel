//! Remote pairing/invite/guest state, persisted as `<config dir>/devices.json`.
//!
//! Only secret hashes are written; pairing QR codes stay in memory. There is
//! still no Tailscale CLI, funnel detection or forwarded-IP trust.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};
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

/// Zero-valued in this build: no CLI detection and no funnel are performed.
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
}

impl Device {
    fn public(&self) -> DeviceInfo {
        DeviceInfo {
            id: self.id.clone(),
            name: self.name.clone(),
            scope: self.scope.clone(),
            created: iso(self.created_ms),
            last_seen: iso(self.last_seen_ms),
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
            created: iso(device.created_ms),
            last_seen: iso(device.last_seen_ms),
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
            created: iso(self.created_ms),
            expires: iso(self.expires_ms),
        }
    }
}

impl From<&Invite> for SavedInvite {
    fn from(invite: &Invite) -> Self {
        Self {
            id: invite.id.clone(),
            scope: invite.scope.clone(),
            learner: invite.learner.clone(),
            created: iso(invite.created_ms),
            expires: iso(invite.expires_ms),
            hash: invite.hash.clone(),
        }
    }
}

#[derive(Clone, Debug, Default)]
struct RemoteInner {
    runtime: TestRemoteRuntime,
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
    seq: u64,
}

/// Shared, injectable state behind `Extension<Arc<RemoteState>>`.
#[derive(Debug, Default)]
pub struct RemoteState {
    inner: Mutex<RemoteInner>,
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

    pub fn status(&self) -> RemoteStatus {
        let mut inner = self.lock();
        let before = inner.invites.clone();
        prune_invites(&mut inner);
        if before.len() != inner.invites.len()
            && let Err(error) = save(&inner)
        {
            inner.invites = before;
            warn!(?error, "cannot persist expired invite pruning");
        }
        let runtime = &inner.runtime;
        let lan = effective_bind_for(&runtime.bind, runtime.local_only).is_empty();
        RemoteStatus {
            enabled: runtime.enabled,
            running: runtime.enabled,
            port: runtime.port,
            error: inner.error.clone(),
            local_only: runtime.local_only,
            lan,
            hosts: runtime.hosts.clone(),
            addresses: Vec::new(),
            tailscale: TailscaleStatus::default(),
            devices: {
                let mut devices: Vec<DeviceInfo> =
                    inner.devices.iter().map(Device::public).collect();
                devices.sort_by(|a, b| b.last_seen.cmp(&a.last_seen));
                devices
            },
            invites: {
                let mut invites: Vec<InviteInfo> =
                    inner.invites.iter().map(Invite::public).collect();
                invites.sort_by(|a, b| b.created.cmp(&a.created));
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
        let code = next_code(&mut inner);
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
            expires: iso(expires_ms),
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
        let code = next_code(&mut inner);
        let now = clock(&inner);
        let invite = Invite {
            id: random_token(&mut inner, 12),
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
        recent.retain(|at| now.abs_diff(*at) < FAILURE_WINDOW_MS);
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
            .retain(|device| now.abs_diff(device.last_seen_ms) < IDLE_EXPIRY_MS);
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
        let id = random_token(&mut inner, 12);
        let secret = random_token(&mut inner, 64);
        if scope == SCOPE_GUEST && learner.is_none() {
            learner = Some(format!("g-{}", random_token(&mut inner, 12)));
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
        if now.abs_diff(inner.devices[index].last_seen_ms) >= IDLE_EXPIRY_MS {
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
        if previous_saved.is_none_or(|at| now.abs_diff(at) >= SEEN_EVERY_MS) {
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
        for device in &inner.devices {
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
        out.into_values().collect()
    }

    pub fn delete_guest(&self, learner: &str) -> Result<bool, RemoteError> {
        let mut inner = self.lock();
        Self::store_ok(&inner)?;
        let existed = inner.guests.contains_key(learner)
            || inner.devices.iter().any(|device| {
                device.scope == SCOPE_GUEST && device.learner.as_deref() == Some(learner)
            });
        if !existed {
            return Ok(false);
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
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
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
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if let Err(error) = fs::create_dir_all(parent) {
        warn!(?error, "cannot create remote store directory");
        return Err(RemoteError::Store);
    }
    let file = SavedFile {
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
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("devices.json");
    let temp = parent.join(format!(
        ".{name}.{}.{}.tmp",
        std::process::id(),
        system_ms()
    ));
    if let Err(error) = fs::write(&temp, &bytes).and_then(|()| fs::rename(&temp, path)) {
        let _ = fs::remove_file(&temp);
        warn!(?error, "cannot write remote store");
        return Err(RemoteError::Store);
    }
    Ok(())
}

fn parse_saved_file(bytes: &[u8]) -> Result<(Vec<Device>, Vec<Invite>), String> {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let document: Value =
        serde_json::from_slice(bytes).map_err(|e| format!("devices.json: {e}"))?;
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
        created_ms: parse_iso_ms(&saved.created)?,
        last_seen_ms: parse_iso_ms(&saved.last_seen)?,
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
        created_ms: parse_iso_ms(&saved.created)?,
        expires_ms: parse_iso_ms(&saved.expires)?,
        hash: saved.hash,
    })
}

/// RFC3339 timestamp to Unix milliseconds; invalid or pre-1970 records are dropped.
fn parse_iso_ms(value: &str) -> Option<u64> {
    let bytes = value.as_bytes();
    if bytes.len() < 20
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let number = |from: usize, to: usize| -> Option<u64> {
        value.get(from..to)?.bytes().try_fold(0u64, |acc, byte| {
            byte.is_ascii_digit()
                .then(|| acc * 10 + u64::from(byte - b'0'))
        })
    };
    let year = number(0, 4)?;
    let month = number(5, 7)?;
    let day = number(8, 10)?;
    let hour = number(11, 13)?;
    let minute = number(14, 16)?;
    let second = number(17, 19)?;
    if year < 1970 || !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let days_in_month = [
        31,
        if is_leap(year) { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if day == 0 || day > days_in_month[(month - 1) as usize] {
        return None;
    }
    let mut index = 19;
    let mut millis = 0u64;
    if bytes.get(index) == Some(&b'.') {
        index += 1;
        let start = index;
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
        if index == start {
            return None;
        }
        let end = (start + 3).min(index);
        let fraction = number(start, end)?;
        millis = fraction * 10u64.pow(3 - (end - start) as u32);
    }
    let offset = match value.get(index..)? {
        "Z" => 0,
        rest if rest.len() == 6
            && matches!(rest.as_bytes()[0], b'+' | b'-')
            && rest.as_bytes()[3] == b':' =>
        {
            let hours = number(index + 1, index + 3)? as i64;
            let minutes = number(index + 4, index + 6)? as i64;
            if hours > 23 || minutes > 59 {
                return None;
            }
            let sign = if rest.as_bytes()[0] == b'-' { -1 } else { 1 };
            sign * (hours * 3600 + minutes * 60)
        }
        _ => return None,
    };
    let mut days = 0u64;
    for year_before in 1970..year {
        days += if is_leap(year_before) { 366 } else { 365 };
    }
    for month_before in 1..month {
        days += days_in_month[(month_before - 1) as usize];
    }
    days += day - 1;
    let seconds = (days * 86_400 + hour * 3600 + minute * 60 + second) as i64 - offset;
    u64::try_from(seconds)
        .ok()
        .map(|secs| secs.saturating_mul(1000).saturating_add(millis))
}

fn is_leap(year: u64) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

/// RFC3339 UTC timestamp, built from `std` because the crate has no date dependency.
fn iso(ms: u64) -> String {
    let secs = ms / 1000;
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let (mut year, mut day) = (1970_u64, days);
    loop {
        let length = if is_leap(year) { 366 } else { 365 };
        if day < length {
            break;
        }
        day -= length;
        year += 1;
    }
    let february = if is_leap(year) { 29 } else { 28 };
    let months = [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut month = 0;
    while day >= months[month] {
        day -= months[month];
        month += 1;
    }
    format!(
        "{year:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        month + 1,
        day + 1,
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

fn hash_secret(secret: &str) -> String {
    Sha256::digest(secret.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn constant_eq(left: &str, right: &str) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.bytes()
        .zip(right.bytes())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

fn random_token(inner: &mut RemoteInner, length: usize) -> String {
    inner.seq += 1;
    let seed = format!("{}:{}", system_ms(), inner.seq);
    Sha256::digest(seed.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>()
        .chars()
        .take(length)
        .collect()
}

fn next_code(inner: &mut RemoteInner) -> String {
    if let Some(code) = inner.codes.pop_front() {
        return code;
    }
    inner.seq += 1;
    const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    let seed = format!("code:{}:{}", system_ms(), inner.seq);
    Sha256::digest(seed.as_bytes())
        .iter()
        .take(26)
        .map(|byte| ALPHABET[(byte & 31) as usize] as char)
        .collect()
}

fn normalize_scope(scope: &str) -> String {
    if matches!(scope, SCOPE_READ | SCOPE_STUDY | SCOPE_GUEST) {
        scope.to_owned()
    } else {
        SCOPE_STUDY.to_owned()
    }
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
