//! In-memory remote pairing/invite/guest state.
//!
//! The Go app keeps this in `<config dir>/devices.json` and detects Tailscale.
//! This port stores only hashes in memory; `api::listener` mounts the same
//! routes on an optional second listener. There is still no devices.json,
//! Tailscale CLI, funnel detection or forwarded-IP trust.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

const SCOPE_READ: &str = "read";
const SCOPE_STUDY: &str = "study";
const SCOPE_GUEST: &str = "guest";

const PAIRING_TTL_MS: u64 = 5 * 60 * 1000;
const INVITE_TTL_MS: u64 = 7 * 24 * 60 * 60 * 1000;
const IDLE_EXPIRY_MS: u64 = 30 * 24 * 60 * 60 * 1000;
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

#[derive(Debug, Default)]
struct RemoteInner {
    runtime: TestRemoteRuntime,
    devices: Vec<Device>,
    pairing: Option<ActivePairing>,
    invites: Vec<Invite>,
    guests: BTreeMap<String, (i64, bool)>,
    // "" is the PC's own network; "guest" is the public funnel address.
    failures: BTreeMap<String, Vec<u64>>,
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
        prune_invites(&mut inner);
        let runtime = &inner.runtime;
        let lan = effective_bind_for(&runtime.bind, runtime.local_only).is_empty();
        RemoteStatus {
            enabled: runtime.enabled,
            running: runtime.enabled,
            port: runtime.port,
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
        self.lock().pairing = None;
    }

    pub fn new_invite(&self, scope: &str, learner: &str) -> Result<NewInvite, RemoteError> {
        let mut inner = self.lock();
        if !inner.runtime.enabled {
            return Err(RemoteError::Off);
        }
        let scope = normalize_scope(scope);
        let learner = (scope == SCOPE_GUEST && valid_learner(learner)).then(|| learner.to_owned());
        prune_invites(&mut inner);
        if inner.invites.len() >= MAX_INVITES {
            return Err(RemoteError::TooManyInvites);
        }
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
        Ok(NewInvite { info, code })
    }

    pub fn revoke_invite(&self, id: &str) -> bool {
        let mut inner = self.lock();
        let before = inner.invites.len();
        inner.invites.retain(|invite| invite.id != id);
        inner.invites.len() != before
    }

    fn revoke_invites_for(&self, learner: &str) {
        let mut inner = self.lock();
        inner
            .invites
            .retain(|invite| invite.learner.as_deref() != Some(learner));
    }

    pub fn revoke_device(&self, id: &str) -> bool {
        let mut inner = self.lock();
        let before = inner.devices.len();
        inner.devices.retain(|device| device.id != id);
        inner.devices.len() != before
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

        inner
            .devices
            .retain(|device| now.abs_diff(device.last_seen_ms) < IDLE_EXPIRY_MS);
        if inner.devices.len() >= MAX_DEVICES {
            return Err(RemoteError::Full);
        }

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
        if let Some(index) = invite_index {
            inner.invites.remove(index);
        } else {
            inner.pairing = None;
        }
        Ok((public, format!("{id}.{secret}")))
    }

    /// Verify a cookie value and refresh its last seen time.
    pub fn authenticate(&self, cookie: &str, ip: &str) -> Option<DeviceInfo> {
        let (id, secret) = cookie.split_once('.')?;
        if id.is_empty() || secret.is_empty() {
            return None;
        }
        let mut inner = self.lock();
        let now = clock(&inner);
        let hash = hash_secret(secret);
        let index = inner.devices.iter().position(|device| device.id == id)?;
        if !constant_eq(&hash, &inner.devices[index].hash) {
            return None;
        }
        if now.abs_diff(inner.devices[index].last_seen_ms) >= IDLE_EXPIRY_MS {
            inner.devices.remove(index);
            return None;
        }
        let device = &mut inner.devices[index];
        device.last_seen_ms = now;
        if !ip.is_empty() {
            device.last_ip = Some(ip.to_owned());
        }
        Some(device.public())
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

    pub fn delete_guest(&self, learner: &str) -> bool {
        let existed = {
            let inner = self.lock();
            inner.guests.contains_key(learner)
                || inner.devices.iter().any(|device| {
                    device.scope == SCOPE_GUEST && device.learner.as_deref() == Some(learner)
                })
        };
        if !existed {
            return false;
        }
        {
            let mut inner = self.lock();
            inner.devices.retain(|device| {
                device.scope != SCOPE_GUEST || device.learner.as_deref() != Some(learner)
            });
            inner.guests.remove(learner);
        }
        self.revoke_invites_for(learner);
        true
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

/// RFC3339 UTC timestamp, built from `std` because the crate has no date dependency.
fn iso(ms: u64) -> String {
    let secs = ms / 1000;
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let is_leap = |year: u64| {
        year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
    };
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
