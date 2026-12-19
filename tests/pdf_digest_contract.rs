use carrel_rs::digest;
use std::path::{Path, PathBuf};

const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 200, 0, 0, 0, 100, 8, 2,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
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

#[test]
fn scripted_pdf_pages_become_local_digest_and_index_entry() {
    use carrel_rs::pdf::{Page, PdfEngine, ScriptedPdfEngine};

    let tmp = tempfile::tempdir().unwrap();
    let (course_dir, study) = course(tmp.path(), "C");
    let rel = "slides/a.pdf";
    write(&course_dir.join(rel), b"%PDF-1.7 fixture");

    let engine = ScriptedPdfEngine::new()
        .with_pages(
            rel,
            vec![
                Page {
                    n: 1,
                    text: "Intro\r\nline".to_owned(),
                    ..Page::default()
                },
                Page {
                    n: 2,
                    text: String::new(),
                    ..Page::default()
                },
            ],
        )
        .with_png(rel, 2, PNG.to_vec());

    let pages = engine.pages(rel).unwrap();
    digest::write_local(&course_dir, rel, &pages).unwrap();
    let rendered = engine.render_png(rel, &[2], 150).unwrap();
    assert_eq!(rendered.get(&2).unwrap().as_slice(), PNG);

    let markdown = std::fs::read_to_string(study.join("digest/slides/a.pdf.md")).unwrap();
    assert!(markdown.starts_with("# slides/a.pdf\n"), "{markdown}");
    assert!(markdown.contains("## p. 1\n\nIntro\nline\n"), "{markdown}");
    assert!(
        markdown.contains("## p. 2\n\n(no text layer)\n"),
        "{markdown}"
    );
    assert!(markdown.trim_end().ends_with(" -->"), "{markdown}");
    assert_eq!(markdown.matches("carrel:created=").count(), 1, "{markdown}");
    assert_eq!(digest::missing(&markdown, 2), Vec::<i32>::new());

    let entry = digest::record_pending(&course_dir, rel, "scripted", &[2]).unwrap();
    assert_eq!(entry.pages, 2);
    assert_eq!(entry.model.as_deref(), Some("scripted"));
    assert_eq!(entry.figures_pending, vec![2]);
    assert!(!entry.digested.is_empty());
    let stored = digest::load(&study);
    assert_eq!(stored.files.get(rel), Some(&entry));

    let rows = digest::status_for(&course_dir, &[rel.to_owned()]).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].state, "stale");
    assert_eq!(rows[0].pages, 2);

    digest::record_pending(&course_dir, rel, "scripted", &[]).unwrap();
    let rows_done = digest::status_for(&course_dir, &[rel.to_owned()]).unwrap();
    assert_eq!(rows_done[0].state, "ready");
    assert_eq!(
        engine.calls(),
        vec![format!("pages:{rel}"), format!("render_png:{rel}:[2]@150"),]
    );
    assert!(!course_dir.join("slides/2.png").exists());
}

#[test]
fn default_pdf_engine_never_writes_or_renders() {
    use carrel_rs::pdf::{DefaultPdfEngine, PdfEngine, PdfError};

    let tmp = tempfile::tempdir().unwrap();
    let (course_dir, study) = course(tmp.path(), "C");
    let engine = DefaultPdfEngine;

    let pages = engine.pages("slides/a.pdf").unwrap_err();
    assert!(
        matches!(pages, PdfError::Unported(ref s) if s == "PDFium"),
        "{pages}"
    );
    assert!(pages.to_string().contains("PDFium"));
    let png = engine.render_png("slides/a.pdf", &[1], 200).unwrap_err();
    assert!(
        matches!(png, PdfError::Unported(ref s) if s == "PDFium"),
        "{png}"
    );

    assert!(!study.join("digest/index.json").exists());
    assert!(!study.join("digest/slides/a.pdf.md").exists());
    assert_eq!(std::fs::read_dir(&course_dir).unwrap().count(), 1);
}

#[test]
fn record_pending_rejects_unsafe_or_missing_digest() {
    let tmp = tempfile::tempdir().unwrap();
    let (course_dir, study) = course(tmp.path(), "C");
    let rel = "a.pdf";
    write(&course_dir.join(rel), b"%PDF");
    assert!(digest::record_pending(&course_dir, "../a.pdf", "m", &[]).is_err());
    assert!(digest::record_pending(&course_dir, rel, "m", &[]).is_err());
    write(
        &study.join("digest/a.pdf.md"),
        b"# a.pdf\nno page headings\n",
    );
    assert!(digest::record_pending(&course_dir, rel, "m", &[]).is_err());
    // A heading count alone is not enough: page 2 must not be skipped.
    write(
        &study.join("digest/a.pdf.md"),
        b"## p. 1\nOne\n\n## p. 3\nThree\n",
    );
    let error = digest::record_pending(&course_dir, rel, "m", &[])
        .unwrap_err()
        .to_string();
    assert_eq!(error, "the digest lacks pages 2 of 2", "{error}");
    assert!(!study.join("digest/index.json").exists());
}

#[test]
fn prepare_local_runs_extraction_write_and_index() {
    use carrel_rs::pdf::{Page, ScriptedPdfEngine};

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write(
        &root.join("carrel.json"),
        b"{\"restricted_folders\":[\"R\"]}",
    );
    let (course_dir, study) = course(root, "C");
    let rel = "slides/a.pdf";
    write(&course_dir.join(rel), b"%PDF-1.7 fixture");
    let engine = ScriptedPdfEngine::new().with_pages(
        rel,
        vec![
            Page {
                n: 1,
                text: "Hello".to_owned(),
                ..Page::default()
            },
            Page {
                n: 2,
                text: String::new(),
                ..Page::default()
            },
        ],
    );

    let entry = digest::prepare_local(&course_dir, rel, &engine).unwrap();
    let markdown = std::fs::read_to_string(study.join("digest/slides/a.pdf.md")).unwrap();
    assert!(markdown.contains("## p. 1\n\nHello"), "{markdown}");
    assert!(
        markdown.contains("## p. 2\n\n(no text layer)"),
        "{markdown}"
    );
    assert_eq!(entry.figures_pending, vec![2]);
    assert_eq!(digest::load(&study).files.get(rel), Some(&entry));
    assert_eq!(
        engine.calls(),
        vec![format!("pages:{rel}")],
        "write_local must consume the extracted pages, not re-open the PDF"
    );

    let (restricted, _) = course(root, "R");
    write(&restricted.join("secret.pdf"), b"%PDF");
    assert!(
        digest::prepare_local_in_library(root, "R", "secret.pdf", &engine)
            .is_err_and(|error| error.to_string().contains("restricted"))
    );
    assert!(!restricted.join("study/digest/secret.pdf.md").exists());
}
