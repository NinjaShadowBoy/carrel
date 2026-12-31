//! Free OpenCode models and Carrel's managed copy of the CLI.

use crate::config::config_dir;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const OPENCODE_FREE: [(&str, &[&str]); 3] = [
    (
        "fast",
        &[
            "opencode/deepseek-v4.1-flash-free",
            "opencode/hy4-flash-free",
            "opencode/big-pickle",
        ],
    ),
    (
        "balanced",
        &[
            "opencode/big-pickle",
            "opencode/deepseek-v4.1-flash-free",
            "opencode/hy4-flash-free",
        ],
    ),
    (
        "deep",
        &[
            "opencode/big-pickle",
            "opencode/deepseek-v4.1-flash-free",
            "opencode/hy4-flash-free",
        ],
    ),
];

pub fn free_models(tier: &str) -> Vec<String> {
    let models = OPENCODE_FREE
        .iter()
        .find(|(name, _)| *name == tier)
        .map_or(OPENCODE_FREE[1].1, |(_, models)| *models);
    models.iter().map(|model| (*model).to_owned()).collect()
}

pub fn is_free_model(model: &str) -> bool {
    model.starts_with("opencode/") && (model.ends_with("-free") || model == "opencode/big-pickle")
}

pub fn free_first(models: &[String]) -> Vec<String> {
    let (mut free, mut rest) = (Vec::new(), Vec::new());
    for model in models {
        if is_free_model(model) {
            free.push(model.clone());
        } else {
            rest.push(model.clone());
        }
    }
    free.extend(rest);
    free
}

const MODEL_CACHE_TTL: Duration = Duration::from_secs(30 * 60);
const LIVE_MODELS_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct BinFingerprint {
    path: String,
    size: u64,
    mtime_secs: u64,
}

#[derive(Clone, Debug)]
struct CachedModels {
    fetched_at: Instant,
    bin: Option<BinFingerprint>,
    models: Vec<String>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
struct DiskModelEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bin: Option<BinFingerprint>,
    #[serde(default)]
    updated_at_secs: u64,
    #[serde(default)]
    models: Vec<String>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
struct DiskModelCache {
    #[serde(default)]
    providers: BTreeMap<String, DiskModelEntry>,
}

type ModelCacheMap = HashMap<String, CachedModels>;

fn model_cache() -> &'static std::sync::Mutex<ModelCacheMap> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<ModelCacheMap>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

fn disk_cache_lock() -> &'static std::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn bin_fingerprint(bin: &Path) -> Option<BinFingerprint> {
    let meta = std::fs::metadata(bin).ok()?;
    let mtime_secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    Some(BinFingerprint {
        path: bin.to_string_lossy().into_owned(),
        size: meta.len(),
        mtime_secs,
    })
}

fn fingerprints_match(current: Option<&BinFingerprint>, saved: Option<&BinFingerprint>) -> bool {
    match (current, saved) {
        (Some(cur), Some(old)) => cur == old,
        // Without a live binary stat (e.g. cold lookup), accept the cached entry.
        (None, _) => true,
        // Binary exists now, but cached entry has no fingerprint: require refresh unless stale allowed.
        (Some(_), None) => false,
    }
}

fn models_cache_path() -> PathBuf {
    config_dir().join("models-cache.json")
}

