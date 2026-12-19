//! Version manifests stay in sync with the workspace version.

use std::path::Path;

fn workspace_version() -> String {
    let manifest =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
            .expect("root Cargo.toml");
    let mut in_workspace = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_workspace = line == "[workspace.package]";
            continue;
        }
        if in_workspace && let Some(value) = line.strip_prefix("version = ") {
            return value.trim().trim_matches('"').to_owned();
        }
    }
    panic!("workspace.package.version not found in Cargo.toml");
}

#[test]
fn manifests_share_the_workspace_version() {
    let version = workspace_version();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));

    let tauri: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("src-tauri/tauri.conf.json")).unwrap())
            .unwrap();
    if let Some(value) = tauri.get("version") {
        assert_eq!(
            value.as_str(),
            Some(version.as_str()),
            "tauri.conf.json version must match the workspace version"
        );
    }

    let web: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("web/package.json")).unwrap()).unwrap();
    assert_eq!(
        web["version"].as_str(),
        Some(version.as_str()),
        "web/package.json version must match the workspace version"
    );

    let shell = std::fs::read_to_string(root.join("src-tauri/Cargo.toml")).unwrap();
    assert!(
        shell.contains("version.workspace = true"),
        "src-tauri must inherit the workspace version"
    );
}
