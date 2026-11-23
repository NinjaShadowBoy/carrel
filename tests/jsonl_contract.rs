// Source modules are included wholesale by #[path]; unused helpers are expected here.
#![allow(dead_code)]

#[path = "../src/api/mod.rs"]
mod api;
#[path = "../src/app.rs"]
mod app;
#[path = "../src/config.rs"]
mod config;
#[path = "../src/fsutil.rs"]
mod fsutil;
#[path = "../src/library.rs"]
mod library;
#[path = "../src/model.rs"]
mod model;

mod support;

use crate::api::telemetry_domain::{Entry, JsonlLogger, read_entries};
use axum::http::StatusCode;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use support::*;

const JSON: &[(&str, &str)] = &[("content-type", "application/json")];

fn value(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}

fn home() -> String {
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var(key).unwrap_or_default()
}

fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text: &str = text.as_ref();
    text.strip_prefix(r"\\?\").unwrap_or(text).to_owned()
}

#[test]
fn append_writes_one_json_object_with_the_documented_schema() {
    let dir = tempfile::tempdir().unwrap();
    let logger = JsonlLogger::new(dir.path(), 5 * 1024 * 1024, 3);
    logger.append(Entry::new("info", "hello")).unwrap();

    let raw = std::fs::read_to_string(logger.path()).unwrap();
    assert!(raw.ends_with('\n'));
    let line: Value = serde_json::from_str(raw.trim_end()).unwrap();
    assert!(
        line["time"]
            .as_str()
            .is_some_and(|time| time.contains('T') && time.ends_with('Z'))
    );
    assert_eq!(line["level"], "info");
    assert_eq!(line["msg"], "hello");
    assert!(line.get("component").is_none());
    assert!(line.get("request_id").is_none());
    assert!(line.get("attrs").is_none());

    let mut entry = Entry::new("warn", "with context");
    entry.component = Some("test".to_owned());
    entry.request_id = Some("req-12345678".to_owned());
    entry.attrs = Some(BTreeMap::from([("count".to_owned(), "3".to_owned())]));
    logger.append(entry).unwrap();

    let entries = read_entries(&logger.path());
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[1].component.as_deref(), Some("test"));
    assert_eq!(entries[1].request_id.as_deref(), Some("req-12345678"));
    assert_eq!(entries[1].attrs.as_ref().unwrap()["count"], "3");
}

#[test]
fn append_redacts_secrets_and_personal_paths() {
    let dir = tempfile::tempdir().unwrap();
    let logger = JsonlLogger::new(dir.path(), 5 * 1024 * 1024, 3);
    let home = home();
    let mut entry = Entry::new(
        "error",
        format!("Bearer abc.def at {home}/Desktop/notes.pdf mail some.one@example.org"),
    );
    entry.attrs = Some(BTreeMap::from([
        ("token".to_owned(), "supersecret".to_owned()),
        ("Authorization".to_owned(), "Bearer xyz".to_owned()),
        ("pairing_code".to_owned(), "13579".to_owned()),
        ("safe".to_owned(), "ok".to_owned()),
    ]));
    logger.append(entry).unwrap();

    let raw = std::fs::read_to_string(logger.path()).unwrap();
    assert!(raw.contains("[REDACTED]"), "{raw}");
    assert!(raw.contains("Bearer [REDACTED]"), "{raw}");
    assert!(raw.contains("\"safe\":\"ok\""), "{raw}");
    let mut leaks = vec!["supersecret", "abc.def", "some.one@example.org", "13579"];
    if !home.is_empty() {
        leaks.push(home.as_str());
    }
    for leak in leaks {
        assert!(!raw.contains(leak), "leaked {leak}: {raw}");
    }
}

#[test]
fn rotation_keeps_exactly_three_backups() {
    let dir = tempfile::tempdir().unwrap();
    let logger = JsonlLogger::new(dir.path(), 260, 3);
    for index in 0..12 {
        let mut entry = Entry::new("info", format!("payload {index} {}", "x".repeat(40)));
        entry.component = Some("test".to_owned());
        logger.append(entry).unwrap();
    }
    for name in [
        "carrel.jsonl",
        "carrel.jsonl.1",
        "carrel.jsonl.2",
        "carrel.jsonl.3",
    ] {
        let path: PathBuf = dir.path().join(name);
        assert!(path.exists(), "missing {path:?}");
        assert!(!read_entries(&path).is_empty(), "empty {path:?}");
    }
    assert!(!dir.path().join("carrel.jsonl.4").exists());
}

#[test]
fn malformed_lines_are_skipped_when_reading() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("carrel.jsonl");
    let good = json!({"time": "2026-01-01T00:00:00Z", "level": "info", "msg": "ok"});
    std::fs::write(&path, format!("{{not json\n{good}\n\n[]\n")).unwrap();
    let entries = read_entries(&path);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].msg, "ok");
    assert!(read_entries(&dir.path().join("missing.jsonl")).is_empty());
}

#[tokio::test]
async fn debug_logs_keeps_its_shape_with_jsonl_enabled() {
    let cfg_dir = tempfile::tempdir().unwrap();
    unsafe {
        std::env::set_var("CARREL_CONFIG_DIR", cfg_dir.path());
    }
    let (dir, lib_root) = build_library();
    let library = display_path(&lib_root.canonicalize().unwrap());
    let router = router(app_state(dir.path()));

    let (status, body, _) = request(&router, "GET", "/api/debug/logs", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let result = value(&body);
    assert_eq!(result["entries"], json!([]));
    let expected_log_file = display_path(&cfg_dir.path().join("logs").join("carrel.jsonl"));
    assert_eq!(result["log_file"], json!(expected_log_file));

    let payload = json!({
        "kind": "error",
        "message": format!("failed to open {library}/notes.pdf"),
        "route": "/course/C",
        "request_id": "req-abcd1234"
    })
    .to_string();
    let (status, _, _) = request(&router, "POST", "/api/debug/client-error", JSON, &payload).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let log_path = cfg_dir.path().join("logs").join("carrel.jsonl");
    assert!(log_path.exists(), "missing {log_path:?}");
    let raw = std::fs::read_to_string(&log_path).unwrap();
    assert!(!raw.contains(&library), "{raw}");
    assert!(raw.contains("<library>"), "{raw}");
    let entries = read_entries(&log_path);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].level, "error");
    assert_eq!(entries[0].component.as_deref(), Some("web"));
    assert_eq!(entries[0].request_id.as_deref(), Some("req-abcd1234"));

    let (status, body, _) = request(&router, "GET", "/api/debug/logs?limit=5", &[], "").await;
    assert_eq!(status, StatusCode::OK);
    let result = value(&body);
    assert_eq!(result["log_file"], json!(expected_log_file));
    let ring = result["entries"].as_array().unwrap();
    assert_eq!(ring.len(), 1);
    assert_eq!(ring[0]["msg"], entries[0].msg);
    assert_eq!(ring[0]["attrs"]["kind"], "error");
}