fn load_disk_cache_from(path: &Path) -> DiskModelCache {
    let Ok(bytes) = std::fs::read(path) else {
        return DiskModelCache::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn save_disk_cache_to(path: &Path, cache: &DiskModelCache) {
    if let Ok(bytes) = serde_json::to_vec_pretty(cache)
        && let Err(error) = crate::fsutil::write_atomic(path, &bytes)
    {
        tracing::debug!(
            path = %path.display(),
            error = %error,
            "failed to persist provider model cache"
        );
    }
}

fn record_disk_models_in(path: &Path, id: &str, bin: Option<BinFingerprint>, models: &[String]) {
    let _guard = disk_cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut disk = load_disk_cache_from(path);
    disk.providers.insert(
        id.to_owned(),
        DiskModelEntry {
            bin,
            updated_at_secs: now_unix_secs(),
            models: models.to_vec(),
        },
    );
    save_disk_cache_to(path, &disk);
}

fn disk_models_from(
    path: &Path,
    id: &str,
    current_bin: Option<&BinFingerprint>,
    allow_stale: bool,
) -> Option<(Vec<String>, Option<BinFingerprint>, bool)> {
    let disk = load_disk_cache_from(path);
    let entry = disk.providers.get(id)?;
    if entry.models.is_empty() {
        return None;
    }
    let same_bin = fingerprints_match(current_bin, entry.bin.as_ref());
    let age_secs = now_unix_secs().saturating_sub(entry.updated_at_secs);
    let fresh = same_bin && age_secs < MODEL_CACHE_TTL.as_secs();
    if fresh || allow_stale {
        Some((entry.models.clone(), entry.bin.clone(), fresh))
    } else {
        None
    }
}

/// Returns the cached live model list for `id` (checking memory first, then
/// `<config>/models-cache.json`), optionally accepting stale/previous-binary
/// entries for instant cold-start display or offline fallback.
pub fn cached_live_models_for(
    id: &str,
    bin: Option<&Path>,
    allow_stale: bool,
) -> Option<Vec<String>> {
    let current_fp = bin.and_then(bin_fingerprint);
    {
        let guard = model_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.get(id)
            && !entry.models.is_empty()
        {
            let same_bin = fingerprints_match(current_fp.as_ref(), entry.bin.as_ref());
            let fresh = same_bin && entry.fetched_at.elapsed() < MODEL_CACHE_TTL;
            if fresh || allow_stale {
                return Some(entry.models.clone());
            }
        }
    }
    let path = models_cache_path();
    let (models, saved_fp, fresh) = disk_models_from(&path, id, current_fp.as_ref(), allow_stale)?;
    if fresh {
        model_cache()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                id.to_owned(),
                CachedModels {
                    fetched_at: Instant::now(),
                    bin: saved_fp,
                    models: models.clone(),
                },
            );
    }
    Some(models)
}

/// Returns the cached live model list for `id` if it is still fresh (< 30 min),
/// without spawning any subprocess.
pub fn cached_live_models(id: &str) -> Option<Vec<String>> {
    cached_live_models_for(id, None, false)
}

/// Pure parser for `<provider> models` stdout, keeping parsing testable offline.
pub fn parse_live_models(id: &str, raw_stdout: &str) -> Vec<String> {
    let text = super::fallback::strip_ansi(raw_stdout);
    let mut list = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let fields: Vec<&str> = trimmed.split_whitespace().collect();
        if fields.is_empty()
            || fields[0].ends_with("...")
            || trimmed.ends_with(':')
            || trimmed.starts_with("---")
            || matches!(fields[0], "Fetching" | "Loading" | "Usage" | "Usage:")
        {
            continue;
        }
        if id == "opencode" && !fields[0].contains('/') {
            continue;
        }
        let model = fields[0].to_owned();
        if seen.insert(model.clone()) {
            list.push(model);
        }
    }
    if list.is_empty() {
        return Vec::new();
    }
    if id == "opencode" {
        free_first(&list)
    } else {
        list
    }
}

/// Runs a short metadata command of a provider CLI and stops it at `timeout`.
/// The outer error means it could not start; the flag means it timed out.
fn run_probe(
    id: &str,
    bin: &Path,
    args: &[&str],
    timeout: Duration,
) -> std::io::Result<(std::io::Result<std::process::Output>, bool)> {
    use std::process::{Command, Stdio};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    let mut cmd = Command::new(bin);
    cmd.args(args)
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    super::run::apply_managed_env(&mut cmd, id, bin);
    crate::procutil::hide_window(&mut cmd);
    crate::procutil::configure_process_group(&mut cmd);
    let child = cmd.spawn()?;
    let pid = child.id();
    let done = Arc::new(AtomicBool::new(false));
    let timed_out = Arc::new(AtomicBool::new(false));
    let done_bg = Arc::clone(&done);
    let timed_out_bg = Arc::clone(&timed_out);
    std::thread::spawn(move || {
        let deadline = Instant::now() + timeout;
        while !done_bg.load(Ordering::Relaxed) {
            let now = Instant::now();
            if now >= deadline {
                timed_out_bg.store(true, Ordering::Relaxed);
                super::run::kill_tree(pid);
                break;
            }
            std::thread::sleep((deadline - now).min(Duration::from_millis(150)));
        }
    });
    let output = child.wait_with_output();
    done.store(true, Ordering::Relaxed);
    Ok((output, timed_out.load(Ordering::Relaxed)))
}

