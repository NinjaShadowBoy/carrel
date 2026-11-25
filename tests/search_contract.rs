// `search.rs` is deliberately self-contained; include only its foundations.

use carrel_rs::search::{KIND_LESSON, KIND_PAGE, Options};
use carrel_rs::{digest, search};
use std::path::Path;

fn course(name: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let study = dir.path().join("study");
    std::fs::create_dir_all(study.join("digest")).unwrap();
    std::fs::write(
        study.join("course.json"),
        r#"{"title":{"fr":"Cours","en":"Course"},"languages":["fr","en"],"restricted":false}"#,
    )
    .unwrap();
    std::fs::write(
        study.join("materials.json"),
        format!(
            r#"{{"rules":[{{"path":{},"role":"course","by":"ai"}}]}}"#,
            serde_json::to_string(name.strip_suffix(".md").unwrap()).unwrap()
        ),
    )
    .unwrap();
    dir
}

#[test]
fn page_hit_lines_and_snippet_match_go() {
    let dir = course("Cours1.pdf.md");
    let study = dir.path().join("study");
    std::fs::write(
        study.join("digest").join("Cours1.pdf.md"),
        "## p. 3\n### Two phase commit\nA two phase commit blocks the coordinator  while the\nparticipant waits.\n",
    )
    .unwrap();

    let hits = search::search(
        dir.path(),
        "two phase commit",
        &Options {
            k: 5,
            kinds: vec![KIND_PAGE],
            files: Vec::new(),
        },
    );
    let rendered = search::render_hits(&hits);
    let lines: Vec<&str> = rendered.lines().collect();
    assert_eq!(lines.len(), 2);
    let head = lines[0]
        .strip_prefix("Cours1.pdf p. 3 (")
        .unwrap()
        .strip_suffix(')')
        .unwrap();
    assert!(head.parse::<f64>().unwrap() > 0.0);
    assert_eq!(
        lines[1],
        "  ### Two phase commit A two phase commit blocks the coordinator while the participant waits."
    );
}

#[test]
fn lesson_hit_line_and_zero_hit_line_match_go() {
    let dir = course("Cours1.pdf.md");
    let lesson = dir.path().join("study").join("lessons").join("0001-a");
    std::fs::create_dir_all(&lesson).unwrap();
    std::fs::write(
        lesson.join("lesson.en.md"),
        "# Title\nIntro alpha\n\n## Two phase commit\nBody for the lesson.\n",
    )
    .unwrap();

    let hits = search::search(
        dir.path(),
        "two phase commit",
        &Options {
            k: 5,
            kinds: vec![KIND_LESSON],
            files: Vec::new(),
        },
    );
    let rendered = search::render_hits(&hits);
    assert!(rendered.starts_with("lesson 0001-a (en) \"Two phase commit\" ("));
    assert!(rendered.contains("\n  Body for the lesson.\n"));
    assert_eq!(search::render_hits(&[]), "no match\n");
    assert!(search::search(dir.path(), "   ", &Options::default()).is_empty());
}

#[test]
fn page_range_and_no_digest_lines_match_go() {
    assert_eq!(digest::parse_page_range("9-12").unwrap(), (9, 12));
    assert_eq!(
        digest::parse_page_range("0").unwrap_err().to_string(),
        "bad page range \"0\": want N or N-M"
    );
    assert_eq!(
        digest::parse_page_range("2-1").unwrap_err().to_string(),
        "bad page range \"2-1\": want N or N-M"
    );
    assert!(digest::parse_page_range("1 - 2").is_err());
    assert_eq!(
        search::no_digest_message("Cours1.pdf", 13, 14),
        "no digest pages for Cours1.pdf p. 13-14 (check the file name and the page range)"
    );

    let dir = course("Cours1.pdf.md");
    let study = dir.path().join("study");
    std::fs::write(
        study.join("digest").join("Cours1.pdf.md"),
        "## p. 9\n### A\nfirst\n\n## p. 12\n### B\nsecond\n",
    )
    .unwrap();
    assert_eq!(
        digest::pages(&study, "Cours1.pdf", 9, 12),
        "## p. 9\n### A\nfirst\n\n## p. 12\n### B\nsecond"
    );
    assert_eq!(digest::pages(&study, "Cours1.pdf", 13, 14), "");
}

