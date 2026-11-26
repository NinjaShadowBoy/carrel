//! Go `internal/pdf` behaviour ported to the Rust PDFium path.
//!
//! Pure logic is always exercised offline. The one test that opens a real PDF
//! skips itself when the native PDFium library is not installed.

use carrel_rs::pdf::{self, BBox, CropBox, Page, PdfEngine, ScriptedPdfEngine};
use flate2::{Compression, write::ZlibEncoder};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;

fn write(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, bytes).unwrap();
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(width, height)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

/// The tiny PDF from Go's `internal/pdf/text_test.go`: valid xref, text and
/// drawn path segments, so it can be used without any fixture files.
fn tiny_pdf(lines: &[&str], paths: usize) -> Vec<u8> {
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [4 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
    ];
    let mut content = String::from("BT /F1 18 Tf 72 720 Td 22 TL\n");
    for line in lines {
        let _ = writeln!(content, "({line}) Tj T*");
    }
    content.push_str("ET\n");
    for k in 0..paths {
        let x = 100 + k * 3;
        let _ = writeln!(content, "{x} 100 m {x} 300 l S");
    }
    objects.push(
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
         /Resources << /Font << /F1 3 0 R >> >> /Contents 5 0 R >>"
            .to_owned(),
    );
    objects.push(format!(
        "<< /Length {} >>\nstream\n{content}endstream",
        content.len()
    ));

    let mut out = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        let _ = write!(&mut out, "{} 0 obj\n{object}\nendobj\n", i + 1);
    }
    let xref = out.len();
    let _ = write!(
        &mut out,
        "xref\n0 {}\n0000000000 65535 f \n",
        objects.len() + 1
    );
    for offset in offsets {
        let _ = writeln!(&mut out, "{offset:010} 00000 n ");
    }
    let _ = write!(
        &mut out,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    );
    out
}

#[test]
fn page_count_matches_go_plain_and_object_stream_scan() {
    let dir = tempfile::tempdir().unwrap();
    let plain = b"%PDF-1.4\n1 0 obj << /Type /Pages /Kids [2 0 R 3 0 R] /Count 2 >> endobj\n\
        2 0 obj << /Type /Page /Parent 1 0 R >> endobj\n\
        3 0 obj <</Type/Page/Parent 1 0 R>> endobj\n\
        4 0 obj\n<</Type/PageLabel/S/D/St 1>>\nendobj\n\
        5 0 obj\n<</Type/PageLabel/S/D/St 2>>\nendobj\n%%EOF";
    let path = dir.path().join("a.pdf");
    write(&path, plain);
    assert_eq!(pdf::page_count(&path).unwrap(), 2);

    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(b"<< /Type /Page /Parent 1 0 R >> << /Type /Page >> << /Type /Page >>")
        .unwrap();
    let compressed = encoder.finish().unwrap();
    let mut stream = b"%PDF-1.5\n1 0 obj << /Type /Pages /Count 3 >> endobj\n\
        4 0 obj << /Type /ObjStm /N 3 /Filter /FlateDecode >>\nstream\n"
        .to_vec();
    stream.extend_from_slice(&compressed);
    stream.extend_from_slice(b"\nendstream\nendobj\n%%EOF");
    let path = dir.path().join("b.pdf");
    write(&path, &stream);
    assert_eq!(pdf::page_count(&path).unwrap(), 3);

    let path = dir.path().join("c.pdf");
    write(&path, b"hello");
    let error = pdf::page_count(&path).unwrap_err().to_string();
    assert_eq!(error, "not a PDF");
}

#[test]
fn clean_text_applies_go_symbol_fixes() {
    assert_eq!(
        pdf::clean_text("Independent recovery \u{00de} non-blocking\r\nA \u{00db} B  \n\n\n\nend"),
        "Independent recovery \u{21d2} non-blocking\nA \u{21d4} B\n\nend"
    );
}

#[test]
fn analyze_ignores_template_images_like_go() {
    let logo = BBox {
        l: 0.9,
        b: 0.9,
        r: 1.0,
        t: 1.0,
    };
    let background = BBox {
        l: 0.0,
        b: 0.0,
        r: 1.0,
        t: 0.4,
    };
    let mut pages: Vec<Page> = (1..=6)
        .map(|n| Page {
            n,
            text: "text ".repeat(20),
            boxes: vec![logo, background],
            paths: 10,
            ..Page::default()
        })
        .collect();
    pages[2].boxes.push(BBox {
        l: 0.2,
        b: 0.2,
        r: 0.6,
        t: 0.6,
    });
    pages[5].text.clear();
    pages[5].boxes.push(BBox {
        l: 0.0,
        b: 0.0,
        r: 1.0,
        t: 1.0,
    });

    let verdicts = pdf::analyze(&pages);
    for (i, verdict) in verdicts.iter().enumerate() {
        assert_eq!(verdict.needs_vision(), i == 2 || i == 5, "page {}", i + 1);
    }
    assert!(verdicts[5].no_text);
}