const HELP_TIMEOUT: Duration = Duration::from_secs(10);

/// The flag that keeps a run apart from the user's own OpenCode. Version 2
/// hands work to a shared background service unless `--standalone` starts a
/// private one: only a private server sees Carrel's environment and stops
/// with the job. Version 1 has `--pure` (no user plugins) instead. An unknown
/// flag ends the run, so the CLI's own help decides; the answer is kept until
/// the binary changes.
pub fn isolation_flag(bin: &Path) -> Option<&'static str> {
    type Known = std::sync::Mutex<Vec<(BinFingerprint, Option<&'static str>)>>;
    static KNOWN: Known = std::sync::Mutex::new(Vec::new());

    let fingerprint = bin_fingerprint(bin)?;
    let known = |list: &[(BinFingerprint, Option<&'static str>)]| {
        list.iter()
            .find(|(fp, _)| *fp == fingerprint)
            .map(|(_, flag)| *flag)
    };
    if let Some(flag) = known(&KNOWN.lock().unwrap_or_else(|e| e.into_inner())) {
        return flag;
    }
    let help = match run_probe("opencode", bin, &["run", "--help"], HELP_TIMEOUT) {
        Ok((Ok(out), false)) if out.status.success() => {
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&out.stderr));
            text
        }
        _ => {
            tracing::warn!(bin = %bin.display(), "could not read OpenCode's options");
            return None;
        }
    };
    let flag = isolation_flag_in(&help);
    KNOWN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((fingerprint, flag));
    flag
}

fn isolation_flag_in(help: &str) -> Option<&'static str> {
    ["--standalone", "--pure"].into_iter().find(|flag| {
        help.lines()
            .any(|line| line.split_whitespace().next() == Some(*flag))
    })
}

/// Port of Go's `liveModels`: queries a provider CLI for its live model list
/// with a 30-minute memory+disk cache and a 20-second timeout. When `force` is
/// true, skips the cache so newly added provider/CLI models show up immediately;
/// on transient CLI failure (e.g. offline), falls back to the last known live
/// catalog instead of returning an empty list.
pub fn live_models_with_options(id: &str, bin: &Path, force: bool) -> Vec<String> {
    if !force && let Some(list) = cached_live_models_for(id, Some(bin), false) {
        return list;
    }

    let mut args: Vec<&str> = match id {
        "opencode" | "antigravity" | "kilo" | "cursor" => vec!["models"],
        "kiro" => vec!["chat", "--list-models", "--format", "json"],
        _ => return Vec::new(),
    };
    if id == "opencode" {
        args.extend(isolation_flag(bin));
    }
    let started = Instant::now();
    let (output, timed_out) = match run_probe(id, bin, &args, LIVE_MODELS_TIMEOUT) {
        Ok(done) => done,
        Err(error) => {
            tracing::warn!(
                provider = id,
                bin = %bin.display(),
                error = %error,
                "failed to spawn provider CLI for model discovery"
            );
            return fallback_cached_models(id, bin);
        }
    };
    let elapsed_ms = started.elapsed().as_millis() as u64;
    let out = match output {
        Ok(out) => out,
        Err(error) => {
            tracing::warn!(
                provider = id,
                bin = %bin.display(),
                elapsed_ms,
                error = %error,
                "failed waiting for provider model discovery"
            );
            return fallback_cached_models(id, bin);
        }
    };
    if timed_out || !out.status.success() {
        let stderr_preview: String =
            super::fallback::strip_ansi(&String::from_utf8_lossy(&out.stderr))
                .trim()
                .chars()
                .take(240)
                .collect();
        tracing::warn!(
            provider = id,
            bin = %bin.display(),
            elapsed_ms,
            timed_out,
            status = %out.status,
            stderr = %stderr_preview,
            "provider live model discovery failed"
        );
        return fallback_cached_models(id, bin);
    }
    let list = parse_live_models(id, &String::from_utf8_lossy(&out.stdout));
    if list.is_empty() {
        tracing::warn!(
            provider = id,
            bin = %bin.display(),
            elapsed_ms,
            stdout_bytes = out.stdout.len(),
            "provider live model discovery returned no parseable models"
        );
        return fallback_cached_models(id, bin);
    }
    let fp = bin_fingerprint(bin);
    model_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(
            id.to_owned(),
            CachedModels {
                fetched_at: Instant::now(),
                bin: fp.clone(),
                models: list.clone(),
            },
        );
    record_disk_models_in(&models_cache_path(), id, fp, &list);
    tracing::debug!(
        provider = id,
        count = list.len(),
        elapsed_ms,
        "discovered live provider models"
    );
    list
}

