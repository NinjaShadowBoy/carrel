use super::assets::{asset_command, is_in_study_dir};
use super::commands::*;
use super::serve::*;
use super::*;
use axum::{
    body::{Body, to_bytes},
    http::{Request, header},
};
use carrel_rs::{api, app};
use std::path::{Path, PathBuf};
use tower::ServiceExt;

fn test_state() -> (tempfile::TempDir, app::AppState) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("carrel.json"), "{}").unwrap();
    let state = app::AppState::new(dir.path(), "test").unwrap();
    (dir, state)
}

fn request(uri: &str) -> Request<Body> {
    Request::builder()
        .uri(uri)
        .header(header::HOST, "localhost:4517")
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn courses_empty_with_no_store() {
    let (_dir, state) = test_state();
    let response = api::app(state, PathBuf::new())
        .oneshot(request("/api/courses"))
        .await
        .unwrap();

    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(&body[..], b"[]");
}

#[tokio::test]
async fn unknown_api_route_is_json_404() {
    let (_dir, state) = test_state();
    let response = api::app(state, PathBuf::new())
        .oneshot(request("/api/nope"))
        .await
        .unwrap();

    assert_eq!(response.status(), 404);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/json; charset=utf-8"
    );
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&body).unwrap()["error"],
        "not found"
    );
}

#[tokio::test]
async fn foreign_host_is_forbidden() {
    let (_dir, state) = test_state();
    let request = Request::builder()
        .uri("/api/courses")
        .header(header::HOST, "evil.example")
        .body(Body::empty())
        .unwrap();
    let response = api::app(state, PathBuf::new())
        .oneshot(request)
        .await
        .unwrap();

    assert_eq!(response.status(), 403);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(&body[..], b"forbidden host");
}

#[test]
fn visual_subcommands_parse() {
    let cli = Cli::try_parse_from(["carrel-rs", "guide", "crop"]).unwrap();
    match cli.command {
        Commands::Guide { names } => assert_eq!(names, vec!["crop".to_owned()]),
        _ => panic!("expected guide"),
    }
    let cli = Cli::try_parse_from(["carrel-rs", "render", "--lang", "fr", "a.fig.json"]).unwrap();
    match cli.command {
        Commands::Render { lang, files, .. } => {
            assert_eq!(lang.as_deref(), Some("fr"));
            assert_eq!(files.len(), 1);
        }
        _ => panic!("expected render"),
    }
    let cli = Cli::try_parse_from(["carrel-rs", "crop", "C", "a.pdf", "24", "out"]).unwrap();
    assert!(matches!(cli.command, Commands::Crop { dpi: 200, .. }));
    let cli = Cli::try_parse_from(["carrel-rs", "validate", "C"]).unwrap();
    match cli.command {
        Commands::Validate { course } => assert_eq!(course, PathBuf::from("C")),
        _ => panic!("expected validate"),
    }
    let cli = Cli::try_parse_from(["carrel-rs", "doctor"]).unwrap();
    assert!(matches!(cli.command, Commands::Doctor));

    let cli = Cli::try_parse_from([
        "carrel-rs",
        "search",
        "C",
        "two phase commit",
        "--k",
        "3",
        "--lessons",
    ])
    .unwrap();
    match cli.command {
        Commands::Search {
            course,
            query,
            k,
            lessons,
        } => {
            assert_eq!(course, PathBuf::from("C"));
            assert_eq!(query, "two phase commit");
            assert_eq!(k.get(), 3);
            assert!(lessons);
        }
        _ => panic!("expected search"),
    }
    let cli = Cli::try_parse_from(["carrel-rs", "pages", "C", "Cours1.pdf", "9-12"]).unwrap();
    match cli.command {
        Commands::Pages {
            course,
            file,
            range,
        } => {
            assert_eq!(course, PathBuf::from("C"));
            assert_eq!(file, "Cours1.pdf");
            assert_eq!(range, "9-12");
        }
        _ => panic!("expected pages"),
    }
    let cli = Cli::try_parse_from(["carrel-rs", "search", "C", "q", "--k", "0"]);
    assert!(cli.is_err());

    let cli = Cli::try_parse_from([
        "carrel-rs",
        "serve",
        "--library",
        ".",
        "--no-browser",
        "--lan",
        "--lan-port",
        "4581",
        "--lan-bind",
        "127.0.0.1",
    ])
    .unwrap();
    match cli.command {
        Commands::Serve {
            no_browser,
            lan,
            lan_port,
            lan_bind,
            ..
        } => {
            assert!(no_browser);
            assert!(lan);
            assert_eq!(lan_port, 4581);
            assert_eq!(lan_bind, "127.0.0.1");
        }
        _ => panic!("expected serve"),
    }

    let norm_empty = normalize_cli_args(vec!["carrel-rs".into()]);
    assert_eq!(norm_empty, vec!["carrel-rs", "serve"]);
    let norm_flags = normalize_cli_args(vec![
        "carrel-rs".into(),
        "--port".into(),
        "8080".into(),
        "--no-browser".into(),
    ]);
    assert!(matches!(
        Cli::try_parse_from(norm_flags).unwrap().command,
        Commands::Serve {
            port: 8080,
            no_browser: true,
            ..
        }
    ));
    let norm_help = normalize_cli_args(vec!["carrel-rs".into(), "--help".into()]);
    assert_eq!(norm_help, vec!["carrel-rs", "--help"]);
    let cli = Cli::try_parse_from(["carrel-rs", "visual", "guide", "structure"]).unwrap();
    assert!(matches!(
        cli.command,
        Commands::Visual {
            action: VisualAction::Guide { .. }
        }
    ));

    let cli = Cli::try_parse_from(["carrel-rs", "serve", "--no-library"]).unwrap();
    assert!(matches!(
        cli.command,
        Commands::Serve {
            library: None,
            no_library: true,
            ..
        }
    ));
    assert!(Cli::try_parse_from(["carrel-rs", "serve", "--library", ".", "--no-library"]).is_err());
}

