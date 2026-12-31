//! Human-readable targets and one-line summaries for tool calls.

use super::text::{base_name, clip, first_line, short_path, strip_prefixes};
use serde_json::Value;

pub(super) fn tool_target(name: &str, input: Option<&Value>, strip: &[String]) -> Option<String> {
    let str_field = |k: &str| -> &str {
        input
            .and_then(|v| v.get(k))
            .and_then(Value::as_str)
            .unwrap_or("")
    };
    let raw = match name {
        "Read" | "read" => base_name(
            [
                str_field("file_path"),
                str_field("path"),
                str_field("filePath"),
            ]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or(""),
        )
        .to_owned(),
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" | "write" | "edit" | "multiedit"
        | "patch" => {
            let p = [
                str_field("file_path"),
                str_field("notebook_path"),
                str_field("path"),
                str_field("filePath"),
            ]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or("");
            short_path(p)
        }
        "Glob" | "glob" => str_field("pattern").to_owned(),
        "Grep" | "grep" => [str_field("pattern"), str_field("query")]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or("")
            .to_owned(),
        "Bash" | "PowerShell" | "bash" | "shell" => {
            let cmd = strip_prefixes(str_field("command"), strip);
            clip(first_line(&cmd), 120)
        }
        "WebSearch" | "websearch" => clip(str_field("query"), 100),
        "WebFetch" | "webfetch" => clip(
            [str_field("url"), str_field("Url")]
                .into_iter()
                .find(|s| !s.is_empty())
                .unwrap_or(""),
            120,
        ),
        "Task" | "Agent" | "task" => clip(str_field("description"), 80),
        _ => String::new(),
    };
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

pub(super) fn tool_summary(name: &str, input: Option<&Value>, strip: &[String]) -> String {
    let str_field = |k: &str| -> &str {
        input
            .and_then(|v| v.get(k))
            .and_then(Value::as_str)
            .unwrap_or("")
    };
    match name {
        "Read" => {
            let mut s = format!("Read {}", base_name(str_field("file_path")));
            let pg = str_field("pages");
            if !pg.is_empty() {
                s.push_str(&format!(" (pages {pg})"));
            }
            s
        }
        "view_file" | "read_file" => {
            let p = [
                str_field("AbsolutePath"),
                str_field("Path"),
                str_field("file_path"),
            ]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or("");
            format!("Read {}", base_name(p))
        }
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => {
            let p = [str_field("file_path"), str_field("notebook_path")]
                .into_iter()
                .find(|s| !s.is_empty())
                .unwrap_or("");
            format!("{name} {}", short_path(p))
        }
        "write_to_file" => format!("Write {}", short_path(str_field("TargetFile"))),
        "replace_file_content" | "multi_replace_file_content" | "sed_file" => {
            format!("Edit {}", short_path(str_field("TargetFile")))
        }
        "Glob" => format!("Glob {}", str_field("pattern")),
        "find_by_name" => format!("Find {}", clip(str_field("name"), 80)),
        "Grep" | "grep_search" => {
            let q = [str_field("pattern"), str_field("query")]
                .into_iter()
                .find(|s| !s.is_empty())
                .unwrap_or("");
            format!("Grep {}", clip(q, 80))
        }
        "Bash" | "PowerShell" => {
            let cmd = strip_prefixes(str_field("command"), strip);
            format!("Run {}", clip(first_line(&cmd), 120))
        }
        "run_command" => {
            let cmd = strip_prefixes(str_field("CommandLine"), strip);
            format!("Run {}", clip(first_line(&cmd), 120))
        }
        "WebSearch" | "search_web" => format!("WebSearch {}", clip(str_field("query"), 100)),
        "WebFetch" | "read_url_content" => {
            let u = [str_field("url"), str_field("Url")]
                .into_iter()
                .find(|s| !s.is_empty())
                .unwrap_or("");
            format!("WebFetch {}", clip(u, 120))
        }
        "TodoWrite" => "Update plan".to_owned(),
        "Task" | "Agent" => format!("Subagent: {}", clip(str_field("description"), 80)),
        _ => name.to_owned(),
    }
}

pub(super) fn opencode_tool_summary(name: &str, input: Option<&Value>, strip: &[String]) -> String {
    let mut mapped = input
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if let Some(p) = mapped.get("path").cloned() {
        mapped.insert("file_path".to_owned(), p);
    }
    if let Some(p) = mapped.get("filePath").cloned() {
        mapped.insert("file_path".to_owned(), p);
    }
    let val = Value::Object(mapped);
    match name {
        "read" => tool_summary("Read", Some(&val), strip),
        "write" => tool_summary("Write", Some(&val), strip),
        "edit" | "patch" | "multiedit" => tool_summary("Edit", Some(&val), strip),
        "bash" | "shell" => tool_summary("Bash", Some(&val), strip),
        "glob" => tool_summary("Glob", Some(&val), strip),
        "grep" => tool_summary("Grep", Some(&val), strip),
        "webfetch" => tool_summary("WebFetch", Some(&val), strip),
        "websearch" => tool_summary("WebSearch", Some(&val), strip),
        "todowrite" | "todoread" => "Update plan".to_owned(),
        "task" => tool_summary("Task", Some(&val), strip),
        "list" => {
            let p = val.get("file_path").and_then(Value::as_str).unwrap_or("");
            format!("List {}", short_path(p))
        }
        _ => name.to_owned(),
    }
}