fn fallback_cached_models(id: &str, bin: &Path) -> Vec<String> {
    if let Some(prev) = cached_live_models_for(id, Some(bin), true)
        && !prev.is_empty()
    {
        tracing::info!(
            provider = id,
            count = prev.len(),
            "reusing last known live models after CLI probe failure"
        );
        return prev;
    }
    Vec::new()
}

/// Port of Go's `liveModels`: queries a provider CLI for its live model list
/// with a 30-minute cache and a 20-second timeout.
pub fn live_models(id: &str, bin: &Path) -> Vec<String> {
    live_models_with_options(id, bin, false)
}

/// Drops the cached live model list for `id` (e.g. after installing/updating a CLI).
pub fn forget_models(id: &str) {
    model_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(id);
    let path = models_cache_path();
    if path.is_file() {
        let _guard = disk_cache_lock().lock().unwrap_or_else(|e| e.into_inner());
        let mut disk = load_disk_cache_from(&path);
        if disk.providers.remove(id).is_some() {
            save_disk_cache_to(&path, &disk);
        }
    }
}

/// Port of Go's `PickOpenCodeModel`: returns `want` if OpenCode offers it and
/// it is not exhausted; otherwise picks the next offered free model for `tier`.
pub fn pick_model(bin: &Path, want: &str, tier: &str) -> String {
    if bin.as_os_str().is_empty() {
        return want.to_owned();
    }
    let list = live_models("opencode", bin);
    pick_model_from_list(&list, want, tier)
}

pub fn pick_model_from_list(list: &[String], want: &str, tier: &str) -> String {
    if list.is_empty() {
        return want.to_owned();
    }
    let has = |m: &str| list.iter().any(|item| item == m);
    if !want.is_empty() && has(want) && !super::fallback::model_exhausted("opencode", want) {
        return want.to_owned();
    }
    for m in free_models(tier) {
        if has(&m) && !super::fallback::model_exhausted("opencode", &m) {
            return m;
        }
    }
    for m in list {
        if is_free_model(m) && !super::fallback::model_exhausted("opencode", m) {
            return m.clone();
        }
    }
    want.to_owned()
}

/// Port of Go's `NextOpenCodeFree`: picks the next untried, non-exhausted free
/// model offered by OpenCode.
pub fn next_free(
    bin: &Path,
    tier: &str,
    tried: &std::collections::HashSet<String>,
) -> Option<String> {
    let list = live_models("opencode", bin);
    let mut cands = free_models(tier);
    for t in ["balanced", "fast", "deep"] {
        cands.extend(free_models(t));
    }
    for m in &list {
        if is_free_model(m) {
            cands.push(m.clone());
        }
    }
    cands.into_iter().find(|m| {
        !tried.contains(m)
            && !super::fallback::model_exhausted("opencode", m)
            && (list.is_empty() || list.iter().any(|offered| offered == m))
    })
}

/// Carrel's own managed copy of a CLI tool, when installed under
/// `<config>/tools/<id>/bin/<id>[.exe]`.
pub fn managed_path_for(id: &str) -> Option<PathBuf> {
    if !crate::fsutil::valid_name(id) {
        return None;
    }
    let name = if cfg!(windows) {
        format!("{id}.exe")
    } else {
        id.to_owned()
    };
    Some(config_dir().join("tools").join(id).join("bin").join(name))
}

