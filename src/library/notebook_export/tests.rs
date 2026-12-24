use super::*;
use std::fs;

fn setup_course(root: &Path, id: &str, restricted: bool) -> std::path::PathBuf {
    let course = root.join(id);
    let study = course.join("study");
    fs::create_dir_all(study.join("digest")).unwrap();
    fs::create_dir_all(study.join("lessons/0001-intro")).unwrap();
    fs::create_dir_all(study.join("reference")).unwrap();
    fs::create_dir_all(study.join("records")).unwrap();
    fs::create_dir_all(study.join("exam/attempts")).unwrap();
    fs::write(
        study.join("course.json"),
        serde_json::json!({
            "title": "Distributed Systems",
            "short": "AR",
            "languages": ["fr", "en"],
            "primary_language": "en",
            "mode": "materials",
            "restricted": restricted,
            "level": "M1"
        })
        .to_string(),
    )
    .unwrap();
    course
}

#[test]
fn safe_filename_strips_unsafe_characters() {
    assert_eq!(
        safe_filename("Cloud Fundamentals", ExportFormat::Txt),
        "cloud-fundamentals-notebooklm.txt"
    );
    assert_eq!(
        safe_filename("GDGE", ExportFormat::Md),
        "gdge-notebooklm.md"
    );
    assert_eq!(
        safe_filename("///", ExportFormat::Txt),
        "course-notebooklm.txt"
    );
}

#[test]
fn format_parser_defaults_to_txt_and_rejects_unknown() {
    assert_eq!(ExportFormat::parse(None).unwrap(), ExportFormat::Txt);
    assert_eq!(ExportFormat::parse(Some("")).unwrap(), ExportFormat::Txt);
    assert_eq!(ExportFormat::parse(Some("md")).unwrap(), ExportFormat::Md);
    assert!(ExportFormat::parse(Some("pdf")).is_err());
}

#[test]
fn refuses_restricted_course_from_course_json_and_carrel_json() {
    let tmp = tempfile::tempdir().unwrap();
    setup_course(tmp.path(), "SEC", true);
    let lib = Library::open(tmp.path()).unwrap();
    assert!(matches!(
        export_course_notebook(&lib, tmp.path(), "SEC", ExportFormat::Txt),
        Err(NotebookExportError::Restricted)
    ));

    let tmp2 = tempfile::tempdir().unwrap();
    setup_course(tmp2.path(), "SSI", false);
    fs::write(
        tmp2.path().join("carrel.json"),
        r#"{"restricted_folders":["SSI"]}"#,
    )
    .unwrap();
    let lib2 = Library::open(tmp2.path()).unwrap();
    assert!(matches!(
        export_course_notebook(&lib2, tmp2.path(), "SSI", ExportFormat::Txt),
        Err(NotebookExportError::Restricted)
    ));
}