#[test]
fn serve_library_falls_back_to_first_recent_library() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first");
    let second = dir.path().join("second");
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    std::fs::write(first.join("carrel.json"), "{}").unwrap();
    std::fs::write(second.join("carrel.json"), "{}").unwrap();
    let stale = dir.path().join("missing").to_string_lossy().into_owned();

    assert_eq!(
        choose_library_root(
            Some(second.clone()),
            &[first.to_string_lossy().into_owned()]
        )
        .unwrap(),
        std::path::absolute(&second).unwrap()
    );
    assert_eq!(
        choose_library_root(None, &[stale.clone(), first.to_string_lossy().into_owned()]).unwrap(),
        std::path::absolute(&first).unwrap()
    );
    assert_eq!(
        choose_library_root(None, &[stale]).unwrap_err(),
        "no library configured: pass --library or set a recent library"
    );
}

#[test]
fn recompute_subcommand_parses() {
    let cli = Cli::try_parse_from(["carrel-rs", "recompute", "C"]).unwrap();
    match cli.command {
        Commands::Recompute { course } => assert_eq!(course, PathBuf::from("C")),
        _ => panic!("expected recompute"),
    }
}

#[test]
fn recompute_rebuilds_progress_with_history() {
    let dir = tempfile::tempdir().unwrap();
    let course = dir.path().join("C");
    let study = course.join("study");
    let exam = study.join("exam");
    std::fs::create_dir_all(exam.join("attempts")).unwrap();
    std::fs::write(
        study.join("course.json"),
        r#"{"id":"C","primary_language":"en"}"#,
    )
    .unwrap();
    std::fs::write(
        exam.join("attempts").join("a1.json"),
        r#"{
                "id":"a1","course":"C","mode":"","kind":"","status":"submitted",
                "created":"2026-01-02T03:04:05Z","finished":"2026-01-02T03:14:05Z",
                "limit_min":0,"bank_version":{},
                "items":[{"n":1,"concept":"c1","concept_title":"C1","topic":"m1",
                    "variant":"c1.a","points":1.0,"sources":[],
                    "q":{"format":"mcq"},"answer":{},"auto":{"pts":1.0,"max":1.0}}]
            }"#,
    )
    .unwrap();

    assert_eq!(recompute_command(&course), 0);
    assert_eq!(
        recompute_output(&course).unwrap(),
        "1 concepts with history"
    );

    let bytes = std::fs::read(exam.join("progress.json")).unwrap();
    let progress: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(progress["course"], "C");
    assert_eq!(progress["concepts"]["c1"]["history"][0]["attempt"], "a1");
    assert_eq!(recompute_course(&study).unwrap(), 1);
}