/// Carrel's own OpenCode, when installed, lives under `<config>/tools/opencode`.
pub fn managed_path() -> Option<PathBuf> {
    managed_path_for("opencode")
}

pub fn is_managed(bin: &Path) -> bool {
    is_managed_for("opencode", bin)
}

pub fn is_managed_for(id: &str, bin: &Path) -> bool {
    managed_path_for(id).is_some_and(|managed| paths_equal(bin, &managed))
}

pub(crate) fn paths_equal(left: &Path, right: &Path) -> bool {
    match (left.canonicalize(), right.canonicalize()) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
    }
}

#[cfg(test)]
mod tests {
    use super::{cached_live_models, forget_models, free_models, is_free_model, parse_live_models};

    #[test]
    fn free_models_are_tiered_and_recognised() {
        assert_eq!(free_models("fast")[0], "opencode/deepseek-v4.1-flash-free");
        assert_eq!(free_models("balanced")[0], "opencode/big-pickle");
        assert_eq!(free_models("deep")[0], "opencode/big-pickle");
        assert!(is_free_model("opencode/deepseek-v4.1-flash-free"));
        assert!(is_free_model("opencode/big-pickle"));
        assert!(!is_free_model("gpt-4.1"));
    }

    #[test]
    fn isolation_flag_follows_the_installed_version() {
        let v2 = "GLOBAL FLAGS\n  --print-logs   Print logs to stderr (server logs require --standalone)\n  --standalone   Run with a private server\n";
        let v1 = "Options:\n      --print-logs  print logs to stderr\n      --pure        run without external plugins\n";
        let none = "  --print-logs  Print logs (server logs require --standalone)\n";
        assert_eq!(super::isolation_flag_in(v2), Some("--standalone"));
        assert_eq!(super::isolation_flag_in(v1), Some("--pure"));
        assert_eq!(super::isolation_flag_in(none), None);
        assert_eq!(
            super::isolation_flag(std::path::Path::new("/nonexistent/opencode")),
            None
        );
    }

    #[test]
    fn parses_live_models_for_opencode() {
        let oc_out = "Available models:\nopenai/gpt-5\nopencode/glm-5.3-flash-free\n";
        assert_eq!(
            parse_live_models("opencode", oc_out),
            vec!["opencode/glm-5.3-flash-free", "openai/gpt-5"]
        );
    }

    #[test]
    fn forget_models_clears_cached_entry() {
        let key = "__test_provider_cache__";
        super::model_cache().lock().unwrap().insert(
            key.to_owned(),
            super::CachedModels {
                fetched_at: std::time::Instant::now(),
                bin: None,
                models: vec!["m1".into()],
            },
        );
        assert_eq!(cached_live_models(key), Some(vec!["m1".to_owned()]));
        forget_models(key);
        assert_eq!(cached_live_models(key), None);
    }

    #[test]
    fn disk_model_cache_persists_and_invalidates_on_binary_change() {
        let tmp = tempfile::tempdir().unwrap();
        let cache_file = tmp.path().join("models-cache.json");
        let fake_bin = tmp.path().join("opencode");
        std::fs::write(&fake_bin, b"v1").unwrap();
        let fp1 = super::bin_fingerprint(&fake_bin);
        let models = vec![
            "opencode/glm-5.3-flash-free".to_owned(),
            "opencode/deepseek-v4.1-flash-free".to_owned(),
        ];
        super::record_disk_models_in(&cache_file, "opencode", fp1.clone(), &models);

        let hit = super::disk_models_from(&cache_file, "opencode", fp1.as_ref(), false);
        assert_eq!(hit.as_ref().map(|(m, _, f)| (m, *f)), Some((&models, true)));

        // Binary size changes -> fresh lookup misses so updated CLI is re-queried,
        // while allow_stale still supplies the last known catalog for cold/offline display.
        std::fs::write(&fake_bin, b"v2-updated-binary").unwrap();
        let fp2 = super::bin_fingerprint(&fake_bin);
        assert_ne!(fp1, fp2);
        assert!(super::disk_models_from(&cache_file, "opencode", fp2.as_ref(), false).is_none());
        let stale = super::disk_models_from(&cache_file, "opencode", fp2.as_ref(), true);
        assert_eq!(
            stale.as_ref().map(|(m, _, f)| (m, *f)),
            Some((&models, false))
        );
    }
}

