use carrel_rs::{digest, visual};
use std::path::{Path, PathBuf};

// Minimal synthetic 200x100 RGB PNG (signature + IHDR + one compressed row set).
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 200, 0, 0, 0, 100, 8, 2,
    0, 0, 0, 76, 228, 232, 92, 0, 0, 0, 206, 73, 68, 65, 84, 120, 218, 237, 210, 49, 13, 0, 0, 8,
    4, 177, 87, 130, 18, 148, 224, 95, 8, 38, 24, 24, 154, 84, 193, 229, 82, 61, 112, 46, 18, 96,
    44, 140, 133, 177, 192, 88, 24, 11, 99, 129, 177, 48, 22, 198, 2, 99, 97, 44, 140, 5, 198, 194,
    88, 24, 11, 140, 133, 177, 48, 22, 24, 11, 99, 97, 44, 48, 22, 198, 194, 88, 96, 44, 140, 133,
    177, 192, 88, 24, 11, 99, 129, 177, 48, 22, 198, 2, 99, 97, 44, 140, 5, 198, 194, 88, 24, 11,
    140, 133, 177, 48, 22, 24, 11, 99, 97, 44, 48, 22, 198, 194, 88, 96, 44, 140, 133, 177, 192,
    88, 24, 11, 99, 129, 177, 48, 22, 198, 2, 99, 97, 44, 140, 5, 198, 194, 88, 24, 11, 140, 133,
    177, 48, 22, 24, 11, 99, 97, 44, 48, 22, 198, 194, 88, 96, 44, 140, 133, 177, 192, 88, 24, 11,
    99, 129, 177, 48, 22, 198, 2, 99, 97, 44, 140, 5, 198, 194, 88, 24, 11, 140, 133, 177, 48, 22,
    24, 11, 99, 97, 44, 48, 22, 198, 194, 88, 96, 44, 140, 133, 177, 192, 88, 24, 11, 99, 129, 177,
    48, 22, 198, 2, 99, 97, 44, 140, 5, 198, 194, 88, 24, 11, 140, 133, 177, 48, 22, 24, 11, 99,
    97, 169, 128, 177, 48, 22, 198, 2, 99, 97, 44, 140, 5, 198, 194, 88, 24, 11, 140, 197, 239,
    177, 22, 77, 212, 241, 171, 228, 206, 139, 239, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn write(path: &Path, contents: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

fn course(root: &Path, id: &str) -> (PathBuf, PathBuf) {
    let dir = root.join(id);
    let study = dir.join("study");
    write(&study.join("course.json"), b"{\"restricted\": false}");
    (dir, study)
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn crop_svg_from_synthetic_png() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    write(&dir.join("slide.crop.png"), PNG);
    let fig_path = dir.join("diagram.fig.json");
    let fig_data = br#"{"version":1,"engine":"crop","title":{"en":"Overview"},"terms":{"c1":"2pc-prepare"},"spec":{"source":"5-DistributedTransactions.pdf","page":24,"image":"slide.crop.png","callouts":[{"id":"c1","target":[0.5,0.5],"anchor":[0.5,0.5],"label":"Prepare phase $T_1$","term":"2pc-prepare","tone":"focus"}]}}"#;
    write(&fig_path, fig_data);

    assert_eq!(visual::png_dimensions(PNG).unwrap(), (200, 100));
    let fig = visual::parse_fig(fig_data).unwrap();
    let opts = visual::Options {
        lang: "en".to_owned(),
        ..visual::Options::default()
    };
    let svg = visual::render_crop(&fig_path, &fig, &opts).unwrap();
    let svg = String::from_utf8(svg).unwrap();

    for marker in [
        "data-carrel-engine=\"crop\"",
        "data:image/png;base64,",
        "viewBox=\"0 0 400.0 258.0\"",
        "data-label-id=\"c1\"",
        "data-region=\"c1\"",
        "data-term=\"2pc-prepare\"",
        "data-math=\"Prepare phase $T_1$\"",
        "Prepare phase T_1",
        "5-DistributedTransactions.pdf p. 24",
        "var(--diag-",
    ] {
        assert!(svg.contains(marker), "missing {marker}");
    }

    let long = br#"{"version":1,"engine":"crop","spec":{"image":"slide.crop.png","callouts":[{"id":"a","target":[0.5,0.5],"anchor":[0.5,0.5],"label":"a very long annotation with several words that must wrap into multiple lines"},{"id":"b","target":[0.5,0.5],"anchor":[0.5,0.5],"label":"a very long annotation with several words that must wrap into multiple lines"}]}}"#;
    let fig = visual::parse_fig(long).unwrap();
    let svg = String::from_utf8(visual::render_crop(&fig_path, &fig, &opts).unwrap()).unwrap();
    assert!(svg.contains("<tspan "));
    let metrics = visual::analyze_svg(svg.as_bytes(), "crop", "");
    assert!(
        !metrics
            .warnings
            .iter()
            .any(|w| w.contains("overlapping") || w.contains("clipping"))
    );
}

#[test]
fn guide_tree() {
    let all = visual::guide("all").unwrap();
    assert!(!all.is_empty());
    let names = visual::guide_engines();
    assert!(names.len() >= 9);
    for name in names {
        let doc = visual::guide(name).unwrap();
        assert!(!doc.is_empty(), "empty guide for {name}");
        assert!(all.contains(name), "guide tree omits {name}");
    }
    for removed in ["nope", "puml", "atlas", "scene", "plot", "geo", "assets"] {
        let err = visual::guide(removed).unwrap_err().to_string();
        assert!(err.contains("unknown visual guide"), "{removed}: {err}");
    }
    let crop = visual::guide("crop").unwrap();
    assert!(crop.contains("carrel crop") && crop.contains("normalized"));
    assert!(visual::guide("d2").unwrap().contains("direction: right"));
    assert!(visual::guide("structure").unwrap().contains("timeline"));
}

#[test]
fn digest_status_and_read_only_index() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write(
        &root.join("carrel.json"),
        br#"{"restricted_folders":["R"]}"#,
    );
    let (course_dir, study) = course(root, "C");
    let pdf_rel = "slides/a.pdf";
    let pdf = course_dir.join(pdf_rel);
    let bytes = b"%PDF-1.7 test";
    write(&pdf, bytes);
    let index = format!(
        "{{\"files\":{{\"{pdf_rel}\":{{\"sha256\":\"{}\",\"size\":{},\"pages\":2,\"digested\":\"2026-11-23T10:00:00+01:00\"}}}}}}",
        sha256_hex(bytes),
        bytes.len()
    );
    let index_path = study.join("digest/index.json");
    write(&index_path, index.as_bytes());
    write(
        &study.join("digest/slides/a.pdf.md"),
        b"# a\n\n## p. 1\n\nOne\n\n## p. 2\n\nTwo\n",
    );

    let before = std::fs::read(&index_path).unwrap();
    let rows = digest::course_digests(root, "C", &[]).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].state, "ready");
    assert_eq!(rows[0].pages, 2);
    assert_eq!(rows[0].digest, "digest/slides/a.pdf.md");
    assert_eq!(std::fs::read(&index_path).unwrap(), before);

    write(&pdf, b"%PDF-1.7 test+");
    let rows = digest::course_digests(root, "C", &[]).unwrap();
    assert_eq!(rows[0].state, "stale");
    std::fs::remove_file(study.join("digest/slides/a.pdf.md")).unwrap();
    assert_eq!(
        digest::course_digests(root, "C", &[]).unwrap()[0].state,
        "stale"
    );
    write(&index_path, b"{\"files\":{}}");
    assert_eq!(
        digest::course_digests(root, "C", &[]).unwrap()[0].state,
        "missing"
    );

    let (r_course, r_study) = course(root, "R");
    write(&r_course.join("secret.pdf"), b"%PDF restricted");
    write(&r_study.join("digest/index.json"), b"{}");
    assert!(digest::course_digests(root, "R", &[]).unwrap().is_empty());
    assert!(digest::course_pdfs(root, "R", &[]).unwrap().is_empty());
    assert!(digest::course_digests(root, "../C", &[]).is_err());
}