#[test]
fn recompute_rejects_non_course_path() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("nope");
    let expected = format!(
        "{} is not a course folder (no study/course.json)",
        std::path::absolute(&input).unwrap().display()
    );

    assert_eq!(recompute_course(&input).unwrap_err(), expected);
    assert_eq!(recompute_command(&input), 1);
}

#[test]
fn lesson_folders_are_found_from_any_directory() {
    let dir = tempfile::tempdir().unwrap();
    let diagrams = dir.path().join("study/lessons/0001/diagrams");
    std::fs::create_dir_all(&diagrams).unwrap();
    for given in ["lessons/0001/diagrams", "study/lessons/0001/diagrams"] {
        assert_eq!(in_course(given.into(), Some(dir.path())), diagrams);
    }
    let absent = PathBuf::from("lessons/none");
    assert_eq!(in_course(absent.clone(), Some(dir.path())), absent);
    assert_eq!(in_course(absent.clone(), None), absent);
}

#[test]
fn merge_subcommands_parse() {
    for (kind, expected) in [("glossary", "glossary"), ("bank", "bank")] {
        let cli = Cli::try_parse_from(["carrel-rs", kind, "add", "C", "input.json"]).unwrap();
        match cli.command {
            Commands::Glossary { action } | Commands::Bank { action } => match action {
                MergeAction::Add { course, file } => {
                    assert_eq!(course, PathBuf::from("C"));
                    assert_eq!(file, PathBuf::from("input.json"));
                    assert_eq!(
                        expected,
                        if kind == "glossary" {
                            "glossary"
                        } else {
                            "bank"
                        }
                    );
                }
            },
            _ => panic!("expected {kind}"),
        }
    }
    assert!(Cli::try_parse_from(["carrel-rs", "glossary"]).is_err());
}

#[test]
fn merge_output_merges_glossary_terms() {
    let dir = tempfile::tempdir().unwrap();
    let course = dir.path().join("Course");
    let study = course.join("study");
    std::fs::create_dir_all(study.join("exam")).unwrap();
    std::fs::write(
            study.join("course.json"),
            r#"{"title":"Bases","languages":["fr"],"primary_language":"fr","mode":"materials","created":"2026-01-01T00:00:00Z"}"#,
        )
        .unwrap();
    std::fs::write(
        study.join("syllabus.json"),
        r#"{"created":"2026-01-01T00:00:00Z","modules":[]}"#,
    )
    .unwrap();
    let input = br#"{"terms":[{"id":"t1","term":"Foo","definition":"Bar","lessons":[]}]}"#;

    assert_eq!(
        merge_output(&course, "glossary", input).unwrap(),
        "merged 1 glossary item(s)"
    );
    let doc: serde_json::Value =
        serde_json::from_slice(&std::fs::read(study.join("glossary.json")).unwrap()).unwrap();
    assert_eq!(doc["terms"][0]["id"], "t1");

    let input = br#"{"terms":[{"id":"t2","term":"Bar","definition":"Baz","lessons":[]}]}"#;
    assert_eq!(
        merge_output(&study, "glossary", input).unwrap(),
        "merged 1 glossary item(s)"
    );
    let doc: serde_json::Value =
        serde_json::from_slice(&std::fs::read(study.join("glossary.json")).unwrap()).unwrap();
    assert_eq!(doc["terms"][1]["id"], "t2");
}

