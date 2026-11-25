//! Error classification and short provider pauses from Go's `agent/fallback.go`.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailKind {
    Other,
    Limit,
    Auth,
}

const LIMIT_WORDS: &[&str] = &[
    "free usage limit",
    "usage limit",
    "limit reached",
    "hit your limit",
    "spend limit",
    "rate limit",
    "rate-limit",
    "ratelimit",
    "too many requests",
    "status code 429",
    "error 429",
    "429 too many",
    "quota exceeded",
    "exceeded your",
    "insufficient_quota",
    "resource_exhausted",
    "out of credits",
    "insufficient balance",
    "insufficient credits",
    "credits balance",
    "not enough credits",
    "premium request",
    "status code 402",
    "payment required",
    "upgrade your plan",
    "upgrade to pro",
    "monthly limit",
    "weekly limit",
    "daily limit",
    "5-hour limit",
];

const AUTH_WORDS: &[&str] = &[
    "not logged in",
    "not signed in",
    "please log in",
    "please login",
    "please sign in",
    "you need to sign in",
    "login required",
    "authentication required",
    "authentication failed",
    "unauthorized",
    "status code 401",
    "invalid api key",
    "invalid_api_key",
    "no api key",
    "api key is required",
    "missing api key",
    "kiro_api_key",
    "token expired",
    "token has expired",
    "session expired",
    "credentials not found",
    "no credentials",
    "run `codex login`",
];

/// Strip ANSI CSI/OSC escape sequences (e.g. `\x1b[91m\x1b[1mError:\x1b[0m`)
/// so CLI stderr and error payloads render cleanly in the UI.
pub fn strip_ansi(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1b && i + 1 < bytes.len() {
            match bytes[i + 1] {
                b'[' => {
                    i += 2;
                    while i < bytes.len() && !(0x40..=0x7e).contains(&bytes[i]) {
                        i += 1;
                    }
                    if i < bytes.len() {
                        i += 1;
                    }
                    continue;
                }
                b']' => {
                    i += 2;
                    while i < bytes.len() {
                        if bytes[i] == 0x07 {
                            i += 1;
                            break;
                        }
                        if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                            i += 2;
                            break;
                        }
                        i += 1;
                    }
                    continue;
                }
                _ => {}
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn classify(error: Option<&str>) -> FailKind {
    let Some(error) = error else {
        return FailKind::Other;
    };
    let lower = strip_ansi(error).to_lowercase();
    if LIMIT_WORDS.iter().any(|word| lower.contains(word)) {
        return FailKind::Limit;
    }
    if AUTH_WORDS.iter().any(|word| lower.contains(word)) {
        return FailKind::Auth;
    }
    FailKind::Other
}

/// Reports an error that another free OpenCode/Kilo model can get past.
pub fn is_free_model_limit(error: &str) -> bool {
    let lower = strip_ansi(error).to_lowercase();
    if lower.contains("workspace usage limit") {
        return false;
    }
    classify(Some(error)) == FailKind::Limit
}

fn pauses() -> &'static Mutex<HashMap<String, Instant>> {
    static PAUSES: std::sync::OnceLock<Mutex<HashMap<String, Instant>>> =
        std::sync::OnceLock::new();
    PAUSES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn mark_until(key: String, duration: Duration) {
    let mut guard = pauses().lock().unwrap_or_else(|error| error.into_inner());
    if duration.is_zero() {
        guard.remove(&key);
    } else {
        guard.insert(key, Instant::now() + duration);
    }
}

fn is_key_paused(key: &str) -> bool {
    let mut guard = pauses().lock().unwrap_or_else(|error| error.into_inner());
    match guard.get(key) {
        Some(until) if Instant::now() < *until => true,
        Some(_) => {
            guard.remove(key);
            false
        }
        None => false,
    }
}

pub fn pause_provider(provider: &str, duration: Duration) {
    mark_until(format!("{provider}|*"), duration);
}

pub fn provider_paused(provider: &str) -> bool {
    is_key_paused(&format!("{provider}|*"))
}

/// A provider that just answered is usable again before its pause ends.
pub fn clear_pause(provider: &str) {
    let mut guard = pauses().lock().unwrap_or_else(|error| error.into_inner());
    guard.remove(&format!("{provider}|*"));
}

pub fn mark_model_exhausted(provider: &str, model: &str) {
    mark_until(format!("{provider}|{model}"), Duration::from_secs(7200));
}

pub fn model_exhausted(provider: &str, model: &str) -> bool {
    is_key_paused(&format!("{provider}|{model}"))
}

#[cfg(test)]
mod tests {
    use super::{FailKind, classify, clear_pause, pause_provider, provider_paused};
    use std::time::Duration;

    #[test]
    fn classifies_limits_and_signin_errors() {
        assert_eq!(classify(Some("Free usage limit reached")), FailKind::Limit);
        assert_eq!(classify(Some("please sign in")), FailKind::Auth);
        assert_eq!(classify(Some("bad prompt")), FailKind::Other);
    }

    #[test]
    fn pauses_expire_and_can_be_cleared() {
        pause_provider("test-pause-provider", Duration::from_secs(60));
        assert!(provider_paused("test-pause-provider"));
        clear_pause("test-pause-provider");
        assert!(!provider_paused("test-pause-provider"));
    }
}