#[test]
fn digest_pages_ranges() {
    let tmp = tempfile::tempdir().unwrap();
    let study = tmp.path().join("study");
    write(
        &study.join("digest/slides/a.pdf.md"),
        b"# a\n\n## p. 1\n\nIntro\n\n## p. 2\n\n### Two\n\ntext\n\n## p. 3\n\nThree\n",
    );
    let got = digest::pages(&study, "slides/a.pdf", 2, 3);
    assert!(got.starts_with("## p. 2\n\n### Two"), "{got}");
    assert!(got.contains("## p. 3\n\nThree"), "{got}");
    assert!(!got.contains("Intro"));
    assert_eq!(digest::pages(&study, "slides/a.pdf", 7, 9), "");
    assert_eq!(digest::pages(&study, "nope.pdf", 1, 1), "");
    assert_eq!(digest::pages(&study, "slides/a.pdf", 3, 1), "");

    assert_eq!(
        digest::source_pages("GDGE/2-BDReparties.pdf p.9-14"),
        Some(("GDGE/2-BDReparties.pdf".to_owned(), 9, 14))
    );
    assert_eq!(
        digest::source_pages("slides/Cours 1.PDF p. 3 - 5"),
        Some(("slides/Cours 1.PDF".to_owned(), 3, 5))
    );
    assert_eq!(digest::source_pages("pgvector README, Querying"), None);

    assert_eq!(digest::parse_page_range("4").unwrap(), (4, 4));
    assert_eq!(digest::parse_page_range(" 2-3 ").unwrap(), (2, 3));
    assert!(digest::parse_page_range("4,7").is_err());
    assert!(digest::parse_page_range("4-").is_err());
}

