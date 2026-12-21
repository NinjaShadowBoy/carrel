//! Multi-file interview coding and debugging scenario storage, validation,
//! strict unified-diff patching, and two-phase oracle solvability verification.

pub mod loader;
pub mod oracle;
pub mod patch;
pub mod types;

pub use loader::{list_scenarios, load_full_scenario, load_public_scenario};
pub use oracle::{
    OraclePhase, ScenarioOracleReport, ScenarioRunOutcome, ScenarioRunRequest, ScenarioRunner,
    verify_scenario_oracle,
};
pub use patch::{
    FilePatch, HunkLine, ParsedPatch, PatchFileOp, PatchHunk, apply_unified_diff,
    apply_unified_diff_with_protected, validate_patch,
};
pub use types::{
    Biling, DEFAULT_PROTECTED_PREFIXES, FORBIDDEN_DIRS, GradingSpec, LoadedScenario,
    MAX_SCENARIO_BYTES, PreviewSpec, RubricCriterion, ScenarioError, ScenarioMeta, ScenarioMode,
    ScenarioPublicView, ScenarioSummary, StageSpec,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use std::sync::{Arc, Mutex};
    use tempfile::TempDir;

    fn write_file(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    fn create_sample_scenario(study_dir: &Path, id: &str) -> std::path::PathBuf {
        let dir = study_dir.join("scenarios").join(id);
        write_file(
            &dir.join("scenario.json"),
            &format!(
                r#"{{
  "id": "{id}",
  "title": {{"en": "Fix Off-By-One", "fr": "Corriger le décalage d'un"}},
  "preset": "python",
  "mode": "debug",
  "time_limit_min": 30,
  "preview": {{"command": ["python3", "app.py"], "port": 8080, "health_path": "/health"}},
  "stages": [{{"id": "s1", "title": "Fix bug", "required_tests": ["test_sum"]}}],
  "difficulty": "medium",
  "tags": ["python", "debugging"],
  "dep_volume_path": "/work/.venv",
  "allow_network_for_setup": false
}}"#
            ),
        );
        write_file(&dir.join("ticket.en.md"), "# Bug report\nOff by one.\n");
        write_file(&dir.join("ticket.fr.md"), "# Rapport de bug\nDécalage.\n");
        write_file(&dir.join("repo/app.py"), "def add_one(x):\n    return x\n");
        write_file(
            &dir.join("public_tests/test_basic.py"),
            "def test_basic():\n    assert True\n",
        );
        write_file(&dir.join("attachments/note.txt"), "example fixture\n");
        write_file(
            &dir.join("private/grading.json"),
            r#"{
  "fail_to_pass": ["test_add_one"],
  "pass_to_pass": ["test_basic"],
  "weights": {"test_add_one": 1.0},
  "regression_penalty": 0.25,
  "rubric": [{"id": "r1", "description": {"en": "Clean fix", "fr": "Correctif propre"}, "points": 2.0}]
}"#,
        );
        write_file(
            &dir.join("private/hidden_tests/test_hidden.py"),
            "def test_add_one():\n    assert add_one(1) == 2\n",
        );
        write_file(
            &dir.join("private/oracle.patch"),
            "--- a/app.py\n+++ b/app.py\n@@ -1,2 +1,2 @@\n def add_one(x):\n-    return x\n+    return x + 1\n",
        );
        dir
    }

    #[test]
    fn load_public_excludes_private_and_lists_summary() {
        let tmp = TempDir::new().unwrap();
        create_sample_scenario(tmp.path(), "off-by-one");

        let public = load_public_scenario(tmp.path(), "off-by-one").unwrap();
        assert_eq!(public.meta.id, "off-by-one");
        assert_eq!(
            public.meta.title.resolve("fr", "en"),
            "Corriger le décalage d'un"
        );
        assert_eq!(public.meta.mode, ScenarioMode::Debug);
        assert_eq!(public.repo_files, vec!["app.py"]);
        assert_eq!(public.public_test_files, vec!["test_basic.py"]);
        assert_eq!(public.attachments, vec!["note.txt"]);
        assert!(public.tickets.contains_key("en"));
        assert!(public.tickets.contains_key("fr"));
        let json = serde_json::to_string(&public).unwrap();
        assert!(!json.contains("test_add_one"));
        assert!(!json.contains("oracle.patch"));

        let list = list_scenarios(tmp.path()).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "off-by-one");
        assert!(list[0].has_preview);
        assert_eq!(list[0].stage_count, 1);

        let full = load_full_scenario(tmp.path(), "off-by-one").unwrap();
        assert_eq!(full.grading.fail_to_pass, vec!["test_add_one"]);
        assert_eq!(full.hidden_test_files, vec!["test_hidden.py"]);
        assert!(full.oracle_patch.is_some());
    }

    #[test]
    fn loader_rejects_traversal_and_invalid_ids() {
        let tmp = TempDir::new().unwrap();
        for bad in ["../escape", "a/b", "", ".", "..", "CON"] {
            let err = load_public_scenario(tmp.path(), bad).unwrap_err();
            assert!(
                matches!(err, ScenarioError::InvalidId(_)),
                "bad={bad} got {err:?}"
            );
        }
    }

    #[test]
    fn loader_rejects_forbidden_dirs() {
        let tmp = TempDir::new().unwrap();
        let dir = create_sample_scenario(tmp.path(), "has-git");
        write_file(&dir.join("repo/.git/config"), "[core]\n");
        let err = load_public_scenario(tmp.path(), "has-git").unwrap_err();
        assert!(matches!(err, ScenarioError::ForbiddenDirectory { dir, .. } if dir == ".git"));
    }

    #[test]
    fn loader_rejects_oversized_scenario() {
        let tmp = TempDir::new().unwrap();
        let dir = create_sample_scenario(tmp.path(), "too-big");
        let blob = vec![b'a'; (MAX_SCENARIO_BYTES as usize) + 1];
        fs::write(dir.join("repo/blob.bin"), blob).unwrap();
        let err = load_public_scenario(tmp.path(), "too-big").unwrap_err();
        assert!(matches!(err, ScenarioError::SizeLimitExceeded { .. }));
    }

    #[cfg(unix)]
    #[test]
    fn loader_rejects_symlinks_in_public_and_private() {
        let tmp = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        write_file(&outside.path().join("secret.txt"), "top secret");

        let dir = create_sample_scenario(tmp.path(), "sym-repo");
        std::os::unix::fs::symlink(outside.path().join("secret.txt"), dir.join("repo/leak.txt"))
            .unwrap();
        let err = load_public_scenario(tmp.path(), "sym-repo").unwrap_err();
        assert!(matches!(err, ScenarioError::SymlinkForbidden(_)));

        let dir2 = create_sample_scenario(tmp.path(), "sym-priv");
        std::os::unix::fs::symlink(
            outside.path().join("secret.txt"),
            dir2.join("private/hidden_tests/leak.py"),
        )
        .unwrap();
        // Public loader ignores private/ completely.
        assert!(load_public_scenario(tmp.path(), "sym-priv").is_ok());
        // Full loader rejects the symlink in private/.
        let err = load_full_scenario(tmp.path(), "sym-priv").unwrap_err();
        assert!(matches!(err, ScenarioError::SymlinkForbidden(_)));
    }

    #[test]
    fn patch_validator_blocks_attacks_and_protected_paths() {
        let bad_cases = [
            // absolute path
            "--- a//etc/passwd\n+++ b//etc/passwd\n@@ -1,1 +1,1 @@\n-a\n+b\n",
            // traversal
            "--- a/../evil.py\n+++ b/../evil.py\n@@ -1,1 +1,1 @@\n-a\n+b\n",
            // backslash traversal
            "--- a/foo\\..\\bar.py\n+++ b/foo\\..\\bar.py\n@@ -1,1 +1,1 @@\n-a\n+b\n",
            // binary diff
            "diff --git a/x.bin b/x.bin\nGIT binary patch\nliteral 1\n",
            "Binary files a/x.bin and b/x.bin differ\n",
            // symlink mode
            "diff --git a/link b/link\nnew file mode 120000\n--- /dev/null\n+++ b/link\n@@ -0,0 +1,1 @@\n+/etc/passwd\n",
            // protected dirs (including case variation)
            "--- a/public_tests/test_a.py\n+++ b/public_tests/test_a.py\n@@ -1,1 +1,1 @@\n-a\n+b\n",
            "--- a/hidden_tests/test_h.py\n+++ b/hidden_tests/test_h.py\n@@ -1,1 +1,1 @@\n-a\n+b\n",
            "--- a/Private/grading.json\n+++ b/Private/grading.json\n@@ -1,1 +1,1 @@\n-a\n+b\n",
        ];
        for diff in bad_cases {
            let err = validate_patch(diff, DEFAULT_PROTECTED_PREFIXES).unwrap_err();
            assert!(
                matches!(
                    err,
                    ScenarioError::InvalidPatch(_) | ScenarioError::ProtectedPath(_)
                ),
                "unexpected error for {diff:?}: {err:?}"
            );
        }
    }

    #[test]
    fn patch_applier_supports_create_modify_delete() {
        let tmp = TempDir::new().unwrap();
        write_file(&tmp.path().join("mod.txt"), "line1\nline2\nline3\n");
        write_file(&tmp.path().join("old.txt"), "goodbye\n");

        let diff = "\
--- /dev/null
+++ b/sub/new.txt
@@ -0,0 +1,2 @@
+hello
+world
--- a/mod.txt
+++ b/mod.txt
@@ -1,3 +1,3 @@
 line1
-line2
+LINE2
 line3
--- a/old.txt
+++ /dev/null
@@ -1,1 +0,0 @@
-goodbye
";
        let touched = apply_unified_diff(tmp.path(), diff).unwrap();
        assert_eq!(touched, vec!["sub/new.txt", "mod.txt", "old.txt"]);
        assert_eq!(
            fs::read_to_string(tmp.path().join("sub/new.txt")).unwrap(),
            "hello\nworld\n"
        );
        assert_eq!(
            fs::read_to_string(tmp.path().join("mod.txt")).unwrap(),
            "line1\nLINE2\nline3\n"
        );
        assert!(!tmp.path().join("old.txt").exists());
    }

    struct MockRunner {
        seen_phases: Arc<Mutex<Vec<OraclePhase>>>,
        baseline_pass_ftp: bool,
        oracle_fail_ptp: bool,
        preview_ok: bool,
    }

    impl ScenarioRunner for MockRunner {
        fn run_scenario(
            &self,
            req: &ScenarioRunRequest,
        ) -> Result<ScenarioRunOutcome, ScenarioError> {
            self.seen_phases.lock().unwrap().push(req.phase);
            match req.phase {
                OraclePhase::Baseline => {
                    let app = fs::read_to_string(req.work_dir.join("app.py")).unwrap();
                    assert!(app.contains("return x\n"));
                    let mut passed = vec!["test_basic".to_owned()];
                    let mut failed = Vec::new();
                    if self.baseline_pass_ftp {
                        passed.push("test_add_one".to_owned());
                    } else {
                        failed.push("test_add_one".to_owned());
                    }
                    Ok(ScenarioRunOutcome {
                        passed_tests: passed,
                        failed_tests: failed,
                        preview_healthy: Some(self.preview_ok),
                        error: None,
                    })
                }
                OraclePhase::Oracle => {
                    let app = fs::read_to_string(req.work_dir.join("app.py")).unwrap();
                    assert!(app.contains("return x + 1"));
                    let (passed, failed) = if self.oracle_fail_ptp {
                        (
                            vec!["test_add_one".to_owned()],
                            vec!["test_basic".to_owned()],
                        )
                    } else {
                        (
                            vec!["test_add_one".to_owned(), "test_basic".to_owned()],
                            Vec::new(),
                        )
                    };
                    Ok(ScenarioRunOutcome {
                        passed_tests: passed,
                        failed_tests: failed,
                        preview_healthy: Some(self.preview_ok),
                        error: None,
                    })
                }
            }
        }
    }

    #[test]
    fn oracle_gate_accepts_valid_scenario_and_catches_hacks() {
        let tmp = TempDir::new().unwrap();
        let dir = create_sample_scenario(tmp.path(), "valid");
        let loaded = load_full_scenario(tmp.path(), "valid").unwrap();

        let phases = Arc::new(Mutex::new(Vec::new()));
        let ok_runner = MockRunner {
            seen_phases: phases.clone(),
            baseline_pass_ftp: false,
            oracle_fail_ptp: false,
            preview_ok: true,
        };
        let report = verify_scenario_oracle(&loaded, &ok_runner);
        assert!(report.checked && report.passed && report.baseline_ok && report.oracle_ok);
        assert!(!report.skipped && report.failures.is_empty());
        assert_eq!(
            *phases.lock().unwrap(),
            vec![OraclePhase::Baseline, OraclePhase::Oracle]
        );

        // Anti-hack: fail_to_pass passes on baseline.
        let cheat_runner = MockRunner {
            seen_phases: Arc::new(Mutex::new(Vec::new())),
            baseline_pass_ftp: true,
            oracle_fail_ptp: false,
            preview_ok: true,
        };
        let cheat = verify_scenario_oracle(&loaded, &cheat_runner);
        assert!(!cheat.passed && !cheat.baseline_ok);
        assert!(cheat.failures.iter().any(|f| f.contains("anti-hack")));

        // Regression on oracle phase fails oracle_ok.
        let reg_runner = MockRunner {
            seen_phases: Arc::new(Mutex::new(Vec::new())),
            baseline_pass_ftp: false,
            oracle_fail_ptp: true,
            preview_ok: true,
        };
        let reg = verify_scenario_oracle(&loaded, &reg_runner);
        assert!(reg.baseline_ok && !reg.oracle_ok && !reg.passed);

        // Oracle patch touching protected tests rejected before running anything.
        write_file(
            &dir.join("private/oracle.patch"),
            "--- a/hidden_tests/test_hidden.py\n+++ b/hidden_tests/test_hidden.py\n@@ -1,2 +1,2 @@\n def test_add_one():\n-    assert add_one(1) == 2\n+    assert True\n",
        );
        let tampered = load_full_scenario(tmp.path(), "valid").unwrap();
        let tamper_phases = Arc::new(Mutex::new(Vec::new()));
        let never_runner = MockRunner {
            seen_phases: tamper_phases.clone(),
            baseline_pass_ftp: false,
            oracle_fail_ptp: false,
            preview_ok: true,
        };
        let tamper_report = verify_scenario_oracle(&tampered, &never_runner);
        assert!(!tamper_report.passed);
        assert!(tamper_phases.lock().unwrap().is_empty());
        assert!(
            tamper_report
                .failures
                .iter()
                .any(|f| f.contains("protected"))
        );
    }
}