#[test]
fn restricted_courses_are_refused_from_course_json_and_library_config() {
    let lib = tempfile::tempdir().unwrap();
    let course_dir = lib.path().join("C");
    let study = course_dir.join("study");
    std::fs::create_dir_all(&study).unwrap();
    std::fs::write(study.join("course.json"), r#"{"restricted":true}"#).unwrap();
    let expected = "C is a restricted course: search and pages do not read it";
    assert_eq!(
        search::restricted_error(&course_dir).as_deref(),
        Some(expected)
    );

    std::fs::write(study.join("course.json"), r#"{"restricted":false}"#).unwrap();
    assert_eq!(search::restricted_error(&course_dir), None);
    std::fs::write(
        lib.path().join("carrel.json"),
        r#"{"restricted_folders":["c"]}"#,
    )
    .unwrap();
    assert_eq!(
        search::restricted_error(&course_dir).as_deref(),
        Some(expected)
    );
}

#[test]
fn course_dir_accepts_a_study_folder() {
    let dir = course("Cours1.pdf.md");
    assert_eq!(
        search::course_dir(&dir.path().join("study")).unwrap(),
        std::path::absolute(dir.path()).unwrap()
    );
    assert!(search::course_dir(Path::new(".")).is_err());
}

#[test]
fn snippet_caps_runes_and_squeezes_whitespace() {
    let text = "  alpha\tbeta\n gamma  ";
    assert_eq!(search::snippet(text, 300), "alpha beta gamma");
    assert_eq!(search::snippet(text, 5), "alpha...");
    assert_eq!(search::snippet("éééé", 3), "ééé...");
}

#[test]
fn index_cache_reuses_until_a_source_changes() {
    let dir = course("Cours1.pdf.md");
    let digest = dir
        .path()
        .join("study")
        .join("digest")
        .join("Cours1.pdf.md");
    std::fs::write(&digest, "## p. 1\nalpha target\n").unwrap();
    let opt = Options {
        k: 5,
        kinds: vec![KIND_PAGE],
        files: Vec::new(),
    };

    assert_eq!(search::search(dir.path(), "alpha", &opt).len(), 1);
    let before = search::builds(dir.path());
    assert_eq!(search::search(dir.path(), "alpha", &opt).len(), 1);
    assert_eq!(
        search::builds(dir.path()),
        before,
        "unchanged sources rebuilt"
    );

    std::fs::write(&digest, "## p. 1\nalpha target alpha\n").unwrap();
    assert_eq!(search::search(dir.path(), "alpha", &opt).len(), 1);
    let after_size = search::builds(dir.path());
    assert!(after_size > before, "a size change did not rebuild");

    let modified = std::fs::metadata(&digest).unwrap().modified().unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .open(&digest)
        .unwrap()
        .set_modified(modified + std::time::Duration::from_secs(5))
        .unwrap();
    assert_eq!(search::search(dir.path(), "alpha", &opt).len(), 1);
    let after_mtime = search::builds(dir.path());
    assert!(
        after_mtime > after_size,
        "an mtime-only change did not rebuild"
    );

    let materials = dir.path().join("study").join("materials.json");
    let original = std::fs::read_to_string(&materials).unwrap();
    std::fs::write(&materials, format!("{original}\n")).unwrap();
    assert_eq!(search::search(dir.path(), "alpha", &opt).len(), 1);
    assert!(
        search::builds(dir.path()) > after_mtime,
        "a materials change did not rebuild"
    );
}

#[test]
fn rel_file_accepts_slash_native_absolute_and_course_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(root.join("5-Tx.pdf"), b"pdf").unwrap();
    std::fs::write(root.join("sub").join("other.pdf"), b"pdf").unwrap();
    let base = root.file_name().unwrap().to_string_lossy();

    assert_eq!(
        search::rel_file(root, "5-Tx.pdf").unwrap(),
        Path::new("5-Tx.pdf")
    );
    assert_eq!(
        search::rel_file(root, "sub/other.pdf").unwrap(),
        Path::new("sub/other.pdf")
    );
    assert_eq!(
        search::rel_file(root, "sub\\other.pdf").unwrap(),
        Path::new("sub/other.pdf")
    );
    // A safe internal `..` collapses like Go's path.Clean.
    assert_eq!(
        search::rel_file(root, "sub/../5-Tx.pdf").unwrap(),
        Path::new("5-Tx.pdf")
    );
    let absolute = root
        .join("sub")
        .join("other.pdf")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        search::rel_file(root, &absolute).unwrap(),
        Path::new("sub/other.pdf")
    );
    assert_eq!(
        search::rel_file(root, &format!("{base}/5-Tx.pdf")).unwrap(),
        Path::new("5-Tx.pdf")
    );

    let outside = tempfile::tempdir().unwrap();
    let outside = outside
        .path()
        .join("secret.pdf")
        .to_string_lossy()
        .into_owned();
    for bad in ["../secret.pdf", "../../secret.pdf", outside.as_str()] {
        assert!(search::rel_file(root, bad).is_err(), "{bad}");
    }
}

#[test]
fn role_check_keeps_course_and_exercise_but_drops_work() {
    let dir = course("ignored.pdf.md");
    std::fs::write(
        dir.path().join("study").join("materials.json"),
        r#"{"rules":[{"path":"cours.pdf","role":"course","by":"ai"},{"path":"tp.pdf","role":"exercise","by":"ai"},{"path":"rendu.pdf","role":"work","by":"learner"}]}"#,
    )
    .unwrap();

    for (file, expected) in [
        ("cours.pdf", "course"),
        ("tp.pdf", "exercise"),
        ("rendu.pdf", "work"),
    ] {
        let role = search::role(dir.path(), Path::new(file));
        assert_eq!(role, expected, "{file}");
        assert_eq!(
            search::role_weight(&role).is_some(),
            expected != "work",
            "{file}"
        );
    }
}
