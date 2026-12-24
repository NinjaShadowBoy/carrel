use super::*;
use std::{path::Path, sync::Arc};

#[derive(Default)]
struct FakeRunner {
    outputs: std::sync::Mutex<Vec<CommandOutput>>,
    calls: std::sync::Mutex<Vec<CommandSpec>>,
}

impl FakeRunner {
    fn with(outputs: Vec<CommandOutput>) -> Self {
        Self {
            outputs: std::sync::Mutex::new(outputs),
            calls: std::sync::Mutex::new(Vec::new()),
        }
    }
}

impl PdfRunner for FakeRunner {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, PdfError> {
        self.calls.lock().unwrap().push(spec.clone());
        if let Some(last) = spec.args.last() {
            let path = Path::new(last);
            if spec.program == "pdftoppm" {
                std::fs::write(path.with_extension("png"), b"png bytes").unwrap();
            } else if spec.program == "mutool" && spec.args.first().is_some_and(|a| a == "draw") {
                let dir = Path::new(last).parent().unwrap();
                std::fs::write(dir.join("page-2.png"), b"png bytes").unwrap();
            }
        }
        Ok(self.outputs.lock().unwrap().remove(0))
    }
}

fn ok(stdout: &[u8]) -> CommandOutput {
    CommandOutput {
        stdout: stdout.to_vec(),
        stderr: Vec::new(),
        success: true,
    }
}

#[test]
fn pdfinfo_and_mutool_page_counts_parse() {
    assert_eq!(parse_page_count(b"Title: x\nPages: 12\n").unwrap(), 12);
    assert_eq!(parse_page_count(b"Pages: 3\n").unwrap(), 3);
    assert!(parse_page_count(b"Encrypted: yes\n").is_err());
    let pdf = Path::new("slides/a.pdf");
    assert_eq!(poppler_info_command(pdf).program, "pdfinfo");
    assert_eq!(
        poppler_text_command(pdf)
            .args
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        vec!["-layout", "-enc", "UTF-8", "slides/a.pdf", "-"]
    );
    assert_eq!(
        mutool_render_command(pdf, 4, 150, Path::new("tmp")).args[0],
        "draw"
    );
}

#[test]
fn split_text_pads_missing_pages() {
    let pages = split_page_text("one\x0ctwo\x0c", Some(3));
    assert_eq!(pages.len(), 3);
    assert_eq!(pages[1].text, "two");
    assert_eq!(pages[2].n, 3);
    assert!(pages[2].text.is_empty());
}

#[test]
fn poppler_command_seam_renders_pages() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("a.pdf"), b"%PDF fixture").unwrap();
    let runner = Arc::new(FakeRunner::with(vec![ok(b"Pages: 2\n"), ok(b"png bytes")]));
    let engine = ProductionPdfEngine::with_backend(tmp.path(), runner.clone(), PdfBackend::Poppler);
    assert_eq!(engine.page_count("a.pdf").unwrap(), 2);
    let png = engine.render_png("a.pdf", &[2], 180).unwrap();
    assert_eq!(png.get(&2).unwrap().as_slice(), b"png bytes");
    let calls = runner.calls.lock().unwrap();
    assert_eq!(calls[0].program, "pdfinfo");
    assert_eq!(calls[1].program, "pdftoppm");
    assert_eq!(calls[1].args[5], "2");
}

#[test]
fn analyze_and_strip_repeated_match_go() {
    let mut pages = vec![
        Page {
            n: 1,
            text: "Header 1/4\nTopic A with enough text on this slide for threshold".to_owned(),
            boxes: vec![BBox {
                l: 0.02,
                b: 0.02,
                r: 0.08,
                t: 0.08,
            }],
            paths: 2,
            ..Page::default()
        },
        Page {
            n: 2,
            text: "Header 2/4\nTopic B with enough text on this slide for threshold".to_owned(),
            boxes: vec![
                BBox {
                    l: 0.02,
                    b: 0.02,
                    r: 0.08,
                    t: 0.08,
                },
                BBox {
                    l: 0.1,
                    b: 0.2,
                    r: 0.7,
                    t: 0.6,
                },
            ],
            paths: 3,
            ..Page::default()
        },
        Page {
            n: 3,
            text: "Header 3/4\n".to_owned(),
            boxes: vec![BBox {
                l: 0.1,
                b: 0.1,
                r: 0.4,
                t: 0.4,
            }],
            paths: 2,
            ..Page::default()
        },
        Page {
            n: 4,
            text: "Header 4/4\nNormal slide content that is long enough to keep text layer"
                .to_owned(),
            boxes: vec![BBox {
                l: 0.02,
                b: 0.02,
                r: 0.08,
                t: 0.08,
            }],
            paths: 40,
            ..Page::default()
        },
    ];
    strip_repeated(&mut pages);
    assert!(!pages[0].text.contains("Header"));
    assert!(pages[0].text.contains("Topic A"));

    let verdicts = analyze(&pages);
    assert!(!verdicts[0].needs_vision());
    assert!(verdicts[1].figure);
    assert!(verdicts[2].no_text);
    assert!(verdicts[3].figure);
}

#[test]
fn install_poppler_windows_unpacks_zip_and_detects_managed_backend() {
    struct FakePdfDl {
        release: Vec<u8>,
        archive: Vec<u8>,
    }
    impl crate::download::Downloader for FakePdfDl {
        fn get(
            &self,
            url: &str,
            _accept: Option<&str>,
        ) -> Result<Vec<u8>, crate::download::DownloadError> {
            if url.contains("releases/latest") {
                Ok(self.release.clone())
            } else {
                Ok(self.archive.clone())
            }
        }
    }

    let mut buf = std::io::Cursor::new(Vec::new());
    {
        use std::io::Write as _;
        let mut zw = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default();
        for name in [
            "poppler-26.0/Library/bin/pdfinfo.exe",
            "poppler-26.0/Library/bin/pdftotext.exe",
            "poppler-26.0/Library/bin/pdftoppm.exe",
            "poppler-26.0/Library/bin/poppler.dll",
        ] {
            zw.start_file(name, opts).unwrap();
            zw.write_all(b"exe").unwrap();
        }
        zw.finish().unwrap();
    }
    let zip_bytes = buf.into_inner();
    let release = format!(
            r#"{{"assets":[{{"name":"Release-26.0.0-0.zip","browser_download_url":"https://example.test/poppler.zip","size":{}}}]}}"#,
            zip_bytes.len()
        )
        .into_bytes();

    let tmp = tempfile::tempdir().unwrap();
    let tools_dir = tmp.path().join("tools");
    let installed = install_poppler_windows_in(
        &tools_dir,
        &FakePdfDl {
            release,
            archive: zip_bytes,
        },
        &|_: &str| {},
    )
    .unwrap();
    assert_eq!(installed, managed_poppler_bin_in(&tools_dir));
    assert!(installed.join("poppler.dll").is_file());

    assert!(installed.join("pdftotext.exe").is_file());
    #[cfg(windows)]
    {
        struct NoToolsRunner;
        impl PdfRunner for NoToolsRunner {
            fn run(&self, _spec: &CommandSpec) -> Result<CommandOutput, PdfError> {
                Err(PdfError::Invalid("not installed".to_owned()))
            }
        }
        let detected = detect_backend_in(&tools_dir, &NoToolsRunner);
        assert_eq!(detected, PdfBackend::PopplerDir(installed));
    }
}
