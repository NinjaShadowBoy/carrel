//! Account quota observations from provider reports and optional local snapshots.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::{Mutex, mpsc},
    time::Duration,
};

const MAX_RPC_BYTES: u64 = 512 * 1024;
const QUOTA_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QuotaWindow {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    duration_minutes: Option<u64>,
    remaining_percent: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    resets_at: Option<u64>,
    observed_at: u64,
}

pub type Quotas = BTreeMap<String, Vec<QuotaWindow>>;

static QUOTAS: Mutex<Quotas> = Mutex::new(BTreeMap::new());

pub fn observations() -> Quotas {
    let now = crate::timeutil::now_unix_secs();
    QUOTAS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .iter()
        .filter_map(|(id, windows)| {
            let current: Vec<_> = windows
                .iter()
                .filter(|window| window.resets_at.is_none_or(|reset| reset > now))
                .cloned()
                .collect();
            (!current.is_empty()).then(|| (id.clone(), current))
        })
        .collect()
}

const MAX_EXPORT: u64 = 64 * 1024;
const MAX_TIMESTAMP: u64 = 253_402_300_799;

#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error("Could not read the configured quota file")]
    Read(#[from] std::io::Error),
    #[error("Invalid provider quota file")]
    Invalid,
}

// Only a path supplied at process startup can select this file. No HTTP
// parameter, provider command or learner content can redirect the read.
pub(super) fn with_export(mut live: Quotas, path: &Path, now: u64) -> Result<Quotas, ExportError> {
    if !path.is_absolute() || !path.metadata()?.is_file() {
        return Err(ExportError::Invalid);
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_EXPORT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_EXPORT {
        return Err(ExportError::Invalid);
    }
    let snapshot: Quotas = serde_json::from_slice(&bytes).map_err(|_| ExportError::Invalid)?;
    for (provider, windows) in snapshot {
        if !crate::model::valid_provider(&provider) {
            return Err(ExportError::Invalid);
        }
        let mut ids = std::collections::BTreeSet::new();
        for window in windows {
            if window.id.trim().is_empty()
                || window.id.len() > 80
                || !ids.insert(window.id.clone())
                || window.name.as_ref().is_some_and(|s| s.len() > 120)
                || !(0.0..=100.0).contains(&window.remaining_percent)
                || window.duration_minutes == Some(0)
                || window.observed_at == 0
                || window.observed_at > now
                || window
                    .resets_at
                    .is_some_and(|t| t <= window.observed_at || t > MAX_TIMESTAMP)
            {
                return Err(ExportError::Invalid);
            }
            if window.resets_at.is_some_and(|t| t <= now) {
                continue;
            }
            let entries = live.entry(provider.clone()).or_default();
            if !entries.iter().any(|entry| entry.id == window.id) {
                entries.push(window);
            }
        }
    }
    Ok(live)
}

fn reset_time(v: &Value) -> Option<u64> {
    u64::try_from(crate::timeutil::parse_rfc3339_secs(v.as_str()?)?).ok()
}

fn go_windows(result: &Value, now: u64) -> Vec<QuotaWindow> {
    ["rolling", "weekly", "monthly"]
        .into_iter()
        .filter_map(|id| {
            let w = &result["usage"][id];
            let used = w["percent"].as_f64()?;
            let reset = reset_time(&w["resetsAt"])?;
            if !(0.0..=100.0).contains(&used) || reset <= now {
                return None;
            }
            Some(QuotaWindow {
                id: format!("go_{id}"),
                name: None,
                duration_minutes: None,
                remaining_percent: 100.0 - used,
                resets_at: Some(reset),
                observed_at: now,
            })
        })
        .collect()
}

fn go_account() -> Option<Value> {
    let key = std::env::var("CARREL_OPENCODE_GO_API_KEY").ok()?;
    let key = key.trim();
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .max_redirects(0)
            .timeout_global(Some(QUOTA_TIMEOUT))
            .build(),
    );
    let mut response = agent
        .get("https://opencode.ai/inference/go/v1/usage")
        .header("Authorization", format!("Bearer {key}"))
        .call()
        .ok()?;
    if response.status() != 200 {
        return None;
    }
    response
        .body_mut()
        .with_config()
        .limit(MAX_RPC_BYTES)
        .read_json()
        .ok()
}