pub(crate) fn install_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn download_streaming(
    name: &str,
    url: &str,
    dest: &std::path::Path,
    log: &dyn Fn(&str),
) -> Result<(), String> {
    use std::io::{Read, Write};

    let response = crate::procutil::http_get_retry(url, None, 180)
        .map_err(|error| format!("cannot download {name}: {error}"))?;
    let total: Option<u64> = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&n| n > 0);
    if let Some(bytes) = total {
        log(&format!(
            "Downloading {name} ({:.0} MB)",
            bytes as f64 / 1e6
        ));
    } else {
        log(&format!("Downloading {name}"));
    }

    let mut file = std::fs::File::create(dest)
        .map_err(|error| format!("create {}: {error}", dest.display()))?;
    let mut reader = response.into_body().into_reader();
    let mut buf = [0u8; 64 * 1024];
    let mut done: u64 = 0;
    let mut next_pct: u64 = 10;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|error| format!("download interrupted: {error}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])
            .map_err(|error| format!("write {}: {error}", dest.display()))?;
        done += n as u64;
        if let Some(expected) = total
            && done.saturating_mul(100) / expected >= next_pct
        {
            log(&format!("Downloaded {next_pct}%"));
            next_pct += 10;
        }
    }
    file.flush()
        .map_err(|error| format!("flush {}: {error}", dest.display()))?;
    if let Some(expected) = total
        && done != expected
    {
        return Err(format!("download incomplete ({done} of {expected} bytes)"));
    }
    Ok(())
}

fn open_code_asset() -> Result<String, String> {
    let arch = if cfg!(target_arch = "x86_64") {
        "x64"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        return Err(format!(
            "OpenCode has no build for {}/{}",
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
    };
    if cfg!(windows) {
        Ok(format!("opencode-windows-{arch}.zip"))
    } else if cfg!(target_os = "macos") {
        Ok(format!("opencode-darwin-{arch}.zip"))
    } else if cfg!(target_os = "linux") {
        let musl = std::fs::read_dir("/lib")
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .any(|e| {
                e.file_name()
                    .to_str()
                    .is_some_and(|n| n.starts_with("ld-musl-"))
            });
        Ok(format!(
            "opencode-linux-{arch}{}.tar.gz",
            if musl { "-musl" } else { "" }
        ))
    } else {
        Err(format!(
            "OpenCode has no build for {}",
            std::env::consts::OS
        ))
    }
}

fn exe_file_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

fn unpack_zip_binary(
    archive: &std::path::Path,
    target_name: &str,
    dest: &std::path::Path,
) -> Result<(), String> {
    let file = std::fs::File::open(archive).map_err(|e| format!("cannot open archive: {e}"))?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|e| format!("the download is not a valid archive: {e}"))?;
    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| format!("the download is not a valid archive: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let matches = entry.name().is_ok_and(|name| {
            std::path::Path::new(name.as_ref())
                .file_name()
                .and_then(|n| n.to_str())
                == Some(target_name)
        });
        if !matches {
            continue;
        }
        let mut out = std::fs::File::create(dest).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        return Ok(());
    }
    Err(format!("the archive has no {target_name}"))
}

fn unpack_tar_gz_binary(
    archive: &std::path::Path,
    target_name: &str,
    dest: &std::path::Path,
) -> Result<(), String> {
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let gz = flate2::read::GzDecoder::new(file);
    let mut tar = tar::Archive::new(gz);
    for entry in tar
        .entries()
        .map_err(|e| format!("the download is not a valid archive: {e}"))?
    {
        let mut entry = entry.map_err(|e| format!("the download is not a valid archive: {e}"))?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let Ok(path) = entry.path() else {
            continue;
        };
        if path.file_name().and_then(|n| n.to_str()) == Some(target_name) {
            let mut out = std::fs::File::create(dest).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
            return Ok(());
        }
    }
    Err(format!("the archive has no {target_name}"))
}

