//! Injected seams and production implementations for PDF page reads.
//!
//! `production_engine` prefers in-process PDFium when the native library loads.
//! `ProductionPdfEngine` remains as the external fallback: a helper named by
//! `CARREL_PDFIUM`, Poppler's `pdfinfo`/`pdftotext`/`pdftoppm`, or `mutool`, all
//! through one runner seam. `DefaultPdfEngine` is an offline test stub.

use crate::fsutil::FsError;
pub use crate::procutil::{CommandOutput, CommandSpec};
use crate::procutil::{CommandRunner as _, SystemCommandRunner};
use std::{collections::BTreeMap, fmt, io};

mod analysis;
mod commands;
mod crop;
mod engine;
mod page_count;
mod tools;

pub use analysis::{Verdict, analyze, clean_text, strip_repeated};
pub use commands::{
    mutool_info_command, mutool_render_command, mutool_text_command, parse_page_count,
    pdfium_pages_command, pdfium_render_command, pdfium_text_command, poppler_info_command,
    poppler_info_command_in, poppler_render_command, poppler_render_command_in,
    poppler_text_command, poppler_text_command_in, split_page_text,
};
pub use crop::{CropBox, CropResult, auto_crop_box, crop_page, parse_crop_box};
pub use engine::{
    DefaultPdfEngine, PdfiumEngine, ProductionPdfEngine, ScriptedPdfEngine, production_engine,
};
pub use page_count::page_count;
pub use tools::{
    PdfBackend, PdfToolInfo, detect_backend, detect_backend_in, detect_pdf_tool,
    detect_pdf_tool_in, install_pdf_tools, install_poppler_windows_in, managed_poppler_bin_in,
};

const UNAVAILABLE: &str =
    "PDF backend (set CARREL_PDFIUM, install Poppler tools, or install mutool)";

#[derive(Debug)]
pub enum PdfError {
    Invalid(String),
    Io(io::Error),
    Unported(String),
}

impl fmt::Display for PdfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(s) => write!(f, "{s}"),
            Self::Io(e) => write!(f, "{e}"),
            Self::Unported(s) => write!(f, "{s}: unported in Rust port"),
        }
    }
}

impl std::error::Error for PdfError {}

impl From<io::Error> for PdfError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<FsError> for PdfError {
    fn from(e: FsError) -> Self {
        Self::Invalid(e.to_string())
    }
}

/// One bounding box on a PDF page in normalized `[0, 1]` page coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BBox {
    pub l: f64,
    pub b: f64,
    pub r: f64,
    pub t: f64,
}

/// One extracted PDF page (text plus optional layout geometry for figure detection).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub n: i32,
    pub text: String,
    pub images: i32,
    pub paths: i32,
    /// Share of the page covered by image objects, capped at 1.
    pub image_area: f64,
    pub boxes: Vec<BBox>,
}

pub trait PdfEngine: Send + Sync {
    fn pages(&self, pdf_rel: &str) -> Result<Vec<Page>, PdfError>;
    fn render_png(
        &self,
        pdf_rel: &str,
        pages: &[i32],
        dpi: i32,
    ) -> Result<BTreeMap<i32, Vec<u8>>, PdfError>;
}

mod native;

pub trait PdfRunner: Send + Sync {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, PdfError>;
}

/// The real process runner. Windows console windows are suppressed for helpers.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemPdfRunner;

impl PdfRunner for SystemPdfRunner {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, PdfError> {
        SystemCommandRunner.run(spec).map_err(PdfError::Io)
    }
}

#[cfg(test)]
mod tests;
