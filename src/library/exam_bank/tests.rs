use super::*;
use crate::library::validate::CourseInfo;
use serde_json::json;

fn base_info() -> CourseInfo {
    CourseInfo {
        languages: vec!["en".to_owned()],
        primary_language: "en".to_owned(),
        ..CourseInfo::default()
    }
}

#[test]
fn code_write_and_matcher_validation() {
    let dir = tempfile::tempdir().unwrap();
    let valid = json!({
        "topics": [{"id": "m1", "title": "M1"}],
        "concepts": [{
            "id": "c1",
            "topic": "m1",
            "title": "Add",
            "sources": ["notes.md"],
            "variants": [
                {
                    "id": "c1.a",
                    "format": "code_write",
                    "language": "python",
                    "prompt": "Write add(a, b)",
                    "model_answer": "def add(a, b): return a + b",
                    "tests": ["assert add(1, 2) == 3"]
                },
                {
                    "id": "c1.b",
                    "format": "short",
                    "prompt": "Compute 2+2",
                    "model_answer": "4",
                    "choice_points": 1,
                    "matcher": {"kind": "numeric_tol", "expected": 4.0, "tol": 0.0}
                }
            ]
        }]
    });
    let (errors, _) = validate(
        &serde_json::to_vec(&valid).unwrap(),
        &base_info(),
        &["m1".to_owned()],
        dir.path(),
    );
    assert!(errors.is_empty(), "unexpected errors: {errors:?}");

    let invalid = json!({
        "topics": [{"id": "m1", "title": "M1"}],
        "concepts": [{
            "id": "c1",
            "topic": "m1",
            "title": "Bad",
            "sources": ["notes.md"],
            "variants": [
                {
                    "id": "c1.bad_code",
                    "format": "code_write",
                    "prompt": "Missing language and grading",
                    "model_answer": "pass"
                },
                {
                    "id": "c1.bad_matcher",
                    "format": "short",
                    "prompt": "Bad matcher",
                    "model_answer": "x",
                    "matcher": {"kind": "canonical_set", "expected": []}
                }
            ]
        }]
    });
    let (errors, _) = validate(
        &serde_json::to_vec(&invalid).unwrap(),
        &base_info(),
        &["m1".to_owned()],
        dir.path(),
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("code_write requires language")),
        "expected language error in {errors:?}"
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("code_write requires at least one of rubric, matcher, or tests")),
        "expected rubric/matcher/tests error in {errors:?}"
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("invalid matcher parameters")),
        "expected invalid matcher error in {errors:?}"
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("matcher without rubric requires choice_points")),
        "expected choice_points error in {errors:?}"
    );
}

#[test]
fn verify_bank_oracles_passes_fails_and_skips_unavailable() {
    use crate::sandbox::{
        ExecRequest, ExecResult, PullResult, SandboxError, SandboxRuntime, SandboxStatus,
        TestCaseResult,
    };

    struct StubSandbox {
        unavailable: bool,
    }

    impl SandboxRuntime for StubSandbox {
        fn detect(&self, _force: bool) -> SandboxStatus {
            SandboxStatus::unavailable()
        }
        fn run(&self, req: &ExecRequest) -> Result<ExecResult, SandboxError> {
            if self.unavailable {
                return Err(SandboxError::Unavailable("no docker".to_owned()));
            }
            let ok = req.code.contains("return a + b");
            Ok(ExecResult {
                preset: req.preset.clone(),
                status: "ok".to_owned(),
                duration_ms: 5,
                compile_stderr: None,
                cases: vec![TestCaseResult {
                    name: "case_1".to_owned(),
                    passed: ok,
                    weight: 1.0,
                    ..TestCaseResult::default()
                }],
            })
        }
        fn pull_preset(&self, _preset: &str) -> Result<PullResult, SandboxError> {
            Err(SandboxError::Unavailable("no docker".to_owned()))
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let bank_path = dir.path().join("bank.json");
    let bank = json!({
        "topics": [{"id": "m1", "title": "M1"}],
        "concepts": [{
            "id": "c1",
            "topic": "m1",
            "title": "Add",
            "sources": ["notes.md"],
            "variants": [
                {
                    "id": "c1.ok",
                    "format": "code_write",
                    "prompt": "Write add(a, b)",
                    "model_answer": "return a + b",
                    "oracle": "def add(a, b):\n    return a + b\n",
                    "language": "python",
                    "env": "python",
                    "sample_tests": ["assert add(1, 2) == 3"],
                    "tests": ["assert add(2, 3) == 5"]
                },
                {
                    "id": "c1.bad",
                    "format": "code_write",
                    "prompt": "Broken oracle",
                    "model_answer": "return a - b",
                    "oracle": "def add(a, b):\n    return a - b\n",
                    "language": "python",
                    "env": "python",
                    "tests": ["assert add(2, 3) == 5"]
                },
                {
                    "id": "c1.missing_oracle",
                    "format": "code_write",
                    "prompt": "Missing oracle",
                    "model_answer": "return 0",
                    "language": "python",
                    "env": "python",
                    "tests": ["assert add(2, 3) == 5"]
                },
                {
                    "id": "c1.short",
                    "format": "short",
                    "prompt": "Explain add",
                    "model_answer": "Adds two numbers",
                    "rubric": [{"id": "r1", "point": "Sums inputs", "pts": 1}]
                }
            ]
        }]
    });
    let raw = serde_json::to_vec(&bank).unwrap();
    std::fs::write(&bank_path, &raw).unwrap();

    // Static validator warns on missing oracle without breaking existing banks.
    let (errors, warnings) = validate(&raw, &base_info(), &["m1".to_owned()], dir.path());
    assert!(errors.is_empty(), "unexpected errors: {errors:?}");
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("c1.missing_oracle") && w.contains("oracle")),
        "expected missing oracle warning in {warnings:?}"
    );

    let report = verify_bank_oracles(&bank_path, &StubSandbox { unavailable: false });
    assert_eq!(report.checked, 2);
    assert_eq!(report.passed, 1);
    assert_eq!(report.skipped, 0);
    assert_eq!(report.failures.len(), 1);
    assert_eq!(report.failures[0].variant_id, "c1.bad");
    assert_eq!(report.failures[0].scope, "tests");

    let skipped = verify_bank_oracles(&bank_path, &StubSandbox { unavailable: true });
    assert_eq!(skipped.checked, 0);
    assert_eq!(skipped.skipped, 2);
    assert!(skipped.failures.is_empty());
}