#[test]
fn grade_subcommand_parses() {
    let cli = Cli::try_parse_from(["carrel-rs", "grade", "C", "a1", "grades.json"]).unwrap();
    match cli.command {
        Commands::Grade {
            course,
            attempt,
            file,
        } => {
            assert_eq!(course, PathBuf::from("C"));
            assert_eq!(attempt, "a1");
            assert_eq!(file, PathBuf::from("grades.json"));
        }
        _ => panic!("expected grade"),
    }
    assert!(Cli::try_parse_from(["carrel-rs", "grade", "C", "a1"]).is_err());
}

#[test]
fn grade_output_applies_manual_grades() {
    let dir = tempfile::tempdir().unwrap();
    let course = dir.path().join("C");
    let exam = course.join("study").join("exam");
    std::fs::create_dir_all(exam.join("attempts")).unwrap();
    std::fs::write(
        course.join("study").join("course.json"),
        r#"{"id":"C","primary_language":"en"}"#,
    )
    .unwrap();
    std::fs::write(
            exam.join("attempts").join("a1.json"),
            r#"{
                "id":"a1","course":"C","mode":"screen","kind":"exam","status":"submitted",
                "created":"2026-01-02T03:04:05Z","limit_min":0,"bank_version":{},
                "items":[{"n":1,"concept":"c1","concept_title":"C1","topic":"m1","variant":"v1",
                    "points":2,"sources":[],"q":{"format":"short","rubric":[{"id":"r1","pts":2,"point":"x"}]},
                    "answer":{"text":"attempted"}}]
            }"#,
        )
        .unwrap();
    let grades = dir.path().join("grades.json");
    std::fs::write(
        &grades,
        r#"{"items":{"1":{"points":[{"id":"r1","award":0.5}],"feedback":"ok"}}}"#,
    )
    .unwrap();

    assert_eq!(
        grade_result(&course, "a1", &grades).unwrap().0,
        "a1: graded, 10.00/20, pending 0"
    );
    let bytes = std::fs::read(exam.join("attempts").join("a1.json")).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(saved["status"], "graded");
    assert_eq!(saved["items"][0]["grading"]["grader"], "manual");
    assert_eq!(saved["items"][0]["grading"]["pts"], 1.0);
    assert!(exam.join("progress.json").is_file());
}

#[test]
fn grade_missing_file_applies_empty_grades_and_finalizes() {
    let dir = tempfile::tempdir().unwrap();
    let course = dir.path().join("C");
    let exam = course.join("study").join("exam");
    std::fs::create_dir_all(exam.join("attempts")).unwrap();
    std::fs::write(
        course.join("study").join("course.json"),
        r#"{"id":"C","primary_language":"en"}"#,
    )
    .unwrap();
    std::fs::write(
            exam.join("attempts").join("a1.json"),
            r#"{
                "id":"a1","course":"C","mode":"screen","kind":"exam","status":"submitted",
                "created":"2026-01-02T03:04:05Z","limit_min":0,"bank_version":{},
                "items":[{"n":1,"concept":"c1","concept_title":"C1","topic":"m1","variant":"v1",
                    "points":2,"sources":[],"q":{"format":"short","rubric":[{"id":"r1","pts":2,"point":"x"}]},
                    "answer":{"text":"attempted"}}]
            }"#,
        )
        .unwrap();

    let (line, skipped) = grade_result(&course, "a1", &dir.path().join("absent.json")).unwrap();
    assert!(skipped);
    assert!(line.contains("not graded: [1]"), "{line}");
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(exam.join("attempts").join("a1.json")).unwrap())
            .unwrap();
    assert_eq!(saved["status"], "submitted");
    assert_eq!(saved["items"][0]["grading"]["status"], "error");
    assert!(exam.join("progress.json").is_file());
}

