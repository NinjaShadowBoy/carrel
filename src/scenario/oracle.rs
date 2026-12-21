//! Two-phase solvability gate for scenario authoring and verification.
//!
//! - Phase 1 (Baseline): `repo/` + `public_tests/` + `private/hidden_tests/`
//!   -> every `fail_to_pass` test MUST fail, every `pass_to_pass` MUST pass.
//! - Phase 2 (Oracle): baseline + `apply_unified_diff(private/oracle.patch)`
//!   -> 100% of `fail_to_pass` and `pass_to_pass` MUST pass.

use super::patch::{apply_unified_diff, validate_patch};
use super::types::{
    DEFAULT_PROTECTED_PREFIXES, FORBIDDEN_DIRS, LoadedScenario, PreviewSpec, ScenarioError,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OraclePhase {
    Baseline,
    Oracle,
}

#[derive(Clone, Debug)]
pub struct ScenarioRunRequest {
    pub preset: String,
    pub work_dir: PathBuf,
    pub test_ids: Vec<String>,
    pub preview: Option<PreviewSpec>,
    pub phase: OraclePhase,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScenarioRunOutcome {
    pub passed_tests: Vec<String>,
    pub failed_tests: Vec<String>,
    pub preview_healthy: Option<bool>,
    pub error: Option<String>,
}

/// Abstract runner allowing completely offline oracle verification in tests.
pub trait ScenarioRunner: Send + Sync {
    fn run_scenario(&self, req: &ScenarioRunRequest) -> Result<ScenarioRunOutcome, ScenarioError>;
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScenarioOracleReport {
    pub checked: bool,
    pub passed: bool,
    pub baseline_ok: bool,
    pub oracle_ok: bool,
    pub skipped: bool,
    pub failures: Vec<String>,
}

impl ScenarioOracleReport {
    pub fn skipped(reason: impl Into<String>) -> Self {
        Self {
            checked: false,
            passed: false,
            baseline_ok: false,
            oracle_ok: false,
            skipped: true,
            failures: vec![reason.into()],
        }
    }
}

fn copy_tree_no_symlinks(src: &Path, dst: &Path) -> Result<(), ScenarioError> {
    if !src.exists() {
        return Ok(());
    }
    let src_meta = fs::symlink_metadata(src).map_err(|source| ScenarioError::Io {
        path: src.to_path_buf(),
        source,
    })?;
    if src_meta.file_type().is_symlink() {
        return Err(ScenarioError::SymlinkForbidden(src.display().to_string()));
    }
    fs::create_dir_all(dst).map_err(|source| ScenarioError::Io {
        path: dst.to_path_buf(),
        source,
    })?;
    for entry in fs::read_dir(src).map_err(|source| ScenarioError::Io {
        path: src.to_path_buf(),
        source,
    })? {
        let entry = entry.map_err(|source| ScenarioError::Io {
            path: src.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let ft = entry.file_type().map_err(|source| ScenarioError::Io {
            path: path.clone(),
            source,
        })?;
        if ft.is_symlink() {
            return Err(ScenarioError::SymlinkForbidden(path.display().to_string()));
        }
        let target = dst.join(&name);
        if ft.is_dir() {
            if FORBIDDEN_DIRS.contains(&name.as_str()) {
                return Err(ScenarioError::ForbiddenDirectory {
                    path: path.display().to_string(),
                    dir: name,
                });
            }
            copy_tree_no_symlinks(&path, &target)?;
        } else if ft.is_file() {
            fs::copy(&path, &target).map_err(|source| ScenarioError::Io {
                path: target,
                source,
            })?;
        } else {
            return Err(ScenarioError::UnsafePath(format!(
                "unsupported entry type at {}",
                path.display()
            )));
        }
    }
    Ok(())
}

fn stage_run_dir(scenario: &LoadedScenario) -> Result<TempDir, ScenarioError> {
    let dir = TempDir::new().map_err(|source| ScenarioError::Io {
        path: PathBuf::from("<tempdir>"),
        source,
    })?;
    // Copy repo contents to stage root so oracle.patch paths match directly.
    copy_tree_no_symlinks(&scenario.root_dir.join("repo"), dir.path())?;
    // Stage test suites at protected top-level paths.
    copy_tree_no_symlinks(
        &scenario.root_dir.join("public_tests"),
        &dir.path().join("public_tests"),
    )?;
    copy_tree_no_symlinks(
        &scenario.root_dir.join("private").join("hidden_tests"),
        &dir.path().join("hidden_tests"),
    )?;
    Ok(dir)
}

fn collect_test_ids(scenario: &LoadedScenario) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for id in scenario
        .grading
        .fail_to_pass
        .iter()
        .chain(scenario.grading.pass_to_pass.iter())
    {
        if seen.insert(id.clone()) {
            out.push(id.clone());
        }
    }
    out
}

/// Run the two-phase baseline/oracle solvability gate against `runner`.
pub fn verify_scenario_oracle(
    scenario: &LoadedScenario,
    runner: &dyn ScenarioRunner,
) -> ScenarioOracleReport {
    let mut report = ScenarioOracleReport {
        checked: true,
        passed: false,
        baseline_ok: false,
        oracle_ok: false,
        skipped: false,
        failures: Vec::new(),
    };

    // Anti-hack & manifest pre-flight checks.
    if scenario.grading.fail_to_pass.is_empty() {
        report
            .failures
            .push("grading.fail_to_pass must contain at least one test".to_owned());
        return report;
    }

    let ftp_set: HashSet<&str> = scenario
        .grading
        .fail_to_pass
        .iter()
        .map(String::as_str)
        .collect();
    for ptp in &scenario.grading.pass_to_pass {
        if ftp_set.contains(ptp.as_str()) {
            report.failures.push(format!(
                "test '{ptp}' appears in both fail_to_pass and pass_to_pass"
            ));
        }
    }

    let Some(oracle_patch) = scenario
        .oracle_patch
        .as_deref()
        .filter(|p| !p.trim().is_empty())
    else {
        report
            .failures
            .push("missing or empty private/oracle.patch".to_owned());
        return report;
    };

    if let Err(err) = validate_patch(oracle_patch, DEFAULT_PROTECTED_PREFIXES) {
        report
            .failures
            .push(format!("oracle.patch rejected by guard: {err}"));
        return report;
    }

    if !report.failures.is_empty() {
        return report;
    }

    let test_ids = collect_test_ids(scenario);
    let preview = scenario.public.meta.preview.clone();

    // Phase 1: Baseline (unpatched repo + public + hidden tests).
    let baseline_dir = match stage_run_dir(scenario) {
        Ok(dir) => dir,
        Err(err) => {
            report
                .failures
                .push(format!("failed to stage baseline workspace: {err}"));
            return report;
        }
    };
    let baseline_req = ScenarioRunRequest {
        preset: scenario.public.meta.preset.clone(),
        work_dir: baseline_dir.path().to_path_buf(),
        test_ids: test_ids.clone(),
        preview: preview.clone(),
        phase: OraclePhase::Baseline,
    };
    let baseline_out = match runner.run_scenario(&baseline_req) {
        Ok(out) => out,
        Err(err) => {
            report
                .failures
                .push(format!("baseline runner error: {err}"));
            return report;
        }
    };

    let mut baseline_ok = true;
    if let Some(err) = &baseline_out.error {
        baseline_ok = false;
        report.failures.push(format!("baseline error: {err}"));
    }
    let base_passed: HashSet<&str> = baseline_out
        .passed_tests
        .iter()
        .map(String::as_str)
        .collect();
    let base_failed: HashSet<&str> = baseline_out
        .failed_tests
        .iter()
        .map(String::as_str)
        .collect();

    for id in &scenario.grading.fail_to_pass {
        if base_passed.contains(id.as_str()) {
            baseline_ok = false;
            report.failures.push(format!(
                "anti-hack: fail_to_pass test '{id}' already passed on baseline"
            ));
        } else if !base_failed.contains(id.as_str()) {
            baseline_ok = false;
            report.failures.push(format!(
                "baseline: fail_to_pass test '{id}' produced no result"
            ));
        }
    }
    for id in &scenario.grading.pass_to_pass {
        if !base_passed.contains(id.as_str()) || base_failed.contains(id.as_str()) {
            baseline_ok = false;
            report.failures.push(format!(
                "baseline: pass_to_pass test '{id}' failed on baseline"
            ));
        }
    }
    if preview.is_some() && baseline_out.preview_healthy == Some(false) {
        baseline_ok = false;
        report
            .failures
            .push("baseline: preview healthcheck failed".to_owned());
    }
    report.baseline_ok = baseline_ok;

    // Phase 2: Oracle (repo + validated oracle.patch + public + hidden tests).
    let oracle_dir = match stage_run_dir(scenario) {
        Ok(dir) => dir,
        Err(err) => {
            report
                .failures
                .push(format!("failed to stage oracle workspace: {err}"));
            return report;
        }
    };
    if let Err(err) = apply_unified_diff(oracle_dir.path(), oracle_patch) {
        report
            .failures
            .push(format!("oracle.patch failed to apply: {err}"));
        return report;
    }

    let oracle_req = ScenarioRunRequest {
        preset: scenario.public.meta.preset.clone(),
        work_dir: oracle_dir.path().to_path_buf(),
        test_ids,
        preview: preview.clone(),
        phase: OraclePhase::Oracle,
    };
    let oracle_out = match runner.run_scenario(&oracle_req) {
        Ok(out) => out,
        Err(err) => {
            report.failures.push(format!("oracle runner error: {err}"));
            return report;
        }
    };

    let mut oracle_ok = true;
    if let Some(err) = &oracle_out.error {
        oracle_ok = false;
        report.failures.push(format!("oracle error: {err}"));
    }
    let ora_passed: HashSet<&str> = oracle_out.passed_tests.iter().map(String::as_str).collect();
    let ora_failed: HashSet<&str> = oracle_out.failed_tests.iter().map(String::as_str).collect();

    for id in scenario
        .grading
        .fail_to_pass
        .iter()
        .chain(scenario.grading.pass_to_pass.iter())
    {
        if !ora_passed.contains(id.as_str()) || ora_failed.contains(id.as_str()) {
            oracle_ok = false;
            report.failures.push(format!(
                "oracle: test '{id}' did not pass after applying oracle.patch"
            ));
        }
    }
    if preview.is_some() && oracle_out.preview_healthy == Some(false) {
        oracle_ok = false;
        report
            .failures
            .push("oracle: preview healthcheck failed".to_owned());
    }
    report.oracle_ok = oracle_ok;
    report.passed = report.baseline_ok && report.oracle_ok && report.failures.is_empty();
    report
}