fn claude_window(info: &Value, now: u64) -> Option<QuotaWindow> {
    let id = info
        .get("rateLimitType")
        .or_else(|| info.get("rate_limit_type"))?
        .as_str()?;
    let duration_minutes = match id {
        "five_hour" => 300,
        "seven_day" | "seven_day_opus" | "seven_day_sonnet" => 10_080,
        _ => return None,
    };
    let used = info.get("utilization")?.as_f64()?;
    if !(0.0..=1.0).contains(&used) {
        return None;
    }
    Some(QuotaWindow {
        id: id.into(),
        name: None,
        duration_minutes: Some(duration_minutes),
        remaining_percent: 100.0 - used * 100.0,
        resets_at: info
            .get("resetsAt")
            .or_else(|| info.get("resets_at"))
            .and_then(Value::as_u64),
        observed_at: now,
    })
}

pub(super) fn observe_claude(info: &Value) {
    let Some(window) = claude_window(info, crate::timeutil::now_unix_secs()) else {
        return;
    };
    let mut quotas = QUOTAS.lock().unwrap_or_else(|error| error.into_inner());
    let windows = quotas.entry("claude".into()).or_default();
    windows.retain(|previous| previous.id != window.id);
    windows.push(window);
}

fn codex_windows(result: &Value, now: u64) -> Vec<QuotaWindow> {
    let mut limits: Vec<_> = result["rateLimitsByLimitId"]
        .as_object()
        .into_iter()
        .flat_map(|by_id| by_id.iter().map(|(id, limit)| (id.as_str(), limit)))
        .collect();
    if limits.is_empty() {
        limits.push(("codex", &result["rateLimits"]));
    }
    limits
        .into_iter()
        .flat_map(|(id, limit)| {
            ["primary", "secondary"]
                .into_iter()
                .filter_map(move |bucket| {
                    let window = &limit[bucket];
                    let used = window["usedPercent"].as_f64()?;
                    if !(0.0..=100.0).contains(&used) {
                        return None;
                    }
                    let resets_at = window["resetsAt"].as_u64();
                    if resets_at.is_some_and(|t| t <= now || t > MAX_TIMESTAMP) {
                        return None;
                    }
                    Some(QuotaWindow {
                        id: format!("{id}:{bucket}"),
                        name: limit["limitName"]
                            .as_str()
                            .filter(|name| !name.is_empty())
                            .map(str::to_owned),
                        duration_minutes: window["windowDurationMins"]
                            .as_u64()
                            .filter(|minutes| *minutes > 0),
                        remaining_percent: 100.0 - used,
                        resets_at,
                        observed_at: now,
                    })
                })
        })
        .collect()
}

fn copilot_windows(result: &Value, now: u64) -> Vec<QuotaWindow> {
    result["quotaSnapshots"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(id, quota)| {
            let remaining_percent = quota["remainingPercentage"].as_f64()?;
            if !(0.0..=100.0).contains(&remaining_percent)
                || quota["entitlementRequests"]
                    .as_f64()
                    .is_some_and(|count| count <= 0.0)
                || quota["isUnlimitedEntitlement"].as_bool() == Some(true)
            {
                return None;
            }
            let resets_at = reset_time(&quota["resetDate"]);
            if resets_at.is_some_and(|t| t <= now) {
                return None;
            }
            Some(QuotaWindow {
                id: id.to_owned(),
                name: None,
                duration_minutes: None,
                remaining_percent,
                resets_at,
                observed_at: now,
            })
        })
        .collect()
}

fn send_message(input: &mut impl Write, msg: &Value, framed: bool) -> Option<()> {
    let message = serde_json::to_vec(msg).ok()?;
    if framed {
        write!(input, "Content-Length: {}\r\n\r\n", message.len()).ok()?;
        input.write_all(&message).ok()?;
    } else {
        input.write_all(&message).ok()?;
        input.write_all(b"\n").ok()?;
    }
    input.flush().ok()
}

fn read_message(output: &mut impl BufRead, framed: bool) -> Option<Value> {
    let mut line = String::new();
    if !framed {
        return (output.read_line(&mut line).ok()? > 0)
            .then(|| serde_json::from_str(&line).ok())
            .flatten();
    }
    let mut length = None;
    loop {
        line.clear();
        if output.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let header = line.trim();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.eq_ignore_ascii_case("Content-Length")
        {
            length = value.trim().parse::<usize>().ok();
        }
    }
    let len = length.filter(|bytes| *bytes as u64 <= MAX_RPC_BYTES)?;
    let mut message = vec![0; len];
    output.read_exact(&mut message).ok()?;
    serde_json::from_slice(&message).ok()
}

fn read_response(output: &mut impl BufRead, id: u64, framed: bool) -> Option<Value> {
    loop {
        let msg = read_message(output, framed)?;
        if msg["id"].as_u64() == Some(id) {
            return Some(msg);
        }
    }
}

