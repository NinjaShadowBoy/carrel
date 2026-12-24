//! `PdfEngine` implementations: PDFium, the production fallback chain and the scripted test engine.

use super::commands::{
    checked_output, clamped_dpi, mutool_info_command, mutool_render_command, mutool_text_command,
    parse_page_count, pdfium_pages_command, pdfium_render_command, pdfium_text_command,
    poppler_info_command, poppler_info_command_in, poppler_render_command,
    poppler_render_command_in, poppler_text_command, poppler_text_command_in, split_page_text,
};
use super::tools::{PdfBackend, detect_backend_in, detect_pdf_tool, install_pdf_tools};
use super::{Page, PdfEngine, PdfError, PdfRunner, SystemPdfRunner, UNAVAILABLE, native};
use crate::fsutil;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

/// Offline stub: never opens or renders a PDF; production uses `production_engine`.
#[derive(Clone, Copy, Debug, Default)]
pub struct DefaultPdfEngine;

impl PdfEngine for DefaultPdfEngine {
    fn pages(&self, _pdf_rel: &str) -> Result<Vec<Page>, PdfError> {
        Err(PdfError::Unported("PDFium".to_owned()))
    }

    fn render_png(
        &self,
        _pdf_rel: &str,
        _pages: &[i32],
        _dpi: i32,
    ) -> Result<BTreeMap<i32, Vec<u8>>, PdfError> {
        Err(PdfError::Unported("PDFium".to_owned()))
    }
}

/// In-process PDFium engine: the Go port's text, figure and render path.
#[derive(Clone, Debug, Default)]
pub struct PdfiumEngine {
    root: PathBuf,
}

impl PdfiumEngine {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// True when the native PDFium library can be loaded.
    pub fn available() -> bool {
        native::available()
    }

    fn pdf(&self, pdf_rel: &str) -> Result<PathBuf, PdfError> {
        let path = fsutil::safe_join(&self.root, pdf_rel)?;
        if !path.is_file() {
            return Err(PdfError::Invalid(format!("PDF not found: {pdf_rel}")));
        }
        Ok(path)
    }
}

impl PdfEngine for PdfiumEngine {
    fn pages(&self, pdf_rel: &str) -> Result<Vec<Page>, PdfError> {
        native::pages(&self.pdf(pdf_rel)?)
    }

    fn render_png(
        &self,
        pdf_rel: &str,
        pages: &[i32],
        dpi: i32,
    ) -> Result<BTreeMap<i32, Vec<u8>>, PdfError> {
        if pages.iter().any(|page| *page < 1) {
            return Err(PdfError::Invalid("PDF pages are 1-based".into()));
        }
        native::render_png(&self.pdf(pdf_rel)?, pages, dpi)
    }
}

/// Production engine: in-process PDFium when installed, Poppler otherwise.
pub fn production_engine(root: impl Into<PathBuf>) -> Arc<dyn PdfEngine> {
    let root = root.into();
    if PdfiumEngine::available() {
        Arc::new(PdfiumEngine::new(root))
    } else {
        Arc::new(ProductionPdfEngine::new(root))
    }
}

/// Test-only double: fixture names map to page text and per-page PNG bytes.
#[derive(Debug, Default)]
pub struct ScriptedPdfEngine {
    pages: BTreeMap<String, Vec<Page>>,
    pngs: BTreeMap<(String, i32), Vec<u8>>,
    calls: std::sync::Mutex<Vec<String>>,
}

impl ScriptedPdfEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_pages(mut self, pdf_rel: &str, pages: Vec<Page>) -> Self {
        self.pages.insert(pdf_rel.to_owned(), pages);
        self
    }

    pub fn with_png(mut self, pdf_rel: &str, page: i32, png: Vec<u8>) -> Self {
        self.pngs.insert((pdf_rel.to_owned(), page), png);
        self
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn record(&self, call: String) {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(call);
    }
}

impl PdfEngine for ScriptedPdfEngine {
    fn pages(&self, pdf_rel: &str) -> Result<Vec<Page>, PdfError> {
        self.record(format!("pages:{pdf_rel}"));
        self.pages
            .get(pdf_rel)
            .cloned()
            .ok_or_else(|| PdfError::Invalid(format!("no scripted pages for {pdf_rel:?}")))
    }

    fn render_png(
        &self,
        pdf_rel: &str,
        pages: &[i32],
        dpi: i32,
    ) -> Result<BTreeMap<i32, Vec<u8>>, PdfError> {
        self.record(format!("render_png:{pdf_rel}:{pages:?}@{dpi}"));
        let mut out = BTreeMap::new();
        for page in pages {
            if let Some(png) = self.pngs.get(&(pdf_rel.to_owned(), *page)) {
                out.insert(*page, png.clone());
            }
        }
        Ok(out)
    }
}

/// PDF reads via one configured helper or a local CLI toolchain.
#[derive(Clone)]
pub struct ProductionPdfEngine {
    root: PathBuf,
    runner: Arc<dyn PdfRunner>,
    backend: Option<PdfBackend>,
    auto_install: bool,
}

