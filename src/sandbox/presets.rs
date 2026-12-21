//! Compiled stock OCI presets for controlled practical exam environments.
//!
//! Only these compiled presets are permitted; custom Dockerfiles and arbitrary
//! image references are rejected everywhere.
//!
//! TODO(digest-pinning): Pin every `image` tag below to a verified multi-arch
//! (`linux/amd64` + `linux/arm64`) index `@sha256:` digest before shipping. Do
//! not fabricate digests; fetch them from the upstream registry in CI/release.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresetSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub image: &'static str,
    pub memory: &'static str,
    pub memory_mb: u32,
    pub pids_limit: u32,
    pub timeout_secs: u64,
    pub source_file: &'static str,
    pub approx_mb: u32,
    pub tier: u8,
    pub shared_with: Option<&'static str>,
    pub note: Option<&'static str>,
}

/// Public per-preset metadata exposed inside `SandboxStatus::preset_details`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PresetInfo {
    pub id: String,
    pub label: String,
    pub image: String,
    pub approx_mb: u32,
    pub tier: u8,
    pub cached: bool,
    pub memory_mb: u32,
    pub timeout_secs: u64,
    #[serde(default)]
    pub shared_with: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

impl PresetSpec {
    pub fn to_info(&self, cached: bool) -> PresetInfo {
        PresetInfo {
            id: self.id.to_owned(),
            label: self.label.to_owned(),
            image: self.image.to_owned(),
            approx_mb: self.approx_mb,
            tier: self.tier,
            cached,
            memory_mb: self.memory_mb,
            timeout_secs: self.timeout_secs,
            shared_with: self.shared_with.map(str::to_owned),
            note: self.note.map(str::to_owned),
        }
    }
}

pub const PRESETS: &[PresetSpec] = &[
    // Existing core presets
    PresetSpec {
        id: "python",
        label: "Python",
        image: "python:3.12-slim",
        memory: "256m",
        memory_mb: 256,
        pids_limit: 64,
        timeout_secs: 15,
        source_file: "solution.py",
        approx_mb: 43,
        tier: 1,
        shared_with: None,
        note: None,
    },
    PresetSpec {
        id: "sql",
        label: "SQL (SQLite)",
        image: "python:3.12-slim",
        memory: "256m",
        memory_mb: 256,
        pids_limit: 64,
        timeout_secs: 15,
        source_file: "solution.sql",
        approx_mb: 43,
        tier: 1,
        shared_with: Some("python"),
        note: Some("SQLite in-memory via Python stdlib"),
    },
    PresetSpec {
        id: "c-gcc",
        label: "C (GCC)",
        image: "gcc:14-bookworm",
        memory: "256m",
        memory_mb: 256,
        pids_limit: 64,
        timeout_secs: 20,
        source_file: "solution.c",
        approx_mb: 450,
        tier: 1,
        shared_with: None,
        note: None,
    },
    PresetSpec {
        id: "rust",
        label: "Rust",
        image: "rust:1.85-slim",
        memory: "512m",
        memory_mb: 512,
        pids_limit: 128,
        timeout_secs: 40,
        source_file: "solution.rs",
        approx_mb: 290,
        tier: 1,
        shared_with: None,
        note: None,
    },
    PresetSpec {
        id: "java-jdk",
        label: "Java (JDK 21)",
        image: "eclipse-temurin:21-jdk-alpine",
        memory: "512m",
        memory_mb: 512,
        pids_limit: 128,
        timeout_secs: 30,
        source_file: "Solution.java",
        approx_mb: 175,
        tier: 1,
        shared_with: None,
        note: Some("Define public class Solution"),
    },
    PresetSpec {
        id: "elixir",
        label: "Elixir",
        image: "elixir:1.17-alpine",
        memory: "512m",
        memory_mb: 512,
        pids_limit: 128,
        timeout_secs: 25,
        source_file: "solution.exs",
        approx_mb: 55,
        tier: 1,
        shared_with: None,
        note: None,
    },
    // Tier 1 expansion
    PresetSpec {
        id: "cpp",
        label: "C++ (G++ 20)",
        image: "gcc:14-bookworm",
        memory: "512m",
        memory_mb: 512,
        pids_limit: 128,
        timeout_secs: 20,
        source_file: "solution.cpp",
        approx_mb: 450,
        tier: 1,
        shared_with: Some("c-gcc"),
        note: None,
    },
    PresetSpec {
        id: "javascript",
        label: "JavaScript (Node 22)",
        image: "node:22-alpine",
        memory: "256m",
        memory_mb: 256,
        pids_limit: 64,
        timeout_secs: 15,
        source_file: "solution.js",
        approx_mb: 45,
        tier: 1,
        shared_with: None,
        note: None,
    },
    PresetSpec {
        id: "typescript",
        label: "TypeScript (Node 22)",
        image: "node:22-alpine",
        memory: "256m",
        memory_mb: 256,
        pids_limit: 64,
        timeout_secs: 15,
        source_file: "solution.ts",
        approx_mb: 45,
        tier: 1,
        shared_with: Some("javascript"),
        note: Some("Native type stripping: erasable syntax only, no type-checking"),
    },
    PresetSpec {
        id: "go",
        label: "Go",
        image: "golang:1.24-alpine",
        memory: "512m",
        memory_mb: 512,
        pids_limit: 128,
        timeout_secs: 30,
        source_file: "solution.go",
        approx_mb: 85,
        tier: 1,
        shared_with: None,
        note: None,
    },
    PresetSpec {
        id: "bash",
        label: "Bash",
        image: "bash:5.2-alpine",
        memory: "256m",
        memory_mb: 256,
        pids_limit: 64,
        timeout_secs: 15,
        source_file: "solution.sh",
        approx_mb: 6,
        tier: 1,
        shared_with: None,
        note: None,
    },
    // Clean Tier 2 expansion (sql-postgres deferred: requires UID 70 + --shm-size profile)
    PresetSpec {
        id: "php",
        label: "PHP",
        image: "php:8.4-cli-alpine",
        memory: "256m",
        memory_mb: 256,
        pids_limit: 64,
        timeout_secs: 15,
        source_file: "solution.php",
        approx_mb: 45,
        tier: 2,
        shared_with: None,
        note: None,
    },
    PresetSpec {
        id: "ruby",
        label: "Ruby",
        image: "ruby:3.4-alpine",
        memory: "256m",
        memory_mb: 256,
        pids_limit: 64,
        timeout_secs: 15,
        source_file: "solution.rb",
        approx_mb: 40,
        tier: 2,
        shared_with: None,
        note: None,
    },
    PresetSpec {
        id: "csharp",
        label: "C# (.NET 10)",
        image: "mcr.microsoft.com/dotnet/sdk:10.0-alpine",
        memory: "768m",
        memory_mb: 768,
        pids_limit: 512,
        timeout_secs: 45,
        source_file: "Program.cs",
        approx_mb: 200,
        tier: 2,
        shared_with: None,
        note: None,
    },
];