#[test]
fn grade_missing_items_use_go_spacing() {
    let dir = tempfile::tempdir().unwrap();
    let course = dir.path().join("C");
    let exam = course.join("study").join("exam");
    std::fs::create_dir_all(exam.join("attempts")).unwrap();
    std::fs::write(
        course.join("study").join("course.json"),
        r#"{"id":"C","primary_language":"en"}"#,
    )
    .unwrap();
    let items = (1..=2)
            .map(|n| {
                format!(
                    r#"{{"n":{n},"concept":"c{n}","concept_title":"C{n}","topic":"m","variant":"v","points":2,"sources":[],"q":{{"format":"short","rubric":[{{"id":"r","pts":2,"point":"x"}}]}},"answer":{{"text":"attempted"}}}}"#
                )
            })
            .collect::<Vec<_>>()
            .join(",");
    std::fs::write(
            exam.join("attempts").join("a1.json"),
            format!(
                r#"{{"id":"a1","course":"C","mode":"screen","kind":"exam","status":"submitted","created":"2026-01-02T03:04:05Z","limit_min":0,"bank_version":{{}},"items":[{items}]}}"#
            ),
        )
        .unwrap();
    let grades = dir.path().join("grades.json");
    std::fs::write(&grades, "{}").unwrap();

    let (line, skipped) = grade_result(&course, "a1", &grades).unwrap();
    assert!(skipped);
    assert!(line.contains("\nnot graded: [1 2]"), "{line}");
}

#[test]
fn version_subcommand_parses() {
    let cli = Cli::try_parse_from(["carrel-rs", "version"]).unwrap();
    assert!(matches!(cli.command, Commands::Version));
    assert_eq!(version_output(), env!("CARREL_VERSION"));
    assert!(is_version_alias(std::ffi::OsStr::new("--version")));
    assert!(is_version_alias(std::ffi::OsStr::new("-v")));
    assert!(!is_version_alias(std::ffi::OsStr::new("serve")));
}

#[test]
fn pending_subcommand_parses() {
    let cli = Cli::try_parse_from(["carrel-rs", "pending", "C"]).unwrap();
    match cli.command {
        Commands::Pending { course } => assert_eq!(course, PathBuf::from("C")),
        _ => panic!("expected pending"),
    }
    assert!(Cli::try_parse_from(["carrel-rs", "pending"]).is_err());
}

#[test]
fn pending_output_is_pretty_json_ending_in_newline() {
    let dir = tempfile::tempdir().unwrap();
    let course = dir.path().join("C");
    let study = course.join("study");
    let exam = study.join("exam");
    std::fs::create_dir_all(exam.join("attempts")).unwrap();
    std::fs::write(
        study.join("course.json"),
        r#"{"id":"C","primary_language":"en"}"#,
    )
    .unwrap();

    assert_eq!(pending_output(&course).unwrap(), "[]\n");

    std::fs::write(
            exam.join("attempts").join("a1.json"),
            r#"{
                "id":"a1","course":"C","mode":"screen","kind":"exam","status":"submitted",
                "created":"2026-01-02T03:04:05Z","limit_min":0,"bank_version":{},
                "lang":"fr","needs_transcription":true,
                "items":[{"n":1,"concept":"c1","concept_title":"C1","topic":"m1","variant":"v1","points":1,
                    "q":{"format":"short","rubric":[{"id":"r1","pts":1,"point":"x"}]},"answer":{}}]
            }"#,
        )
        .unwrap();

    let text = pending_output(&course).unwrap();
    assert!(text.ends_with("\n]\n"), "{text}");
    assert!(
            text.starts_with(
                "[\n  {\n    \"attempt\": \"a1\",\n    \"mode\": \"screen\",\n    \"lang\": \"fr\",\n    \"needs_transcription\": true,\n    \"scans\": "
            ),
            "{text}"
        );
    let shape: serde_json::Value = serde_json::from_str(text.trim_end()).unwrap();
    assert_eq!(shape[0]["attempt"], "a1");
    assert_eq!(shape[0]["lang"], "fr");
    assert_eq!(shape[0]["needs_transcription"], true);
    assert_eq!(shape[0]["items"][0]["n"], 1);
    assert_eq!(shape[0]["items"][0]["rubric"][0]["id"], "r1");
    assert_eq!(pending_command(&course), 0);
}