#[test]
fn digest_missing_files() {
    assert_eq!(
        digest::missing("## p. 1\nx\n## p. 2\n## p. 5\n", 7),
        vec![3, 4, 6, 7]
    );
    assert!(digest::missing("## p. 1\n## p. 2\n", 2).is_empty());
    assert_eq!(
        digest::markdown_path("slides/a.pdf"),
        "digest/slides/a.pdf.md"
    );

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write(&root.join("carrel.json"), b"{}");
    let (course, study) = course(root, "C");
    write(&course.join("b.PDF"), b"%PDF");
    write(&course.join("slides/a.pdf"), b"%PDF");
    write(&course.join("notes.md"), b"notes");
    write(&study.join("cache/skip.pdf"), b"%PDF");
    let mut found = digest::pdfs(&course, &[]).unwrap();
    found.sort();
    assert_eq!(found, vec!["b.PDF".to_owned(), "slides/a.pdf".to_owned()]);
    assert_eq!(
        digest::pdfs(&course, &["*.pdf".to_owned()]).unwrap(),
        vec!["slides/a.pdf".to_owned()]
    );
    assert!(digest::pdfs(&course, &["../*.pdf".to_owned()]).is_err());
}

#[test]
fn removed_tier_b_engines_are_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let removed = ["chem", "chart", "geo", "wave", "atlas", "scene", "plot"];

    // 1. render_single_file rejects every removed figure engine.
    for engine in removed {
        let fig = root.join(format!("{engine}.fig.json"));
        write(
            &fig,
            format!(r#"{{"version":1,"engine":"{engine}","spec":{{}}}}"#).as_bytes(),
        );
        let err = visual::render_single_file(&fig, Some("en"))
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("unsupported diagram engine")
                && err.contains(engine)
                && err.contains("d2")
                && err.contains("structure")
                && err.contains("crop"),
            "{engine}: {err}"
        );
    }

    // 2. library::validate rejects removed engines without a pre-rendered .svg,
    // and only warns when a pre-rendered .svg is already present.
    let (course_dir, study) = course(root, "C");
    let lesson_dir = study.join("lessons/0001-intro");
    let diag_dir = lesson_dir.join("diagrams");
    let exam_diag_dir = study.join("exam/diagrams");
    write(&study.join("mission.md"), b"# Mission\n");
    write(
        &study.join("syllabus.json"),
        br#"{"modules":[{"id":"m1","title":"M1","lessons":[{"id":"0001-intro","title":"Intro"}]}]}"#,
    );
    write(&study.join("glossary.json"), br#"{"terms":[]}"#);
    write(
        &study.join("course.json"),
        br#"{"title":"C","languages":["en"],"primary_language":"en","mode":"materials"}"#,
    );
    write(
        &lesson_dir.join("lesson.json"),
        br#"{"id":"0001-intro","title":"Intro","objectives":["O1"]}"#,
    );

    let mut md = String::from("# Intro\n");
    let mut bank_variants = Vec::new();
    for engine in removed {
        let fig_json = format!(r#"{{"version":1,"engine":"{engine}","spec":{{}}}}"#);
        write(
            &diag_dir.join(format!("{engine}.fig.json")),
            fig_json.as_bytes(),
        );
        md.push_str(&format!(
            "\n```diagram\n{{\"src\":\"{engine}.fig.json\"}}\n```\n"
        ));
        write(
            &exam_diag_dir.join(format!("e_{engine}.fig.json")),
            fig_json.as_bytes(),
        );
        bank_variants.push(serde_json::json!({
            "id": format!("c1.{engine}"),
            "format": "short",
            "prompt": "Explain",
            "diagram": {"src": format!("exam/diagrams/e_{engine}.fig.json")},
            "rubric": [{"id": "r1", "pts": 1, "point": "Key point"}],
            "model_answer": "M"
        }));
    }
    // Pre-rendered SVG next to a legacy .fig.json should warn, not error.
    write(
        &diag_dir.join("legacy.fig.json"),
        br#"{"version":1,"engine":"chem","spec":{}}"#,
    );
    write(
        &diag_dir.join("legacy.svg"),
        br#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#,
    );
    md.push_str("\n```diagram\n{\"src\":\"legacy.fig.json\"}\n```\n");
    write(
        &exam_diag_dir.join("e_legacy.fig.json"),
        br#"{"version":1,"engine":"chart","spec":{}}"#,
    );
    write(
        &exam_diag_dir.join("e_legacy.svg"),
        br#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#,
    );
    bank_variants.push(serde_json::json!({
        "id": "c1.legacy",
        "format": "short",
        "prompt": "Explain",
        "diagram": {"src": "exam/diagrams/e_legacy.fig.json"},
        "rubric": [{"id": "r1", "pts": 1, "point": "Key point"}],
        "model_answer": "M"
    }));

    write(&lesson_dir.join("lesson.en.md"), md.as_bytes());
    let mut concepts = Vec::new();
    for (idx, variant) in bank_variants.into_iter().enumerate() {
        let cid = format!("c{}", idx + 1);
        concepts.push(serde_json::json!({
            "id": cid,
            "topic": "m1",
            "title": format!("C{}", idx + 1),
            "sources": ["s p.1"],
            "variants": [
                variant,
                {
                    "id": format!("{cid}.mcq"),
                    "format": "mcq",
                    "choice_points": 1,
                    "prompt": "Pick",
                    "options": ["A", "B"],
                    "key": 0,
                    "model_answer": "A"
                }
            ]
        }));
    }
    write(
        &study.join("exam/bank.json"),
        serde_json::to_vec(&serde_json::json!({
            "topics": [{"id": "m1", "title": "M1"}],
            "concepts": concepts
        }))
        .unwrap()
        .as_slice(),
    );

    let report = carrel_rs::library::validate::validate_course(&course_dir);
    assert_eq!(
        report.errors.len(),
        removed.len() * 2,
        "expected only removed-engine errors (lesson + exam): {:?}",
        report.errors
    );
    for engine in removed {
        assert!(
            report.errors.iter().any(|e| {
                e.contains(&format!("{engine}.fig.json"))
                    && !e.contains(&format!("e_{engine}.fig.json"))
                    && e.contains("unsupported diagram engine")
            }),
            "lesson error missing for {engine}: {:?}",
            report.errors
        );
        assert!(
            report.errors.iter().any(|e| {
                e.contains(&format!("e_{engine}.fig.json"))
                    && e.contains("unsupported diagram engine")
            }),
            "exam bank error missing for {engine}: {:?}",
            report.errors
        );
    }
    assert!(
        !report.errors.iter().any(|e| e.contains("legacy.fig.json")),
        "pre-rendered lesson svg should not error: {:?}",
        report.errors
    );
    assert!(
        report.warnings.iter().any(|w| {
            w.contains("legacy.fig.json")
                && !w.contains("e_legacy.fig.json")
                && w.contains("unsupported diagram engine")
        }),
        "pre-rendered lesson svg should warn: {:?}",
        report.warnings
    );
    assert!(
        !report
            .errors
            .iter()
            .any(|e| e.contains("e_legacy.fig.json")),
        "pre-rendered exam svg should not error: {:?}",
        report.errors
    );
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.contains("e_legacy.fig.json") && w.contains("unsupported diagram engine")),
        "pre-rendered exam svg should warn: {:?}",
        report.warnings
    );
}