#[test]
fn strip_repeated_removes_running_lines_like_go() {
    let topics = [
        "Fragmentation",
        "Replication",
        "Two-phase commit",
        "Deadlocks",
        "Recovery",
        "Query caching",
    ];
    let mut pages: Vec<Page> = topics
        .iter()
        .enumerate()
        .map(|(i, topic)| Page {
            n: i as i32 + 1,
            text: format!(
                "Distributed DBMS Ch.10/{}\n{topic}\nEvery slide ends with this line.\nAbout {} in a distributed database.",
                41 + i,
                topic.to_lowercase()
            ),
            ..Page::default()
        })
        .collect();
    pdf::strip_repeated(&mut pages);
    assert!(!pages[0].text.contains("Distributed DBMS"));
    assert!(!pages[0].text.contains("Every slide"));
    assert!(pages[0].text.contains("Fragmentation"));
    assert!(pages[0].text.contains("About fragmentation"));
    assert!(!pages[4].text.trim().is_empty());
}

#[test]
fn crop_box_parsing_matches_go_bounds() {
    let box_ = pdf::parse_crop_box("0.1, 0.2, 0.5, 0.6").unwrap();
    assert!((box_.x - 0.1).abs() < 1e-9);
    assert!((box_.y - 0.2).abs() < 1e-9);
    assert!((box_.w - 0.5).abs() < 1e-9);
    assert!((box_.h - 0.6).abs() < 1e-9);

    let clamped = pdf::parse_crop_box("0.7,0.8,0.6,0.5").unwrap();
    assert!((clamped.w - 0.3).abs() < 1e-9);
    assert!((clamped.h - 0.2).abs() < 1e-9);

    for bad in [
        "",
        "0.1,0.2,0.3",
        "0.1,0.2,0.3,abc",
        "-0.1,0.2,0.5,0.5",
        "1.0,0.2,0.5,0.5",
        "0.1,-0.2,0.5,0.5",
        "0.1,1.0,0.5,0.5",
        "0.1,0.2,0,0.5",
        "0.1,0.2,0.5,-0.1",
    ] {
        assert!(pdf::parse_crop_box(bad).is_err(), "{bad}");
    }
}

#[test]
fn auto_crop_box_converts_pdf_coordinates_and_filters_templates() {
    let logo = BBox {
        l: 0.02,
        b: 0.90,
        r: 0.14,
        t: 0.98,
    };
    let figure = BBox {
        l: 0.15,
        b: 0.20,
        r: 0.85,
        t: 0.70,
    };
    let pages: Vec<Page> = [vec![logo], vec![logo], vec![logo, figure], vec![logo]]
        .into_iter()
        .enumerate()
        .map(|(i, boxes)| Page {
            n: i as i32 + 1,
            boxes,
            ..Page::default()
        })
        .collect();

    let got = pdf::auto_crop_box(&pages, 3);
    assert!((got.x - 0.13).abs() < 1e-6, "{got:?}");
    assert!((got.y - 0.28).abs() < 1e-6, "{got:?}");
    assert!((got.w - 0.74).abs() < 1e-6, "{got:?}");
    assert!((got.h - 0.54).abs() < 1e-6, "{got:?}");
    assert_eq!(
        pdf::auto_crop_box(&pages, 1),
        CropBox {
            x: 0.04,
            y: 0.12,
            w: 0.92,
            h: 0.80,
        }
    );
}

#[test]
fn crop_page_uses_auto_boxes_and_engine_render() {
    let engine = ScriptedPdfEngine::new()
        .with_pages(
            "a.pdf",
            vec![Page {
                n: 1,
                boxes: vec![BBox {
                    l: 0.15,
                    b: 0.20,
                    r: 0.85,
                    t: 0.70,
                }],
                ..Page::default()
            }],
        )
        .with_png("a.pdf", 1, png(200, 100));

    let auto = pdf::crop_page(&engine, "a.pdf", 1, None, true, 100).unwrap();
    assert!((auto.box_.x - 0.13).abs() < 1e-6, "{:?}", auto.box_);
    assert!((auto.box_.y - 0.28).abs() < 1e-6, "{:?}", auto.box_);
    assert_eq!((auto.width, auto.height), (148, 54));
    assert!(auto.png.starts_with(&[0x89, b'P', b'N', b'G']));

    let explicit = pdf::crop_page(
        &engine,
        "a.pdf",
        1,
        Some(CropBox {
            x: 0.0,
            y: 0.0,
            w: 0.5,
            h: 0.5,
        }),
        true,
        100,
    )
    .unwrap();
    assert_eq!((explicit.width, explicit.height), (100, 50));
    assert_eq!(
        engine.calls(),
        vec![
            "pages:a.pdf".to_owned(),
            "render_png:a.pdf:[1]@100".to_owned(),
            "render_png:a.pdf:[1]@100".to_owned(),
        ]
    );
}

#[test]
fn native_pdfium_reads_text_and_renders_when_library_is_available() {
    if !pdf::PdfiumEngine::available() {
        eprintln!("SKIP: native PDFium library is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let source = tiny_pdf(
        &["Fragmentation in a distributed database", "Second page"],
        60,
    );
    write(&dir.path().join("t.pdf"), &source);
    let engine = pdf::PdfiumEngine::new(dir.path());

    let pages = engine.pages("t.pdf").unwrap();
    assert_eq!(pages.len(), 1);
    assert!(pages[0].text.contains("Fragmentation"));
    assert!(pages[0].paths >= 60);
    let rendered = engine.render_png("t.pdf", &[1], 50).unwrap();
    assert!(rendered[&1].starts_with(&[0x89, b'P', b'N', b'G']));
    assert!(engine.render_png("t.pdf", &[2], 50).unwrap().is_empty());
}