fn codex_account(input: &mut impl Write, output: &mut impl BufRead) -> Option<Value> {
    send_message(
        input,
        &json!({
            "method": "initialize",
            "id": 0,
            "params": {"clientInfo": {"name": "carrel", "title": "Carrel", "version": env!("CARGO_PKG_VERSION")}},
        }),
        false,
    )?;
    read_response(output, 0, false)?.get("result")?;
    send_message(
        input,
        &json!({"method": "initialized", "params": {}}),
        false,
    )?;
    send_message(
        input,
        &json!({"method": "account/rateLimits/read", "id": 1}),
        false,
    )?;
    read_response(output, 1, false)?.get("result").cloned()
}

fn copilot_account(input: &mut impl Write, output: &mut impl BufRead) -> Option<Value> {
    send_message(
        input,
        &json!({"jsonrpc": "2.0", "id": 0, "method": "connect", "params": {}}),
        true,
    )?;
    let connection = read_response(output, 0, true)?;
    let legacy = connection["error"]["code"].as_i64() == Some(-32601)
        || connection["error"]["message"].as_str() == Some("Unhandled method connect");
    if connection.get("result").is_none() && !legacy {
        return None;
    }
    // Older runtimes used a slash in this method name.
    let method = if legacy {
        "account/getQuota"
    } else {
        "account.getQuota"
    };
    send_message(
        input,
        &json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": {}}),
        true,
    )?;
    read_response(output, 1, true)?.get("result").cloned()
}

fn account_quota(provider: &str, bin: &Path) -> Option<Value> {
    let args: &[&str] = match provider {
        "codex" => &["app-server", "--listen", "stdio://"],
        "copilot" => &["--headless", "--no-auto-update", "--stdio"],
        _ => return None,
    };
    let empty = tempfile::tempdir().ok()?;
    let mut command = Command::new(bin);
    command
        .args(args)
        .current_dir(empty.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    super::run::provider_env(
        &mut command,
        &super::run::Spec {
            provider: provider.to_owned(),
            bin: bin.to_path_buf(),
            course_dir: empty.path().to_path_buf(),
            ..Default::default()
        },
    );
    crate::procutil::configure_process_group(&mut command);
    crate::procutil::hide_window(&mut command);
    let mut child = command.spawn().ok()?;
    let pid = child.id();
    let (done, watchdog) = mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            if watchdog.recv_timeout(QUOTA_TIMEOUT).is_err() {
                crate::procutil::kill_process_group(pid);
            }
        });
        let result = child
            .stdin
            .take()
            .zip(child.stdout.take())
            .and_then(|(mut input, output)| {
                let mut output = BufReader::new(output.take(MAX_RPC_BYTES));
                match provider {
                    "codex" => codex_account(&mut input, &mut output),
                    "copilot" => copilot_account(&mut input, &mut output),
                    _ => None,
                }
            });
        let _ = child.wait();
        let _ = done.send(());
        result
    })
}

