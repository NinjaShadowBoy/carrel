use carrel_rs::agent::detect::DetectProbe;
use carrel_rs::doctor;
use serde_json::json;
use std::path::Path;

fn write_log(path: &Path, lines: &[serde_json::Value]) {
    let text = lines
        .iter()
        .map(|line| line.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(path, text).unwrap();
}

#[test]
fn header_dirs_and_honest_skips_match_go_line_shape() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let rendered = doctor::render(root, "", "9.8.7", "windows", "amd64");

    let expected = format!(
        "Carrel 9.8.7 (windows/amd64)\n  \
         config dir:  {}\n  \
         logs dir:    {}\n  \
         tools dir:   {}\n  \
         runtime dir: {}\n  \
         D2 engine:   SKIP (unported in Rust port)\n  \
         PDFium:      SKIP (offline; native PDFium used at runtime)\n  \
         AI CLIs:     none detected\n  \
         Recent logs: no warnings or errors\n",
        root.display(),
        root.join("logs").display(),
        root.join("tools").display(),
        root.join("runtime").join("9.8.7").display(),
    );
    assert_eq!(rendered, expected);
}

#[test]
fn recent_issues_keep_last_warn_plus_in_file_order() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("carrel.jsonl");
    write_log(
        &path,
        &[
            json!({"time": "t0", "level": "info", "msg": "noise"}),
            json!({"time": "t1", "level": "warn", "msg": "w1"}),
            json!({"time": "t2", "level": "warning", "msg": "w2"}),
            json!({"time": "t3", "level": "error", "msg": "e1", "component": "jobs"}),
            json!({"time": "t4", "level": "error", "msg": "e2"}),
            json!({"time": "t5", "level": "WARN", "msg": "w3"}),
            json!({"time": "t6", "level": "bogus", "msg": "skip"}),
        ],
    );

    let issues = doctor::recent_issues(&path, 5);
    assert_eq!(
        issues
            .iter()
            .map(|entry| entry.msg.as_str())
            .collect::<Vec<_>>(),
        vec!["w1", "w2", "e1", "e2", "w3"]
    );
    let tail = doctor::recent_issues(&path, 3);
    assert_eq!(
        tail.iter()
            .map(|entry| entry.msg.as_str())
            .collect::<Vec<_>>(),
        vec!["e1", "e2", "w3"]
    );

    let rendered = doctor::render(
        dir.path(),
        &path.to_string_lossy(),
        "0.1.0",
        "darwin",
        "arm64",
    );
    assert!(rendered.contains("Carrel 0.1.0 (darwin/arm64)\n"));
    assert_eq!(
        &rendered[rendered.find("  Recent logs").unwrap()..],
        "  Recent logs (last 5 warnings/errors):\n    \
         [t1] WARN (app): w1\n    \
         [t2] WARNING (app): w2\n    \
         [t3] ERROR (jobs): e1\n    \
         [t4] ERROR (app): e2\n    \
         [t5] WARN (app): w3\n"
    );
}

#[test]
fn secret_bearing_log_lines_are_scrubbed_before_rendering() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("carrel.jsonl");
    write_log(
        &path,
        &[json!({
            "time": "2026-11-24T00:00:00Z",
            "level": "error",
            "msg": "token=abc123 password=hunter2 mail alice@example.com at /home/alex/private/note.txt\nsecond line",
            "component": "jobs",
            "request_id": "req-visible",
            "attrs": {"token": "do-not-print", "answer": "raw-answer"}
        })],
    );

    let rendered = doctor::render(
        dir.path(),
        &path.to_string_lossy(),
        "0.1.0",
        "windows",
        "amd64",
    );
    for needle in [
        "abc123",
        "hunter2",
        "alice@example.com",
        "do-not-print",
        "raw-answer",
        "req-visible",
        "attrs",
        "/home/alex/private",
    ] {
        assert!(
            !rendered.contains(needle),
            "{needle} leaked into doctor output"
        );
    }
    assert!(rendered.contains("[REDACTED]"));
    assert!(rendered.contains("<email>"));
    assert!(rendered.contains("<user>"));
    assert_eq!(
        rendered
            .lines()
            .filter(|line| line.starts_with("    ["))
            .count(),
        1,
        "message newlines must be collapsed"
    );
}

#[test]
fn injected_provider_probe_lists_detected_clis() {
    struct FakeProbe;

    impl DetectProbe for FakeProbe {
        fn find(&self, id: &str) -> Option<std::path::PathBuf> {
            match id {
                "codex" | "opencode" => Some(std::path::PathBuf::from("C:/fake/bin")),
                _ => None,
            }
        }

        fn version(&self, _bin: &std::path::Path) -> String {
            "1.2.3".to_owned()
        }

        fn models(&self, _id: &str) -> Vec<String> {
            Vec::new()
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let rendered = doctor::render_with_probe(
        dir.path(),
        "",
        "1.0",
        "windows",
        "amd64",
        doctor::SeamStatus::default(),
        &FakeProbe,
    );
    assert!(
        rendered.contains("  AI CLIs:     Codex 1.2.3, OpenCode 1.2.3\n"),
        "{rendered}"
    );
}