pub fn preset_ids() -> Vec<String> {
    PRESETS.iter().map(|p| p.id.to_owned()).collect()
}

pub fn preset_details(cached_presets: &[String]) -> Vec<PresetInfo> {
    PRESETS
        .iter()
        .map(|p| p.to_info(cached_presets.iter().any(|c| c == p.id)))
        .collect()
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
            vec![
                "python",
                "sql",
                "c-gcc",
                "rust",
                "java-jdk",
                "elixir",
                "cpp",
                "javascript",
                "typescript",
                "go",
                "bash",
                "php",
                "ruby",
                "csharp",
            ]
        );
        for id in [
            "python",
            "sql",
            "c-gcc",
            "rust",
            "java-jdk",
            "elixir",
            "cpp",
            "javascript",
            "typescript",
            "go",
            "bash",
            "php",
            "ruby",
            "csharp",
        ] {
            assert!(is_valid_preset(id), "expected {id} to be valid");
        }
        assert!(!is_valid_preset("alpine:latest"));
        assert!(!is_valid_preset("sql-postgres"));
        assert!(!is_valid_preset("python:3.12"));
        assert_eq!(unique_images().len(), 11);
    }

    #[test]
    fn shared_images_and_tier_metadata_are_consistent() {
        let details = preset_details(&["python".to_owned(), "sql".to_owned()]);
        assert_eq!(details.len(), PRESETS.len());
        let cpp = find_preset("cpp").unwrap();
        assert_eq!(cpp.image, find_preset("c-gcc").unwrap().image);
        assert_eq!(cpp.shared_with, Some("c-gcc"));
        assert_eq!(cpp.memory, "512m");
        let ts = find_preset("typescript").unwrap();
        assert_eq!(ts.image, find_preset("javascript").unwrap().image);
        assert_eq!(ts.shared_with, Some("javascript"));
        assert!(ts.note.unwrap().contains("erasable syntax"));
        let cs = find_preset("csharp").unwrap();
        assert_eq!(cs.pids_limit, 512);
        assert_eq!(cs.memory, "768m");
        assert_eq!(cs.timeout_secs, 45);
        assert_eq!(cs.tier, 2);
    }
}
