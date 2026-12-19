//! Compiled stock OCI presets for controlled practical exam environments.
//!
//! Only these six presets are permitted; custom Dockerfiles and arbitrary
//! image references are rejected everywhere.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresetSpec {
    pub id: &'static str,
    pub image: &'static str,
    pub memory: &'static str,
    pub pids_limit: u32,
    pub timeout_secs: u64,
    pub source_file: &'static str,
}

pub const PRESETS: &[PresetSpec] = &[
    PresetSpec {
        id: "python",
        image: "python:3.12-slim",
        memory: "256m",
        pids_limit: 64,
        timeout_secs: 15,
        source_file: "solution.py",
    },
    PresetSpec {
        id: "sql",
        image: "python:3.12-slim",
        memory: "256m",
        pids_limit: 64,
        timeout_secs: 15,
        source_file: "solution.sql",
    },
    PresetSpec {
        id: "c-gcc",
        image: "gcc:14-bookworm",
        memory: "256m",
        pids_limit: 64,
        timeout_secs: 20,
        source_file: "solution.c",
    },
    PresetSpec {
        id: "rust",
        image: "rust:1.85-slim",
        memory: "512m",
        pids_limit: 128,
        timeout_secs: 40,
        source_file: "solution.rs",
    },
    PresetSpec {
        id: "java-jdk",
        image: "eclipse-temurin:21-jdk-alpine",
        memory: "512m",
        pids_limit: 128,
        timeout_secs: 30,
        source_file: "Solution.java",
    },
    PresetSpec {
        id: "elixir",
        image: "elixir:1.17-alpine",
        memory: "512m",
        pids_limit: 128,
        timeout_secs: 25,
        source_file: "solution.exs",
    },
];

pub fn preset_ids() -> Vec<String> {
    PRESETS.iter().map(|p| p.id.to_owned()).collect()
}

pub fn find_preset(id: &str) -> Option<&'static PresetSpec> {
    PRESETS.iter().find(|p| p.id == id)
}

pub fn is_valid_preset(id: &str) -> bool {
    find_preset(id).is_some()
}

pub fn unique_images() -> Vec<&'static str> {
    let mut out = Vec::new();
    for preset in PRESETS {
        if !out.contains(&preset.image) {
            out.push(preset.image);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiled_presets_match_exact_allowlist() {
        assert_eq!(
            preset_ids(),
            vec!["python", "sql", "c-gcc", "rust", "java-jdk", "elixir"]
        );
        assert!(is_valid_preset("python"));
        assert!(is_valid_preset("c-gcc"));
        assert!(is_valid_preset("elixir"));
        assert!(!is_valid_preset("alpine:latest"));
        assert!(!is_valid_preset("bash"));
        assert!(!is_valid_preset("python:3.12"));
        assert_eq!(unique_images().len(), 5);
    }
}