pub(super) fn refresh(provider: &str) -> Vec<QuotaWindow> {
    let result = match provider {
        "opencode" => go_account(),
        "codex" | "copilot" => super::detect::find_binary(provider)
            .and_then(|bin| bin.canonicalize().ok())
            .and_then(|bin| account_quota(provider, &bin)),
        _ => return Vec::new(),
    };
    let now = crate::timeutil::now_unix_secs();
    let windows = result.map_or_else(Vec::new, |result| match provider {
        "opencode" => go_windows(&result, now),
        "codex" => codex_windows(&result, now),
        "copilot" => copilot_windows(&result, now),
        _ => Vec::new(),
    });
    let mut quotas = QUOTAS.lock().unwrap_or_else(|error| error.into_inner());
    if windows.is_empty() {
        quotas.remove(provider);
    } else {
        quotas.insert(provider.to_owned(), windows.clone());
    }
    windows
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn provider_exports_are_bounded_and_expire() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("export.json");
        let mut data = json!({"cursor":[{"id":"plan","remaining_percent":72,"observed_at":10,"resets_at":30}]});
        std::fs::write(&file, data.to_string()).unwrap();
        let plans = with_export(Quotas::new(), &file, 20).unwrap();
        assert_eq!(plans["cursor"][0].remaining_percent, 72.0);
        assert!(with_export(Quotas::new(), &file, 30).unwrap().is_empty());
        assert!(with_export(Quotas::new(), &file, 9).is_err());
        data["cursor"][0]["remaining_percent"] = json!(101);
        std::fs::write(&file, data.to_string()).unwrap();
        assert!(with_export(Quotas::new(), &file, 20).is_err());
        std::fs::write(&file, vec![b' '; MAX_EXPORT as usize + 1]).unwrap();
        assert!(with_export(Quotas::new(), &file, 20).is_err());
    }

    #[test]
    fn usage_windows_skip_expired_and_invalid_data() {
        let go = json!({"usage":{
            "rolling":{"status":"ok","percent":30,"resetsAt":"2026-11-21T15:00:00.000Z"},
            "weekly":{"percent":100,"resetsAt":"2026-12-01T10:00:00Z"},
            "monthly":{"percent":-5,"resetsAt":"2026-12-12T10:00:00Z"}
        }});
        let windows = go_windows(&go, 100);
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].remaining_percent, 70.0);
        assert_eq!(windows[1].remaining_percent, 0.0);
        assert_eq!(go_windows(&go, windows[0].resets_at.unwrap()).len(), 1);
        assert!(
            codex_windows(
                &json!({"rateLimits":{"primary":{"usedPercent":35,"resetsAt":99}}}),
                100
            )
            .is_empty()
        );
        assert!(copilot_windows(&json!({"quotaSnapshots":{"plan":{"remainingPercentage":50,"resetDate":"1970-01-01T00:01:00Z"}}}),100).is_empty());
    }

    #[test]
    fn codex_uses_account_rpc_and_preserves_distinct_windows() {
        let result = json!({"rateLimitsByLimitId": {"codex": {
            "primary": {"usedPercent": 24, "windowDurationMins": 300, "resetsAt": 400},
            "secondary": {"usedPercent": 82, "windowDurationMins": 10080, "resetsAt": 800}
        }, "other": {"limitName": "Special model", "primary": {"usedPercent": 100}}}});
        let replies = format!(
            "{{\"id\":0,\"result\":{{}}}}\n{{\"method\":\"account/rateLimits/updated\"}}\n{{\"id\":1,\"result\":{result}}}\n"
        );
        let mut requests = Vec::new();
        let received = codex_account(&mut requests, &mut Cursor::new(replies)).unwrap();
        let requests = String::from_utf8(requests).unwrap();
        assert!(requests.contains("\"method\":\"initialize\""));
        assert!(requests.contains("\"method\":\"initialized\""));
        assert!(requests.contains("\"method\":\"account/rateLimits/read\""));
        let windows = codex_windows(&received, 100);
        assert_eq!(windows.len(), 3);
        assert_eq!(windows[0].remaining_percent, 76.0);
        assert_eq!(windows[0].resets_at, Some(400));
        assert_eq!(windows[1].remaining_percent, 18.0);
        assert_eq!(windows[2].name.as_deref(), Some("Special model"));
        assert_eq!(windows[2].remaining_percent, 0.0);
    }

    #[test]
    fn copilot_uses_account_rpc_and_omits_unlimited_quotas() {
        let mut replies = Vec::new();
        let snapshot = json!({
            "quotaSnapshots": {
                "chat": {"entitlementRequests": -1, "remainingPercentage": 100},
                "premium_interactions": {"entitlementRequests": 500, "remainingPercentage": 36.5},
            }
        });
        send_message(
            &mut replies,
            &json!({"jsonrpc":"2.0","id":0,"result":{"protocolVersion":3}}),
            true,
        )
        .unwrap();
        send_message(
            &mut replies,
            &json!({"jsonrpc":"2.0","id":1,"result":snapshot}),
            true,
        )
        .unwrap();
        let mut requests = Vec::new();
        let received = copilot_account(&mut requests, &mut Cursor::new(replies)).unwrap();
        let windows = copilot_windows(&received, 1);
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].id, "premium_interactions");
        assert_eq!(windows[0].remaining_percent, 36.5);
        let mut requests = Cursor::new(requests);
        assert_eq!(
            read_message(&mut requests, true).unwrap()["method"],
            "connect"
        );
        assert_eq!(
            read_message(&mut requests, true).unwrap()["method"],
            "account.getQuota"
        );
    }

    #[test]
    fn claude_requires_a_reported_subscription_window_and_utilization() {
        assert!(
            claude_window(
                &json!({"rateLimitType":"five_hour","status":"allowed"}),
                100
            )
            .is_none()
        );
        assert!(
            claude_window(&json!({"rateLimitType":"overage","utilization":0.0}), 100).is_none()
        );
        let window = claude_window(
            &json!({
                "rateLimitType":"seven_day_sonnet","utilization":0.125,"resetsAt":150
            }),
            100,
        )
        .unwrap();
        assert_eq!(window.id, "seven_day_sonnet");
        assert_eq!(window.remaining_percent, 87.5);
        assert_eq!(window.observed_at, 100);
        assert_eq!(window.resets_at, Some(150));
    }
}