pub(crate) fn set_executable_perms(path: &std::path::Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// Download and unpack the OpenCode CLI into a specific managed `bin/<exe>` path.
pub fn install_opencode_in(
    dest: &std::path::Path,
    asset_name: &str,
    fetch: &dyn Fn(&std::path::Path) -> Result<(), String>,
    version_check: &dyn Fn(&std::path::Path) -> String,
    log: &dyn Fn(&str),
) -> Result<std::path::PathBuf, String> {
    let _guard = install_lock();
    let bin_dir = dest
        .parent()
        .ok_or_else(|| "no folder for Carrel's tools".to_owned())?;
    let base_dir = bin_dir.parent().unwrap_or(bin_dir);
    std::fs::create_dir_all(bin_dir).map_err(|e| e.to_string())?;
    let archive = base_dir.join(format!("{asset_name}.part"));
    let _ = std::fs::remove_file(&archive);
    let fetch_res = fetch(&archive);
    if let Err(error) = fetch_res {
        let _ = std::fs::remove_file(&archive);
        return Err(error);
    }
    log("Unpacking OpenCode");
    let tmp = dest.with_extension("new");
    let _ = std::fs::remove_file(&tmp);
    let target_exe = exe_file_name("opencode");
    let unpack_res = if asset_name.ends_with(".zip") {
        unpack_zip_binary(&archive, &target_exe, &tmp)
    } else {
        unpack_tar_gz_binary(&archive, "opencode", &tmp)
    };
    let _ = std::fs::remove_file(&archive);
    if let Err(error) = unpack_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(error);
    }
    set_executable_perms(&tmp)?;
    let _ = std::fs::remove_file(dest);
    if let Err(error) = std::fs::rename(&tmp, dest) {
        let _ = std::fs::remove_file(&tmp);
        return Err(error.to_string());
    }
    let version = version_check(dest);
    if version.is_empty() {
        return Err(format!(
            "OpenCode was downloaded but does not start ({})",
            dest.display()
        ));
    }
    log(&format!("OpenCode {version} installed"));
    Ok(dest.to_path_buf())
}

/// Download and install the managed OpenCode CLI into Carrel's tools folder.
pub fn install_opencode(log: &dyn Fn(&str)) -> Result<std::path::PathBuf, String> {
    let dest = managed_path().ok_or_else(|| "no folder for Carrel's tools".to_owned())?;
    let asset = open_code_asset()?;
    let url = format!("https://opencode.ai/update/api/latest/cli/opencode/{asset}");
    install_opencode_in(
        &dest,
        &asset,
        &|archive| download_streaming("OpenCode", &url, archive, log),
        &super::detect::version,
        log,
    )
}

#[cfg(test)]
mod installer_tests {
    use super::*;
    use std::io::Write;
    use std::sync::Mutex;

    #[test]
    fn install_opencode_unpacks_zip_into_managed_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("bin").join(exe_file_name("opencode"));
        let logs = Mutex::new(Vec::new());
        let asset = if cfg!(windows) {
            "opencode-windows-x64.zip"
        } else {
            "opencode-darwin-arm64.zip"
        };
        let exe = exe_file_name("opencode");
        install_opencode_in(
            &dest,
            asset,
            &|archive| {
                let file = std::fs::File::create(archive).unwrap();
                let mut zip = zip::ZipWriter::new(file);
                let opts = zip::write::SimpleFileOptions::default();
                zip.start_file(format!("nested/{exe}"), opts).unwrap();
                zip.write_all(b"fake-opencode-binary").unwrap();
                zip.finish().unwrap();
                Ok(())
            },
            &|_| "1.0.0".to_owned(),
            &|msg| logs.lock().unwrap().push(msg.to_owned()),
        )
        .unwrap();

        assert_eq!(std::fs::read(&dest).unwrap(), b"fake-opencode-binary");
        assert!(
            logs.lock()
                .unwrap()
                .iter()
                .any(|m| m == "OpenCode 1.0.0 installed")
        );
    }
}
