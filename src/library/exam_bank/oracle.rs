//! Runs `code_write` oracles in the sandbox to prove that each exercise is solvable.

use super::check::value_has_tests;
use super::{Bank, Variant};
use serde_json::Value;
use std::path::Path;

/// One failed oracle verification for a `code_write` variant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OracleFailure {
    pub variant_id: String,
    pub scope: &'static str,
    pub reason: String,
}

/// Summary returned by [`verify_bank_oracles`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OracleReport {
    pub checked: usize,
    pub passed: usize,
    pub skipped: usize,
    pub failures: Vec<OracleFailure>,
}

/// Execute every `code_write` variant's `oracle` implementation against its
/// `sample_tests` and `tests` inside the hardened OCI sandbox.
///
/// Missing runtimes or uncached preset images are recorded in `skipped` so
/// offline machines without containers degrade cleanly.
pub fn verify_bank_oracles(
    bank_path: &Path,
    sandbox: &dyn crate::sandbox::SandboxRuntime,
) -> OracleReport {
    let mut report = OracleReport::default();
    let Ok(raw) = std::fs::read(bank_path) else {
        return report;
    };
    let Ok(bank) = serde_json::from_slice::<Bank>(&raw) else {
        return report;
    };

    for concept in bank.concepts {
        for (i, raw_variant) in concept.variants.iter().enumerate() {
            let Ok(variant) = serde_json::from_value::<Variant>(raw_variant.clone()) else {
                continue;
            };
            if variant.format != "code_write" {
                continue;
            }
            let env = variant.env.trim();
            let oracle = variant.oracle.trim();
            if env.is_empty() || oracle.is_empty() || !crate::sandbox::is_valid_preset(env) {
                continue;
            }
            let vid = if variant.id.trim().is_empty() {
                format!("{}/v{}", concept.id, i + 1)
            } else {
                variant.id.clone()
            };
            let suites: &[(&'static str, &Value)] = &[
                ("sample_tests", &variant.sample_tests),
                ("tests", &variant.tests),
            ];
            let mut ran_any = false;
            let mut failed = false;
            let mut unavailable = false;
            for &(scope, tests) in suites {
                if !value_has_tests(tests) {
                    continue;
                }
                ran_any = true;
                let req = crate::sandbox::ExecRequest {
                    preset: env.to_owned(),
                    code: variant.oracle.clone(),
                    tests: tests.clone(),
                };
                match sandbox.run(&req) {
                    Ok(res) if res.status == "unavailable" => {
                        unavailable = true;
                        break;
                    }
                    Ok(res) if res.status != "ok" => {
                        failed = true;
                        let detail = res
                            .compile_stderr
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .map(|s| s.trim().chars().take(240).collect::<String>())
                            .unwrap_or_else(|| res.status.clone());
                        report.failures.push(OracleFailure {
                            variant_id: vid.clone(),
                            scope,
                            reason: format!("{}: {detail}", res.status),
                        });
                    }
                    Ok(res) => {
                        let bad: Vec<String> = res
                            .cases
                            .iter()
                            .filter(|c| !c.passed)
                            .map(|c| c.name.clone())
                            .collect();
                        if !bad.is_empty() {
                            failed = true;
                            report.failures.push(OracleFailure {
                                variant_id: vid.clone(),
                                scope,
                                reason: format!("failed cases: {}", bad.join(", ")),
                            });
                        } else if res.cases.is_empty() {
                            failed = true;
                            report.failures.push(OracleFailure {
                                variant_id: vid.clone(),
                                scope,
                                reason: "no test cases executed".to_owned(),
                            });
                        }
                    }
                    Err(crate::sandbox::SandboxError::Unavailable(_)) => {
                        unavailable = true;
                        break;
                    }
                    Err(err) => {
                        failed = true;
                        report.failures.push(OracleFailure {
                            variant_id: vid.clone(),
                            scope,
                            reason: err.to_string(),
                        });
                    }
                }
            }
            if !ran_any {
                continue;
            }
            if unavailable {
                report.skipped += 1;
            } else {
                report.checked += 1;
                if !failed {
                    report.passed += 1;
                }
            }
        }
    }
    report
}
