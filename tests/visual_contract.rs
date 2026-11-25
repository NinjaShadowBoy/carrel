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
    assert!(names.len() >= 30);
    for name in names {
        let doc = visual::guide(name).unwrap();
        assert!(!doc.is_empty(), "empty guide for {name}");
        assert!(all.contains(name), "guide tree omits {name}");
    }
    let err = visual::guide("nope").unwrap_err().to_string();
    assert!(err.contains("unknown visual guide"), "{err}");
    let crop = visual::guide("crop").unwrap();
    assert!(crop.contains("carrel crop") && crop.contains("normalized"));
    assert!(visual::guide("scene").unwrap().contains("resistor"));
    assert!(!visual::guide("geo").unwrap().contains("conicConformal"));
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
fn tier_b_validation() {
    use serde_json::json;
    assert!(visual::validate_tier_b("chem", &json!({"layout":"molecule","smiles":"CCO"})).is_ok());
    let errors =
        visual::validate_tier_b("chem", &json!({"layout":"molecule","smiles":"C C"})).unwrap_err();
    assert_eq!(errors[0].field, "smiles");
    assert!(errors[0].message.contains("whitespace not allowed"));

    let chart = json!({"data":{"values":[{"a":1}]},"mark":"bar","encoding":{"x":{"field":"a"}}});
    assert!(visual::validate_tier_b("chart", &chart).is_ok());
    let errors = visual::validate_tier_b("chart", &json!({"mark":"bar"})).unwrap_err();
    assert_eq!(errors[0].field, "data");

    let geo = json!({"scope":"world","regions":[{"id":"FR","value":1}]});
    assert!(visual::validate_tier_b("geo", &geo).is_ok());
    let errors = visual::validate_tier_b("geo", &json!({"scope":"mars"})).unwrap_err();
    assert_eq!(errors[0].field, "scope");

    let wave = json!({"signal":[{"name":"clk","wave":"01p"}]});
    assert!(visual::validate_tier_b("wave", &wave).is_ok());
    let errors = visual::validate_tier_b("wave", &json!({"signal":[{"name":"clk","wave":"q"}]}))
        .unwrap_err();
    assert_eq!(errors[0].field, "signal[0].wave");
    assert_eq!(
        visual::validate_tier_b("plot", &json!({})).unwrap_err()[0].field,
        "engine"
    );
}

#[test]
fn cli_stubs_create_no_files() {
    let tmp = tempfile::tempdir().unwrap();
    let fig = tmp.path().join("diagram.fig.json");
    let svg = tmp.path().join("diagram.svg");
    let png = tmp.path().join("slide.crop.png");

    let err = visual::render_unported(&fig).unwrap_err().to_string();
    assert!(err.contains("unported in Rust port"), "{err}");
    let err = visual::crop_unported(&png).unwrap_err().to_string();
    assert!(err.contains("unported in Rust port"), "{err}");
    assert!(!fig.exists() && !svg.exists() && !png.exists());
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
fn atlas_bundles_normalized_crops() {
    use carrel_rs::visual::{AtlasRegion, crop_atlas};

    let regions = vec![
        AtlasRegion::new("left", "0,0,0.5,1").unwrap(),
        AtlasRegion::new("right", "0.5,0,0.5,1").unwrap(),
    ];
    let bundle = crop_atlas(&raster(100, 80), &regions).unwrap();
    assert_eq!(bundle.crops.len(), 2);
    assert_eq!((bundle.crops[0].2, bundle.crops[0].3), (50, 80));
    assert_eq!((bundle.crops[1].2, bundle.crops[1].3), (50, 80));
    let manifest: serde_json::Value = serde_json::from_str(&bundle.manifest()).unwrap();
    assert_eq!(manifest[0]["name"], "left");
    assert_eq!(manifest[1]["file"], "right.png");
    assert!(AtlasRegion::new("bad", "1,0,0.2,0.2").is_err());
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