#[test]
fn structure_svg_renders_semantic_labels() {
    let tmp = tempfile::tempdir().unwrap();
    let fig_path = tmp.path().join("stack.fig.json");
    let fig_data = br#"{"version":1,"engine":"structure","title":{"en":"Protocol Stack"},"spec":{"layout":"stack","items":[{"id":"app","label":{"en":"Application"}},{"id":"net","label":{"en":"Network"}}]}}"#;
    write(&fig_path, fig_data);
    let target = visual::render_single_file(&fig_path, Some("en"))
        .unwrap()
        .expect("structure must produce sibling svg");
    let svg = std::fs::read_to_string(target).unwrap();
    assert!(svg.contains(r#"data-carrel-engine="structure""#));
    assert!(svg.contains(r#"data-label-id="app""#));
    assert!(svg.contains(r#"data-region="net""#));
}

fn raster(w: u32, h: u32) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(w, h)
        .write_to(&mut buf, image::ImageFormat::Png)
        .unwrap();
    buf.into_inner()
}

#[test]
fn diagram_render_writes_and_replaces_the_svg_stamp() {
    use carrel_rs::visual::{ScriptedDiagramEngine, render_diagram};

    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("a.d2");
    write(&source, b"a -> b");
    let target = tmp.path().join("a.svg");
    let engine = ScriptedDiagramEngine::new().with_svg("a.d2", b"<svg><g/></svg>".to_vec());

    let first = render_diagram(&engine, &source).unwrap();
    assert_eq!(first.engine, "d2");
    assert!(!first.redrawn);
    let written = std::fs::read_to_string(&target).unwrap();
    assert_eq!(written.matches("carrel:generated=").count(), 1, "{written}");
    assert!(written.trim_end().ends_with("</svg>"));

    let second = render_diagram(&engine, &source).unwrap();
    assert!(second.redrawn);
    let rewritten = std::fs::read_to_string(&target).unwrap();
    assert_eq!(
        rewritten.matches("carrel:generated=").count(),
        1,
        "{rewritten}"
    );
    assert_eq!(engine.calls().len(), 4);
}

#[test]
fn production_raster_cropper_uses_the_pdf_engine_seam() {
    use carrel_rs::pdf::ScriptedPdfEngine;
    use carrel_rs::visual::{ProductionRasterCropper, RasterCropper};
    use std::sync::Arc;

    let engine = Arc::new(ScriptedPdfEngine::new().with_png("slides/a.pdf", 2, raster(200, 100)));
    let cropper = ProductionRasterCropper::with_engine(engine.clone(), 150);
    let crop = cropper
        .crop("slides/a.pdf", 2, Some("0.25,0.5,0.5,0.25"))
        .unwrap();
    assert_eq!((crop.width, crop.height), (100, 25));
    assert_eq!(visual::png_dimensions(&crop.png).unwrap(), (100, 25));
    assert_eq!(
        engine.calls(),
        vec!["render_png:slides/a.pdf:[2]@150".to_owned()]
    );
    assert!(cropper.crop("slides/a.pdf", 0, None).is_err());
}

#[test]
fn write_svg_replaces_an_earlier_stamp_atomically() {
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("a.svg");
    visual::write_svg(&target, b"<svg><!-- carrel:generated=old -->\n<g/></svg>\n").unwrap();
    let written = std::fs::read_to_string(&target).unwrap();
    assert_eq!(written.matches("carrel:generated=").count(), 1, "{written}");
    assert!(!written.contains("old"), "{written}");
    assert!(written.trim_end().ends_with("</svg>"));
    assert!(!tmp.path().join("a.svg.tmp").exists());
}

#[test]
fn crop_command_refuses_restricted_courses_before_any_render() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write(
        root.join("carrel.json").as_path(),
        br#"{"restricted_folders":["R"]}"#,
    );
    let (restricted, _) = course(root, "R");
    write(&restricted.join("secret.pdf"), b"%PDF");
    let out = restricted.join("study/secret");
    let error = visual::crop_command(&restricted, "secret.pdf", 1, &out, None, false, 200)
        .unwrap_err()
        .to_string();
    assert!(error.contains("restricted"), "{error}");
    assert!(!restricted.join("study/secret.crop.png").exists());
}