impl ProductionPdfEngine {
    /// Bind relative PDF names to a course directory, using real processes.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            runner: Arc::new(SystemPdfRunner),
            backend: None,
            auto_install: true,
        }
    }

    /// Full injection seam: command execution can be replaced in offline tests.
    pub fn with_runner(root: impl Into<PathBuf>, runner: Arc<dyn PdfRunner>) -> Self {
        Self {
            root: root.into(),
            runner,
            backend: None,
            auto_install: false,
        }
    }

    /// Pin the backend, skipping tool probes; used by offline command tests.
    pub fn with_backend(
        root: impl Into<PathBuf>,
        runner: Arc<dyn PdfRunner>,
        backend: PdfBackend,
    ) -> Self {
        Self {
            root: root.into(),
            runner,
            backend: Some(backend),
            auto_install: false,
        }
    }

    fn backend(&self) -> PdfBackend {
        if let Some(pinned) = &self.backend {
            return pinned.clone();
        }
        let tools_dir = crate::config::config_dir().join("tools");
        let found = detect_backend_in(&tools_dir, self.runner.as_ref());
        if matches!(found, PdfBackend::Unavailable)
            && self.auto_install
            && cfg!(windows)
            && std::env::var("CARREL_NO_AUTO_INSTALL").ok().as_deref() != Some("1")
        {
            if let Ok(bin_dir) =
                install_pdf_tools(&|msg: &str| tracing::info!(tool = "pdf", "{msg}"))
            {
                detect_pdf_tool(true);
                return PdfBackend::PopplerDir(bin_dir);
            }
            return detect_backend_in(&tools_dir, self.runner.as_ref());
        }
        found
    }

    fn pdf(&self, pdf_rel: &str) -> Result<PathBuf, PdfError> {
        let path = fsutil::safe_join(&self.root, pdf_rel)?;
        if !path.is_file() {
            return Err(PdfError::Invalid(format!("PDF not found: {pdf_rel}")));
        }
        Ok(path)
    }

    /// 1-based page count without extracting any text.
    pub fn page_count(&self, pdf_rel: &str) -> Result<i32, PdfError> {
        let pdf = self.pdf(pdf_rel)?;
        let spec = match self.backend() {
            PdfBackend::Pdfium(helper) => pdfium_pages_command(&helper, &pdf),
            PdfBackend::Poppler => poppler_info_command(&pdf),
            PdfBackend::PopplerDir(dir) => poppler_info_command_in(Some(&dir), &pdf),
            PdfBackend::Mutool => mutool_info_command(&pdf),
            PdfBackend::Unavailable => return Err(PdfError::Unported(UNAVAILABLE.into())),
        };
        let output = checked_output(&spec, self.runner.run(&spec)?)?;
        parse_page_count(&output).or_else(|_| {
            String::from_utf8_lossy(&output)
                .trim()
                .parse::<i32>()
                .ok()
                .filter(|count| *count > 0)
                .ok_or(PdfError::Invalid("bad PDF page count".into()))
        })
    }
}

impl PdfEngine for ProductionPdfEngine {
    fn pages(&self, pdf_rel: &str) -> Result<Vec<Page>, PdfError> {
        let pdf = self.pdf(pdf_rel)?;
        let backend = self.backend();
        let spec = match &backend {
            PdfBackend::Pdfium(helper) => pdfium_text_command(helper, &pdf),
            PdfBackend::Poppler => poppler_text_command(&pdf),
            PdfBackend::PopplerDir(dir) => poppler_text_command_in(Some(dir), &pdf),
            PdfBackend::Mutool => mutool_text_command(&pdf),
            PdfBackend::Unavailable => return Err(PdfError::Unported(UNAVAILABLE.into())),
        };
        let stdout = checked_output(&spec, self.runner.run(&spec)?)?;
        Ok(split_page_text(
            &String::from_utf8_lossy(&stdout),
            self.page_count(pdf_rel).ok(),
        ))
    }

    fn render_png(
        &self,
        pdf_rel: &str,
        pages: &[i32],
        dpi: i32,
    ) -> Result<BTreeMap<i32, Vec<u8>>, PdfError> {
        if pages.is_empty() {
            return Ok(BTreeMap::new());
        }
        if pages.iter().any(|page| *page < 1) {
            return Err(PdfError::Invalid("PDF pages are 1-based".into()));
        }
        let pdf = self.pdf(pdf_rel)?;
        let backend = self.backend();
        let dpi = clamped_dpi(dpi);
        let temp = tempfile::Builder::new().prefix("carrel-pdf-").tempdir()?;
        let dir = temp.path();
        let mut out = BTreeMap::new();
        for page in pages {
            let spec = match &backend {
                PdfBackend::Pdfium(helper) => pdfium_render_command(
                    helper,
                    &pdf,
                    *page,
                    dpi,
                    &dir.join(format!("page-{page}.png")),
                ),
                PdfBackend::Poppler => {
                    poppler_render_command(&pdf, *page, dpi, &dir.join(format!("page-{page}")))
                }
                PdfBackend::PopplerDir(bin_dir) => poppler_render_command_in(
                    Some(bin_dir),
                    &pdf,
                    *page,
                    dpi,
                    &dir.join(format!("page-{page}")),
                ),
                PdfBackend::Mutool => mutool_render_command(&pdf, *page, dpi, dir),
                PdfBackend::Unavailable => {
                    return Err(PdfError::Unported(UNAVAILABLE.into()));
                }
            };
            checked_output(&spec, self.runner.run(&spec)?)?;
            let png_path = dir.join(format!("page-{page}.png"));
            if !png_path.is_file() {
                return Err(PdfError::Invalid(format!(
                    "no PNG produced for page {page}"
                )));
            }
            out.insert(*page, std::fs::read(png_path)?);
        }
        Ok(out)
    }
}