#[test]
fn exports_full_tiered_context_and_excludes_in_progress_secrets() {
    let tmp = tempfile::tempdir().unwrap();
    let course = setup_course(tmp.path(), "GDGE", false);
    let study = course.join("study");

    fs::write(
        course.join("notes.txt"),
        "Remember 2PC blocks on coordinator crash",
    )
    .unwrap();
    fs::write(
        course.join("tp1-answer.py"),
        "def broken_solution(): return 42\n",
    )
    .unwrap();
    fs::write(course.join("slides.pdf"), b"%PDF-1.4 binary").unwrap();
    fs::write(
        study.join("materials.json"),
        serde_json::json!({
            "version": 1,
            "rules": [
                {"path": "slides.pdf", "role": "course", "by": "learner"},
                {"path": "notes.txt", "role": "notes", "by": "learner"},
                {"path": "tp1-answer.py", "role": "work", "by": "learner"}
            ],
            "files": {
                "slides.pdf": {"size": 15, "first_seen": "2026-01-01", "planned": true},
                "notes.txt": {"size": 38, "first_seen": "2026-01-01", "planned": false},
                "tp1-answer.py": {"size": 32, "first_seen": "2026-01-01", "planned": false}
            },
            "scanned": "2026-01-01"
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        study.join("digest/slides.pdf.md"),
        "# slides.pdf\n\n## p. 1\n- Validation a deux phases (2PC)\n",
    )
    .unwrap();
    fs::write(
        study.join("digest/index.json"),
        r#"{"slides.pdf":{"pages":12,"model":"local"}}"#,
    )
    .unwrap();
    fs::write(study.join("mission.md"), "## Goal\nPass GDGE exam.\n").unwrap();
    fs::write(
        study.join("syllabus.json"),
        serde_json::json!({
            "modules": [{
                "id": "tx",
                "title": {"en": "Transactions", "fr": "Transactions distribuées"},
                "lessons": [{
                    "id": "0001-intro",
                    "title": {"en": "2PC", "fr": "Validation à deux phases"},
                    "concepts": ["2pc"]
                }]
            }]
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        study.join("glossary.json"),
        serde_json::json!({
            "terms": [{
                "id": "2pc",
                "term": {"fr": "validation à deux phases", "en": "two-phase commit"},
                "definition": {"en": "Atomic commit protocol"},
                "source": "slides.pdf p.1"
            }]
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        study.join("lessons/0001-intro/lesson.json"),
        r#"{"id":"0001-intro","title":{"en":"2PC","fr":"Validation à deux phases"}}"#,
    )
    .unwrap();
    fs::write(
        study.join("lessons/0001-intro/lesson.en.md"),
        "# Two-Phase Commit\n\nCoordinator sends PREPARE.\n",
    )
    .unwrap();
    fs::write(
        study.join("lessons/0001-intro/progress.json"),
        r#"{"status":"done","quiz":{"q1":{"answer":1,"correct":false}}}"#,
    )
    .unwrap();
    fs::write(
            study.join("lessons/0001-intro/threads.json"),
            r#"{"threads":[{"id":"t1","kind":"ask","status":"answered","lang":"en","messages":[{"role":"learner","text":"Is 2PC non-blocking?","at":"2026-01-02"},{"role":"tutor","text":"No, it blocks if coordinator crashes.","at":"2026-01-02"}]}]}"#,
        )
        .unwrap();
    fs::write(
        study.join("reference/cheatsheet.en.md"),
        "# Cheatsheet\n\n2PC = blocking.\n",
    )
    .unwrap();
    fs::write(
        study.join("records/0001-mistake.md"),
        "# 0001 Confuses 2PC with 3PC\nDate: 2026-01-02\n",
    )
    .unwrap();
    fs::write(
        study.join("exam/bank.json"),
        serde_json::json!({
            "topics": [{"id": "tx", "title": {"en": "Transactions"}}],
            "concepts": [{
                "id": "2pc",
                "topic": "tx",
                "title": {"en": "2PC"},
                "variants": [{
                    "id": "v1",
                    "format": "short",
                    "prompt": {"en": "Explain 2PC blocking"},
                    "model_answer": {"en": "SECRET_BANK_MODEL_ANSWER"},
                    "key": "SECRET_BANK_KEY",
                    "oracle": "SECRET_ORACLE",
                    "tests": ["SECRET_TEST"]
                }]
            }]
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
            study.join("exam/progress.json"),
            r#"{"concepts":{"2pc":{"box":1,"reps":2,"stability":3.2,"difficulty":6.5,"lapses":1,"seen":3,"confident_error":true,"due":"2020-01-01","history":[{"r":0.25}]}}}"#,
        )
        .unwrap();
    fs::write(
            study.join("exam/attempts/a-finished.json"),
            serde_json::json!({
                "id": "a-finished",
                "kind": "exam",
                "mode": "online",
                "status": "graded",
                "created": "2026-01-01T10:00:00Z",
                "finished": "2026-01-01T10:30:00Z",
                "score": {"pts": 1.0, "max": 4.0, "on20": 5.0, "pending_items": 0},
                "items": [{
                    "n": 1,
                    "concept": "2pc",
                    "points": 4.0,
                    "q": {"prompt": {"en": "Explain 2PC blocking"}},
                    "answer": "WRONG_STUDENT_ANSWER_2PC_NEVER_BLOCKS",
                    "grading": {"status": "graded", "pts": 1.0, "max": 4.0, "feedback": "Incorrect: 2PC blocks."}
                }]
            })
            .to_string(),
        )
        .unwrap();
    fs::write(
            study.join("exam/attempts/a-active.json"),
            serde_json::json!({
                "id": "a-active",
                "status": "in_progress",
                "items": [{
                    "n": 1,
                    "concept": "2pc",
                    "q": {"prompt": "ACTIVE_PROMPT_LEAK", "key": "ACTIVE_KEY_LEAK", "rubric": [{"point": "ACTIVE_RUBRIC_LEAK"}], "model_answer": "ACTIVE_MODEL_LEAK", "explanation": "ACTIVE_EXPLANATION_LEAK", "oracle": "ACTIVE_ORACLE_LEAK", "tests": ["ACTIVE_TEST_LEAK"]},
                    "answer": "ACTIVE_LEARNER_DRAFT"
                }]
            })
            .to_string(),
        )
        .unwrap();

    let lib = Library::open(tmp.path()).unwrap();
    let result = export_course_notebook(&lib, tmp.path(), "GDGE", ExportFormat::Txt).unwrap();

    assert_eq!(result.filename, "gdge-notebooklm.txt");
    assert_eq!(result.content_type, "text/plain; charset=utf-8");
    assert_eq!(result.stats.in_progress_attempts_excluded, 1);
    assert_eq!(result.stats.finished_attempts_included, 1);
    assert_eq!(result.stats.digests_included, 1);
    assert_eq!(result.stats.lessons_included, 1);
    assert_eq!(result.stats.references_included, 1);
    assert_eq!(result.stats.threads_included, 1);

    let text = &result.content;
    // Trust tier framing present.
    assert!(text.contains("TIER 1 — SOURCE OF TRUTH"));
    assert!(text.contains("TIER 1B — GENERATED ASSESSMENT BANK"));
    assert!(
        text.contains("Secret fields omitted because an exam attempt is currently in progress.")
    );
    assert!(text.contains("TIER 2 — HINTS ONLY"));
    assert!(text.contains("TIER 3 — LEARNER WORK (NOT SOURCE OF TRUTH!)"));
    assert!(text.contains("Validation a deux phases (2PC)"));
    assert!(text.contains("validation à deux phases"));
    assert!(text.contains("Remember 2PC blocks on coordinator crash"));
    assert!(text.contains("def broken_solution(): return 42"));
    assert!(text.contains("WRONG_STUDENT_ANSWER_2PC_NEVER_BLOCKS"));
    assert!(text.contains("BEGIN TIER 3 — LEARNER ANSWER"));
    assert!(text.contains("Is 2PC non-blocking?"));
    assert!(text.contains("confident_error"));

    // Zero secrets leaked from in-progress attempt OR bank while attempt is active.
    for leak in [
        "ACTIVE_PROMPT_LEAK",
        "ACTIVE_KEY_LEAK",
        "ACTIVE_RUBRIC_LEAK",
        "ACTIVE_MODEL_LEAK",
        "ACTIVE_EXPLANATION_LEAK",
        "ACTIVE_ORACLE_LEAK",
        "ACTIVE_TEST_LEAK",
        "ACTIVE_LEARNER_DRAFT",
        "SECRET_BANK_MODEL_ANSWER",
        "SECRET_BANK_KEY",
        "SECRET_ORACLE",
        "SECRET_TEST",
    ] {
        assert!(!text.contains(leak), "leaked secret token: {leak}");
    }
}

#[test]
fn includes_bank_answers_when_no_attempt_is_in_progress() {
    let tmp = tempfile::tempdir().unwrap();
    let course = setup_course(tmp.path(), "AR", false);
    fs::write(
        course.join("study/exam/bank.json"),
        serde_json::json!({
            "topics": [{"id": "t1", "title": "Lamport"}],
            "concepts": [{
                "id": "clocks",
                "topic": "t1",
                "title": "Logical Clocks",
                "variants": [{
                    "id": "v1",
                    "format": "short",
                    "prompt": "Define happens-before",
                    "model_answer": "Strict partial order",
                    "explanation": "Lamport 1978"
                }]
            }]
        })
        .to_string(),
    )
    .unwrap();

    let lib = Library::open(tmp.path()).unwrap();
    let result = export_course_notebook(&lib, tmp.path(), "AR", ExportFormat::Md).unwrap();
    assert_eq!(result.filename, "ar-notebooklm.md");
    assert_eq!(result.content_type, "text/markdown; charset=utf-8");
    assert!(result.content.contains("Strict partial order"));
    assert!(result.content.contains("Lamport 1978"));
}
