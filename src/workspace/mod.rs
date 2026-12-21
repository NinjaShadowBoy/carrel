//! Interactive hybrid workspace lifecycle (Approach F):
//! host materialization, local editor detection, isolated dev-container argv,
//! loopback preview helpers, deterministic tar snapshots, and grading diffs.

pub mod editors;
pub mod mount;
pub mod snapshot;

pub use editors::{
    EditorKind, InstalledEditor, detect_installed_editors, detect_installed_editors_in_path,
    is_safe_for_cmd_wrapper,
};
pub use mount::{
    DepVolumeMount, DevContainerOptions, MaterializedWorkspace, WorkspaceError, attach_command,
    build_dev_container_args, format_host_bind_path, generate_devcontainer_json,
    materialize_workspace, preview_url,
};
pub use snapshot::{
    DEFAULT_MAX_SNAPSHOT_BYTES, MAX_DIFF_SUMMARY_BYTES, SNAPSHOT_EXCLUDED_DIRS, WorkspaceDiff,
    compute_workspace_diff, snapshot_workspace_tar,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::{Biling, PreviewSpec, ScenarioMeta, ScenarioMode};
    use std::collections::BTreeSet;
    use std::fs;
    use std::io::Cursor;
    use std::path::Path;
    use tar::Archive;
    use tempfile::TempDir;

    fn write_file(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    fn make_scenario(dir: &Path) {
        write_file(&dir.join("scenario.json"), r#"{"id":"s1","preset":"node"}"#);
        write_file(&dir.join("ticket.en.md"), "# Ticket\n");
        write_file(&dir.join("ticket.fr.md"), "# Ticket FR\n");
        write_file(&dir.join("repo/src/index.js"), "console.log('hi');\n");
        write_file(&dir.join("public_tests/basic.test.js"), "ok();\n");
        write_file(&dir.join("attachments/spec.txt"), "notes\n");
        write_file(
            &dir.join("private/grading.json"),
            r#"{"fail_to_pass":["t1"]}"#,
        );
        write_file(
            &dir.join("private/hidden_tests/secret.test.js"),
            "secret();\n",
        );
        write_file(&dir.join("private/oracle.patch"), "--- a/x\n+++ b/x\n");
    }

    #[test]
    fn materialize_copies_only_public_files_and_rejects_bad_session_id() {
        let tmp = TempDir::new().unwrap();
        let scenario = tmp.path().join("scenario");
        let ws_root = tmp.path().join("workspaces");
        make_scenario(&scenario);

        for bad in ["../escape", "a/b", "", "CON"] {
            let err = materialize_workspace(&scenario, &ws_root, bad).unwrap_err();
            assert!(matches!(err, WorkspaceError::InvalidSessionId(_)));
        }

        let ws = materialize_workspace(&scenario, &ws_root, "sess-1").unwrap();
        assert_eq!(ws.session_id, "sess-1");
        assert!(ws.root_dir.join("repo/src/index.js").is_file());
        assert!(ws.root_dir.join("public_tests/basic.test.js").is_file());
        assert!(ws.root_dir.join("ticket.en.md").is_file());
        assert!(ws.root_dir.join("ticket.fr.md").is_file());
        assert!(ws.root_dir.join("attachments/spec.txt").is_file());
        assert!(!ws.root_dir.join("private").exists());
        assert!(!ws.root_dir.join("scenario.json").exists());
    }

    #[cfg(unix)]
    #[test]
    fn materialize_rejects_symlink_in_repo() {
        let tmp = TempDir::new().unwrap();
        let scenario = tmp.path().join("scenario");
        let ws_root = tmp.path().join("workspaces");
        let outside = tmp.path().join("outside.txt");
        write_file(&outside, "secret");
        make_scenario(&scenario);
        std::os::unix::fs::symlink(&outside, scenario.join("repo/leak.txt")).unwrap();

        let err = materialize_workspace(&scenario, &ws_root, "sess-sym").unwrap_err();
        assert!(matches!(err, WorkspaceError::SymlinkForbidden(_)));
    }

    #[test]
    fn dev_container_args_enforce_loopback_and_isolation() {
        let tmp = TempDir::new().unwrap();
        let ws = tmp.path().join("ws");
        fs::create_dir_all(&ws).unwrap();

        let mut opts =
            DevContainerOptions::new("podman", "carrel-ws-1", "node:22-alpine", ws.clone());
        opts.host_port = Some(13000);
        opts.container_port = Some(3000);
        opts.podman_selinux = true;
        opts.is_rootless_podman = true;
        opts.use_polling = true;
        opts.dep_volume = Some(DepVolumeMount {
            name: "carrel-deps-1".to_owned(),
            container_path: "node_modules".to_owned(),
        });

        let args = build_dev_container_args(&opts).unwrap();
        let joined = args.join(" ");
        assert!(args.contains(&"--cap-drop=ALL".to_owned()));
        assert!(args.contains(&"--security-opt=no-new-privileges:true".to_owned()));
        assert!(args.contains(&"--network=none".to_owned()));
        assert!(args.contains(&"--userns=keep-id".to_owned()));
        assert!(args.contains(&"HOME=/work".to_owned()));
        assert!(args.contains(&"TMPDIR=/work/tmp".to_owned()));
        assert!(args.contains(&"CHOKIDAR_USEPOLLING=true".to_owned()));
        assert!(args.contains(&"127.0.0.1:13000:3000".to_owned()));
        assert!(!joined.contains("0.0.0.0"));
        assert!(!joined.contains("--network=host"));
        assert!(joined.contains(":/work:Z"));
        assert!(args.contains(&"carrel-deps-1:/work/node_modules".to_owned()));

        // Preview URL & attach command helpers.
        assert_eq!(
            preview_url("docker", "app1", 13000),
            "http://127.0.0.1:13000"
        );
        assert_eq!(
            preview_url("kiri", "app1", 13000),
            "http://app1.kiri.localhost"
        );
        assert_eq!(
            attach_command("podman", "carrel-ws-1"),
            vec!["podman", "exec", "-it", "carrel-ws-1", "sh"]
        );

        // allow_network_for_setup removes --network=none, still never uses --network=host.
        opts.allow_network_for_setup = true;
        let net_args = build_dev_container_args(&opts).unwrap();
        assert!(!net_args.contains(&"--network=none".to_owned()));
        assert!(!net_args.contains(&"--network=host".to_owned()));

        // Invalid dep volume (looks like host path) rejected.
        opts.dep_volume = Some(DepVolumeMount {
            name: "carrel-deps".to_owned(),
            container_path: "/etc/passwd".to_owned(),
        });
        assert!(build_dev_container_args(&opts).is_err());
    }

    #[test]
    fn generate_devcontainer_json_matches_manifest() {
        let meta = ScenarioMeta {
            id: "api-bug".to_owned(),
            title: Biling::en_fr("API Bug", "Bug API"),
            preset: "javascript".to_owned(),
            mode: ScenarioMode::Debug,
            time_limit_min: 45,
            preview: Some(PreviewSpec {
                command: vec!["npm".to_owned(), "run".to_owned(), "dev".to_owned()],
                port: 5173,
                health_path: Some("/health".to_owned()),
                startup_timeout_secs: Some(30),
                dev_url_path: None,
            }),
            stages: Vec::new(),
            difficulty: "medium".to_owned(),
            tags: vec!["node".to_owned()],
            dep_volume_path: Some("node_modules".to_owned()),
            allow_network_for_setup: false,
        };

        let val = generate_devcontainer_json(&meta, "node:22-alpine");
        assert_eq!(val["name"], "API Bug");
        assert_eq!(val["image"], "node:22-alpine");
        assert_eq!(val["workspaceFolder"], "/work");
        assert_eq!(val["forwardPorts"], serde_json::json!([5173]));
        assert_eq!(val["remoteEnv"]["HOME"], "/work");
        assert_eq!(val["remoteEnv"]["TMPDIR"], "/work/tmp");
        assert_eq!(val["customizations"]["carrel"]["scenarioId"], "api-bug");
        assert!(
            val["runArgs"]
                .as_array()
                .unwrap()
                .contains(&serde_json::json!("--network=none"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn editor_detection_finds_executables_in_custom_path() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = TempDir::new().unwrap();
        let bin_dir = tmp.path().join("bin");
        fs::create_dir_all(&bin_dir).unwrap();

        for name in ["code", "nvim", "zed"] {
            let p = bin_dir.join(name);
            fs::write(&p, "#!/bin/sh\n").unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        }
        // Non-executable file named `cursor` must be ignored.
        let non_exec = bin_dir.join("cursor");
        fs::write(&non_exec, "not executable").unwrap();
        fs::set_permissions(&non_exec, fs::Permissions::from_mode(0o644)).unwrap();

        let detected = detect_installed_editors_in_path(bin_dir.as_os_str());
        let ids: Vec<&str> = detected.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, vec!["vscode", "zed", "neovim"]);

        let target = tmp.path().join("project");
        let (prog, argv) = detected[0].argv_for_open(&target);
        assert_eq!(prog, bin_dir.join("code"));
        assert_eq!(argv, vec![target.as_os_str().to_os_string()]);
    }

    #[test]
    fn snapshot_tar_skips_excluded_dirs_and_respects_flags() {
        let tmp = TempDir::new().unwrap();
        let ws = tmp.path().join("ws");
        write_file(&ws.join("src/main.py"), "print(1)\n");
        write_file(&ws.join("public_tests/t.py"), "assert True\n");
        write_file(&ws.join(".git/HEAD"), "ref: refs/heads/main\n");
        write_file(&ws.join("node_modules/pkg/index.js"), "x\n");
        write_file(&ws.join("target/debug/bin"), "x\n");
        write_file(&ws.join(".venv/bin/python"), "x\n");
        write_file(&ws.join("__pycache__/a.pyc"), "x\n");
        write_file(&ws.join("private/secret.json"), "{}\n");

        let bytes = snapshot_workspace_tar(&ws, false, DEFAULT_MAX_SNAPSHOT_BYTES).unwrap();
        let mut archive = Archive::new(Cursor::new(bytes));
        let paths: BTreeSet<String> = archive
            .entries()
            .unwrap()
            .map(|e| e.unwrap().path().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(paths, BTreeSet::from(["src/main.py".to_owned()]));

        let bytes_pub = snapshot_workspace_tar(&ws, true, DEFAULT_MAX_SNAPSHOT_BYTES).unwrap();
        let mut archive_pub = Archive::new(Cursor::new(bytes_pub));
        let paths_pub: BTreeSet<String> = archive_pub
            .entries()
            .unwrap()
            .map(|e| e.unwrap().path().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            paths_pub,
            BTreeSet::from(["public_tests/t.py".to_owned(), "src/main.py".to_owned()])
        );

        let err = snapshot_workspace_tar(&ws, true, 4).unwrap_err();
        assert!(matches!(err, WorkspaceError::SizeLimitExceeded { .. }));
    }

    #[cfg(unix)]
    #[test]
    fn snapshot_tar_rejects_symlinks() {
        let tmp = TempDir::new().unwrap();
        let ws = tmp.path().join("ws");
        let outside = tmp.path().join("outside");
        write_file(&ws.join("ok.txt"), "ok");
        write_file(&outside, "secret");
        std::os::unix::fs::symlink(&outside, ws.join("escape.txt")).unwrap();

        let err = snapshot_workspace_tar(&ws, true, DEFAULT_MAX_SNAPSHOT_BYTES).unwrap_err();
        assert!(matches!(err, WorkspaceError::SymlinkForbidden(_)));
    }

    #[test]
    fn compute_workspace_diff_reports_added_modified_deleted() {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().join("base");
        let work = tmp.path().join("work");

        write_file(&base.join("keep.txt"), "same\n");
        write_file(&base.join("edit.txt"), "a\nb\nc\n");
        write_file(&base.join("drop.txt"), "old\n");
        write_file(&base.join("node_modules/ignored.js"), "1\n");

        write_file(&work.join("keep.txt"), "same\n");
        write_file(&work.join("edit.txt"), "a\nB\nc\n");
        write_file(&work.join("add.txt"), "new\n");
        write_file(&work.join("node_modules/ignored.js"), "2\n");

        let diff = compute_workspace_diff(&base, &work).unwrap();
        assert_eq!(diff.added, vec!["add.txt"]);
        assert_eq!(diff.modified, vec!["edit.txt"]);
        assert_eq!(diff.deleted, vec!["drop.txt"]);
        assert!(!diff.truncated);
        assert!(diff.summary.contains("+++ b/add.txt"));
        assert!(diff.summary.contains("-b\n+B\n"));
        assert!(diff.summary.contains("--- a/drop.txt"));
    }

    #[test]
    fn windows_bind_paths_reserved_names_and_cmd_wrapper_guards() {
        assert_eq!(
            format_host_bind_path(Path::new(r"\\?\C:\Users\alice\ws")).unwrap(),
            "C:/Users/alice/ws"
        );
        assert_eq!(
            format_host_bind_path(Path::new(r"\\?\UNC\server\share\ws")).unwrap(),
            "//server/share/ws"
        );
        assert!(format_host_bind_path(Path::new(r"C:\bad:path\ws")).is_err());
        assert!(format_host_bind_path(Path::new("/tmp/bad:colon")).is_err());

        let tmp = TempDir::new().unwrap();
        let scenario = tmp.path().join("scenario");
        let ws_root = tmp.path().join("workspaces");
        make_scenario(&scenario);
        assert!(materialize_workspace(&scenario, &ws_root, "CON").is_err());
        assert!(materialize_workspace(&scenario, &ws_root, "nul.txt").is_err());
        assert!(materialize_workspace(&scenario, &ws_root, "COM1").is_err());

        assert!(is_safe_for_cmd_wrapper(
            Path::new("code.cmd"),
            Path::new(r"C:\Users\Alice Smith\ws")
        ));
        assert!(!is_safe_for_cmd_wrapper(
            Path::new("code.cmd"),
            Path::new(r"C:\Users\alice&calc\ws")
        ));
        assert!(is_safe_for_cmd_wrapper(
            Path::new("code.exe"),
            Path::new(r"C:\Users\alice&ok\ws")
        ));
    }
}
