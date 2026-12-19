//! Living docs stay bound to code constants: provider registry, prompt
//! placeholders, and LAN scopes cannot drift silently.

use std::collections::BTreeSet;
use std::path::Path;

fn read(rel: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)).unwrap()
}

/// Extract plain (non-byte) string literals so code like `starts_with(b"{{")`
/// cannot swallow the real placeholder tokens that follow it.
fn string_literals(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if bytes[i] == b'"' {
            let start = i + 1;
            let mut end = start;
            while end < bytes.len() && bytes[end] != b'"' {
                end += if bytes[end] == b'\\' { 2 } else { 1 };
            }
            out.push(&text[start..end.min(bytes.len())]);
            i = end + 1;
        } else {
            i += 1;
        }
    }
    out
}

fn placeholders(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        rest = &rest[start + 2..];
        let Some(end) = rest.find("}}") else {
            break;
        };
        let name = &rest[..end];
        if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            out.insert(format!("{{{{{name}}}}}"));
        }
        rest = &rest[end + 2..];
    }
    out
}

#[test]
fn provider_docs_match_the_registry() {
    let doc = read("docs/provider-fallbacks.md");
    let cli_count = carrel_rs::model::PROVIDER_IDS
        .iter()
        .filter(|id| **id != "http")
        .count();
    assert!(
        doc.contains(&format!("**{cli_count} native headless CLIs**")),
        "docs/provider-fallbacks.md must say **{cli_count} native headless CLIs**"
    );
    for id in carrel_rs::model::PROVIDER_IDS {
        assert!(
            doc.contains(&format!("| `{id}` |")),
            "provider {id} is missing from the docs table"
        );
    }
}

#[test]
fn documented_lan_scopes_exist() {
    let listener = read("src/api/listener.rs");
    let body = listener
        .split("enum Scope")
        .nth(1)
        .and_then(|rest| rest.split('}').next())
        .expect("Scope enum");
    let variants: BTreeSet<&str> = body
        .lines()
        .filter_map(|line| line.trim().split([',', '(']).next())
        .filter(|word| {
            !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
        .collect();

    for entry in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("docs")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|ext| ext != "md") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let mut rest = text.as_str();
        while let Some(start) = rest.find("Scope::") {
            rest = &rest[start + "Scope::".len()..];
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            assert!(
                variants.contains(name.as_str()),
                "{} documents unknown Scope::{name}",
                path.display()
            );
        }
    }
}

#[test]
fn design_prompt_placeholders_match_the_registry() {
    let prompt = read("src/agent/prompt.rs");
    let production = prompt.split("#[cfg(test)]").next().unwrap_or("");
    let registered: BTreeSet<String> = string_literals(production)
        .into_iter()
        .flat_map(placeholders)
        .collect();

    let design = read("docs/design.md");
    let table = design
        .split("| Placeholder | Value |")
        .nth(1)
        .and_then(|rest| rest.split("\n\n").next())
        .expect("placeholder table in docs/design.md");
    assert_eq!(
        placeholders(table),
        registered,
        "docs/design.md placeholder table is out of date"
    );
}