#[test]
fn pending_rejects_non_course_path() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("nope");
    let expected = format!(
        "{} is not a course folder (no study/course.json)",
        std::path::absolute(&input).unwrap().display()
    );

    assert_eq!(pending_course(&input).unwrap_err(), expected);
    assert_eq!(pending_command(&input), 1);
}

#[test]
fn asset_and_icon_subcommands_parse_and_check_study_jail() {
    let cli = Cli::try_parse_from(["carrel-rs", "asset", "search", "--pack", "elec", "resistor"])
        .unwrap();
    assert!(matches!(
        cli.command,
        Commands::Asset {
            action: AssetAction::Search { .. }
        }
    ));

    let cli = Cli::try_parse_from([
        "carrel-rs",
        "asset",
        "fetch",
        "elec:resistor",
        "C/study/r.svg",
        "--size",
        "48",
    ])
    .unwrap();
    assert!(matches!(
        cli.command,
        Commands::Asset {
            action: AssetAction::Fetch { .. }
        }
    ));

    let cli = Cli::try_parse_from([
        "carrel-rs",
        "asset",
        "resolve",
        "--dir",
        "C/study/diagrams/assets",
        "r=elec:resistor",
    ])
    .unwrap();
    assert!(matches!(
        cli.command,
        Commands::Asset {
            action: AssetAction::Resolve { .. }
        }
    ));

    let cli = Cli::try_parse_from(["carrel-rs", "icon", "search", "rust"]).unwrap();
    assert!(matches!(cli.command, Commands::Icon { .. }));
    let cli =
        Cli::try_parse_from(["carrel-rs", "icon", "devicon:rust", "C/study/rust.svg"]).unwrap();
    assert!(matches!(cli.command, Commands::Icon { .. }));

    assert!(is_in_study_dir(Path::new("C/study/diagrams/r.svg")));
    assert!(!is_in_study_dir(Path::new("C/outside/r.svg")));
    assert!(!is_in_study_dir(Path::new("C/study/../outside/r.svg")));
}

#[test]
fn offline_elec_asset_search_and_fetch_work_in_study_dir() {
    let dir = tempfile::tempdir().unwrap();
    let study_out = dir.path().join("C/study/diagrams/assets/resistor.svg");
    let resolve_dir = dir.path().join("C/study/diagrams/resolved");

    asset_command(AssetAction::Search {
        pack: "elec".to_owned(),
        query: vec!["resistor".to_owned()],
    })
    .unwrap();

    asset_command(AssetAction::Fetch {
        size: 48,
        spec: "elec:resistor".to_owned(),
        out: study_out.clone(),
    })
    .unwrap();
    assert!(study_out.is_file());

    asset_command(AssetAction::Resolve {
        dir: resolve_dir.clone(),
        size: 48,
        items: vec!["r=elec:resistor".to_owned(), "bat=elec:battery".to_owned()],
    })
    .unwrap();
    assert!(resolve_dir.join("r.svg").is_file());
    assert!(resolve_dir.join("bat.svg").is_file());

    let outside = dir.path().join("C/not_study/r.svg");
    assert!(
        asset_command(AssetAction::Fetch {
            size: 48,
            spec: "elec:resistor".to_owned(),
            out: outside,
        })
        .is_err()
    );
}

#[test]
fn tools_cli_parses_status_and_install() {
    let cli = Cli::try_parse_from(["carrel-rs", "tools", "status"]).unwrap();
    assert!(matches!(
        cli.command,
        Commands::Tools {
            action: ToolsAction::Status
        }
    ));

    let cli = Cli::try_parse_from(["carrel-rs", "tools", "install", "d2", "pdf"]).unwrap();
    assert!(matches!(
        cli.command,
        Commands::Tools {
            action: ToolsAction::Install { ref targets }
        } if targets == &["d2", "pdf"]
    ));
}
