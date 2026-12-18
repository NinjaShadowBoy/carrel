//! Injected seams and production implementations for PDF page reads.
//!
//! `production_engine` prefers in-process PDFium when the native library loads.
//! `ProductionPdfEngine` remains as the external fallback: a helper named by
//! `CARREL_PDFIUM`, Poppler's `pdfinfo`/`pdftotext`/`pdftoppm`, or `mutool`, all
//! through one runner seam. `DefaultPdfEngine` is an offline test stub.

use crate::fsutil::{self, FsError};
pub use crate::procutil::{CommandOutput, CommandSpec};
use crate::procutil::{CommandRunner as _, SystemCommandRunner};
use flate2::read::ZlibDecoder;
use image::GenericImageView as _;
use std::{
    collections::BTreeMap,
    fmt, io,
    io::Read as _,
    path::{Path, PathBuf},
    sync::Arc,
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

/// Tells which PDF pages need a vision model, and why.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Verdict {
    pub n: i32,
    pub figure: bool,
    pub no_text: bool,
    pub reason: String,
}

impl Verdict {
    /// Reports whether the page should be sent to a vision model.
    pub fn needs_vision(&self) -> bool {
        self.figure || self.no_text
    }
}

const MIN_FIGURE_AREA: f64 = 0.07;
const EXTRA_PATHS: i32 = 25;
const MIN_TEXT_LEN: usize = 40;

fn box_key(b: BBox) -> String {
    let q = |x: f64| -> i64 { (x * 50.0 + 0.5).floor() as i64 };
    format!("{}:{}:{}:{}", q(b.l), q(b.b), q(b.r), q(b.t))
}

/// Normalize PDF text line endings, trailing whitespace, repeated blank lines,
/// and common Symbol-font Latin-1 arrows.
pub fn clean_text(input: &str) -> String {
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = Vec::new();
    let mut blank = 0usize;
    for raw in normalized.split('\n') {
        let trimmed_end = raw.trim_end();
        if trimmed_end.trim().is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
            out.push(String::new());
        } else {
            blank = 0;
            out.push(trimmed_end.to_owned());
        }
    }
    let joined = out.join("\n");
    joined
        .trim()
        .replace(" \u{00de} ", " \u{21d2} ")
        .replace(" \u{00db} ", " \u{21d4} ")
        .replace(" \u{00dc} ", " \u{21d0} ")
        .replace("\n\u{00de} ", "\n\u{21d2} ")
        .replace(" \u{00de}\n", " \u{21d2}\n")
}

/// Decides per page whether a vision model is needed, ignoring objects that
/// repeat across at least half the pages (slide template logos/backgrounds).
pub fn analyze(pages: &[Page]) -> Vec<Verdict> {
    use std::collections::{HashMap, HashSet};

    let mut template = HashSet::new();
    if pages.len() >= 4 {
        let mut count: HashMap<String, usize> = HashMap::new();
        for p in pages {
            let mut seen = HashSet::new();
            for b in &p.boxes {
                let k = box_key(*b);
                if seen.insert(k.clone()) {
                    *count.entry(k).or_insert(0) += 1;
                }
            }
        }
        for (k, n) in count {
            if n * 2 >= pages.len() {
                template.insert(k);
            }
        }
    }
    let mut paths: Vec<i32> = pages.iter().map(|p| p.paths).collect();
    paths.sort_unstable();
    let typical = paths.get(paths.len() / 2).copied().unwrap_or(0);
    // Poppler/Mutool text extraction has no vector boxes or path counts.
    let has_geometry = pages.iter().any(|p| !p.boxes.is_empty() || p.paths > 0);

    pages
        .iter()
        .map(|p| {
            let mut v = Verdict {
                n: p.n,
                ..Verdict::default()
            };
            let mut own = 0.0_f64;
            for b in &p.boxes {
                if !template.contains(&box_key(*b)) {
                    own += (b.r - b.l) * (b.t - b.b);
                }
            }
            let text_len = p.text.trim().len();
            if text_len < MIN_TEXT_LEN && (!has_geometry || own > 0.0 || p.paths > typical) {
                v.no_text = true;
                v.reason = "no text layer".to_owned();
            } else if own >= MIN_FIGURE_AREA {
                v.figure = true;
                v.reason = format!("image covers {:.0}% of the page", own.min(1.0) * 100.0);
            } else if p.paths >= typical + EXTRA_PATHS {
                v.figure = true;
                v.reason = format!("{} drawn shapes (typical page: {typical})", p.paths);
            }
            v
        })
        .collect()
}

fn mask_digits(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_digits = false;
    for ch in line.trim().chars() {
        if ch.is_ascii_digit() {
            if !in_digits {
                out.push('#');
                in_digits = true;
            }
        } else {
            in_digits = false;
            out.push(ch);
        }
    }
    out
}

/// Removes running headers/footers/page numbers appearing (after masking
/// digit runs with `#`) on at least half of all pages. Documents under 4 pages
/// are left untouched.
pub fn strip_repeated(pages: &mut [Page]) {
    use std::collections::{HashMap, HashSet};

    if pages.len() < 4 {
        return;
    }
    let total = pages.len();
    let mut count: HashMap<String, usize> = HashMap::new();
    for p in &*pages {
        let mut seen = HashSet::new();
        for line in p.text.split('\n') {
            let key = mask_digits(line);
            if !key.is_empty() && seen.insert(key.clone()) {
                *count.entry(key).or_insert(0) += 1;
            }
        }
    }
    for p in pages.iter_mut() {
        let kept: Vec<&str> = p
            .text
            .split('\n')
            .filter(|line| {
                let key = mask_digits(line);
                key.is_empty() || count.get(&key).copied().unwrap_or(0) * 2 < total
            })
            .collect();
        p.text = clean_text(&kept.join("\n"));
    }
}

const MAX_PAGE_COUNT_FILE: u64 = 300 << 20;
const MAX_OBJSTM_BYTES: u64 = 64 << 20;
const BODY_BOX: CropBox = CropBox {
    x: 0.04,
    y: 0.12,
    w: 0.92,
    h: 0.80,
};

/// Normalized `[x, y, w, h]` crop rectangle with a top-left origin.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CropBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub fn parse_crop_box(input: &str) -> Result<CropBox, PdfError> {
    let parts: Vec<&str> = input.trim().split(',').collect();
    if parts.len() != 4 {
        return Err(PdfError::Invalid(format!(
            "invalid crop box {input:?}: expected x,y,w,h"
        )));
    }
    let mut values = [0.0_f64; 4];
    for (slot, part) in values.iter_mut().zip(parts) {
        let value = part.trim().parse::<f64>().map_err(|_| {
            PdfError::Invalid(format!("invalid crop box {input:?}: bad number {part:?}"))
        })?;
        if !value.is_finite() {
            return Err(PdfError::Invalid(format!(
                "invalid crop box {input:?}: bad number {part:?}"
            )));
        }
        *slot = value;
    }
    validate_crop_box(CropBox {
        x: values[0],
        y: values[1],
        w: values[2],
        h: values[3],
    })
}

fn validate_crop_box(box_: CropBox) -> Result<CropBox, PdfError> {
    if !box_.x.is_finite() || !box_.y.is_finite() || !box_.w.is_finite() || !box_.h.is_finite() {
        return Err(PdfError::Invalid(
            "crop box coordinates must be finite".into(),
        ));
    }
    if !(0.0..1.0).contains(&box_.x) {
        return Err(PdfError::Invalid(format!(
            "crop box x={:.4} must be in [0, 1)",
            box_.x
        )));
    }
    if !(0.0..1.0).contains(&box_.y) {
        return Err(PdfError::Invalid(format!(
            "crop box y={:.4} must be in [0, 1)",
            box_.y
        )));
    }
    if box_.w <= 0.0 {
        return Err(PdfError::Invalid(format!(
            "crop box w={:.4} must be > 0",
            box_.w
        )));
    }
    if box_.h <= 0.0 {
        return Err(PdfError::Invalid(format!(
            "crop box h={:.4} must be > 0",
            box_.h
        )));
    }
    let mut out = box_;
    if out.x + out.w > 1.0 {
        out.w = 1.0 - out.x;
    }
    if out.y + out.h > 1.0 {
        out.h = 1.0 - out.y;
    }
    Ok(out)
}

fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

fn template_boxes(pages: &[Page]) -> std::collections::HashSet<String> {
    use std::collections::{HashMap, HashSet};

    let mut template = HashSet::new();
    if pages.len() < 4 {
        return template;
    }
    let mut count: HashMap<String, usize> = HashMap::new();
    for page in pages {
        let mut seen = HashSet::new();
        for b in &page.boxes {
            let key = box_key(*b);
            if seen.insert(key.clone()) {
                *count.entry(key).or_insert(0) += 1;
            }
        }
    }
    for (key, n) in count {
        if n * 2 >= pages.len() {
            template.insert(key);
        }
    }
    template
}

/// Auto-detect a cropped region around non-template image objects on a page.
pub fn auto_crop_box(pages: &[Page], page: i32) -> CropBox {
    let target = pages
        .iter()
        .find(|p| p.n == page)
        .or_else(|| {
            usize::try_from(page)
                .ok()
                .and_then(|index| index.checked_sub(1))
                .and_then(|index| pages.get(index))
        })
        .filter(|p| !p.boxes.is_empty());
    let Some(target) = target else {
        return BODY_BOX;
    };
    let template = template_boxes(pages);
    let (mut min_x, mut min_y, mut max_x, mut max_y): (f64, f64, f64, f64) = (1.0, 1.0, 0.0, 0.0);
    let mut found = false;
    for b in &target.boxes {
        if template.contains(&box_key(*b)) {
            continue;
        }
        let (x0, y0, x1, y1) = (
            clamp01(b.l),
            clamp01(1.0 - b.t),
            clamp01(b.r),
            clamp01(1.0 - b.b),
        );
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        min_x = min_x.min(x0);
        min_y = min_y.min(y0);
        max_x = max_x.max(x1);
        max_y = max_y.max(y1);
        found = true;
    }
    if !found {
        return BODY_BOX;
    }
    const PAD: f64 = 0.02;
    let (x0, y0, x1, y1) = (
        clamp01(min_x - PAD),
        clamp01(min_y - PAD),
        clamp01(max_x + PAD),
        clamp01(max_y + PAD),
    );
    if x1 <= x0 || y1 <= y0 {
        return BODY_BOX;
    }
    CropBox {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    }
}

/// Rendered and cropped page bytes, the box used, and its pixel dimensions.
#[derive(Clone, Debug)]
pub struct CropResult {
    pub png: Vec<u8>,
    pub box_: CropBox,
    pub width: u32,
    pub height: u32,
}

/// Go's `CropPage`: render a 1-based page, then crop it to an explicit box,
/// an auto-detected figure box, or the whole page.
pub fn crop_page(
    engine: &dyn PdfEngine,
    pdf_rel: &str,
    page: i32,
    box_: Option<CropBox>,
    auto: bool,
    dpi: i32,
) -> Result<CropResult, PdfError> {
    if page < 1 {
        return Err(PdfError::Invalid(format!("page must be >= 1 (got {page})")));
    }
    let dpi = if dpi <= 0 { 200 } else { dpi.clamp(72, 300) };
    let used = match box_ {
        Some(box_) => validate_crop_box(box_)?,
        None if auto => {
            let pages = engine.pages(pdf_rel)?;
            if page as usize > pages.len() {
                return Err(PdfError::Invalid(format!(
                    "page {page} out of range (document has {} pages)",
                    pages.len()
                )));
            }
            auto_crop_box(&pages, page)
        }
        None => CropBox {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        },
    };
    let rendered = engine.render_png(pdf_rel, &[page], dpi)?;
    let source = rendered
        .get(&page)
        .ok_or_else(|| PdfError::Invalid(format!("page {page} not found in {pdf_rel}")))?;
    let image = image::load_from_memory(source)
        .map_err(|error| PdfError::Invalid(format!("decode rendered page {page}: {error}")))?;
    let (full_w, full_h) = image.dimensions();
    let x0 = ((used.x * full_w as f64).round() as i64).clamp(0, full_w as i64);
    let y0 = ((used.y * full_h as f64).round() as i64).clamp(0, full_h as i64);
    let x1 = (((used.x + used.w) * full_w as f64).round() as i64).clamp(x0, full_w as i64);
    let y1 = (((used.y + used.h) * full_h as f64).round() as i64).clamp(y0, full_h as i64);
    let x1 = if x1 > x0 {
        x1
    } else {
        (x0 + 1).min(full_w as i64)
    };
    let y1 = if y1 > y0 {
        y1
    } else {
        (y0 + 1).min(full_h as i64)
    };
    let cropped = image.crop_imm(x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32);
    let mut out = std::io::Cursor::new(Vec::new());
    cropped
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|error| PdfError::Invalid(format!("encode cropped PNG: {error}")))?;
    Ok(CropResult {
        png: out.into_inner(),
        box_: used,
        width: (x1 - x0) as u32,
        height: (y1 - y0) as u32,
    })
}

fn is_page_dict(bytes: &[u8], at: usize) -> bool {
    let rest = &bytes[at..];
    if !rest.starts_with(b"/Type") {
        return false;
    }
    let mut i = 5;
    while i < rest.len() && matches!(rest[i], b' ' | b'\t' | b'\r' | b'\n' | 0x0c) {
        i += 1;
    }
    if !rest[i..].starts_with(b"/Page") {
        return false;
    }
    let next = i + 5;
    next == rest.len()
        || matches!(
            rest[next],
            b' ' | b'\t'
                | b'\r'
                | b'\n'
                | 0x0c
                | b'/'
                | b'<'
                | b'>'
                | b'['
                | b']'
                | b'('
                | b')'
                | b'%'
        )
}

fn count_page_dicts(bytes: &[u8]) -> usize {
    let mut count = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' && is_page_dict(bytes, i) {
            count += 1;
            i += 5;
        } else {
            i += 1;
        }
    }
    count
}

fn find_stream(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut i = 0;
    while i + 6 <= bytes.len() {
        if bytes[i..].starts_with(b"stream") {
            let mut start = i + 6;
            if bytes.get(start) == Some(&b'\r') {
                start += 1;
            }
            if bytes.get(start) == Some(&b'\n') {
                return Some((i, start + 1));
            }
        }
        i += 1;
    }
    None
}

/// Go's `PageCount`: count plain page objects plus those in Flate-compressed
/// object streams, skipping binary stream bodies.
pub fn page_count(path: &Path) -> Result<i32, PdfError> {
    let metadata = std::fs::metadata(path)?;
    if metadata.len() > MAX_PAGE_COUNT_FILE {
        return Err(PdfError::Invalid("file too large".into()));
    }
    let bytes = std::fs::read(path)?;
    let first = bytes
        .iter()
        .position(|byte| !matches!(byte, 0 | b'\t' | b'\r' | b'\n' | b' '));
    if first.is_none_or(|index| !bytes[index..].starts_with(b"%PDF")) {
        return Err(PdfError::Invalid("not a PDF".into()));
    }

    let mut count = 0;
    let mut pos = 0;
    loop {
        let Some((keyword, start)) = find_stream(&bytes[pos..]) else {
            count += count_page_dicts(&bytes[pos..]);
            break;
        };
        let keyword = pos + keyword;
        let start = pos + start;
        count += count_page_dicts(&bytes[pos..keyword]);
        let Some(end) = bytes[start..]
            .windows(b"endstream".len())
            .position(|window| window == b"endstream")
        else {
            break;
        };
        pos = start + end + b"endstream".len();
        if !bytes[keyword.saturating_sub(400)..keyword]
            .windows(b"/ObjStm".len())
            .any(|window| window == b"/ObjStm")
        {
            continue;
        }
        let mut data = Vec::new();
        let read = ZlibDecoder::new(&bytes[start..start + end])
            .take(MAX_OBJSTM_BYTES)
            .read_to_end(&mut data);
        if read.is_err() && data.is_empty() {
            continue;
        }
        count += count_page_dicts(&data);
    }
    if count == 0 {
        return Err(PdfError::Invalid(
            "no pages found (encrypted or unusual PDF)".into(),
        ));
    }
    Ok(count as i32)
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

mod native;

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

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PdfBackend {
    Pdfium(PathBuf),
    Poppler,
    PopplerDir(PathBuf),
    Mutool,
    Unavailable,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, serde::Serialize)]
#[serde(default)]
pub struct PdfToolInfo {
    pub installed: bool,
    pub backend: String,
    pub managed: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub version: String,
    pub auto_installable: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hint: String,
}

fn poppler_exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

pub fn managed_poppler_bin_in(tools_dir: &Path) -> PathBuf {
    tools_dir.join("poppler").join("bin")
}

fn poppler_dir_ready(bin_dir: &Path) -> bool {
    ["pdfinfo", "pdftotext", "pdftoppm"]
        .iter()
        .all(|tool| bin_dir.join(poppler_exe(tool)).is_file())
}

fn poppler_program(bin_dir: Option<&Path>, name: &str) -> String {
    match bin_dir {
        Some(dir) => dir.join(poppler_exe(name)).to_string_lossy().into_owned(),
        None => name.to_owned(),
    }
}

/// Which local backend is usable inside `tools_dir`, checked through `runner`.
pub fn detect_backend_in(tools_dir: &Path, runner: &dyn PdfRunner) -> PdfBackend {
    if let Some(value) = std::env::var_os("CARREL_PDFIUM")
        && !value.is_empty()
        && Path::new(&value).is_file()
    {
        return PdfBackend::Pdfium(PathBuf::from(value));
    }
    let available = |program: &str| {
        runner
            .run(&CommandSpec::new(program, ["-v".to_owned()]))
            .is_ok()
    };
    if available("pdfinfo") && available("pdftotext") && available("pdftoppm") {
        return PdfBackend::Poppler;
    }
    let managed = managed_poppler_bin_in(tools_dir);
    if poppler_dir_ready(&managed) {
        return PdfBackend::PopplerDir(managed);
    }
    if available("mutool") {
        return PdfBackend::Mutool;
    }
    PdfBackend::Unavailable
}

/// Which local backend is usable, checked through the injected runner.
pub fn detect_backend(runner: &dyn PdfRunner) -> PdfBackend {
    detect_backend_in(&crate::config::config_dir().join("tools"), runner)
}

static PDF_CACHE: std::sync::OnceLock<std::sync::Mutex<Option<PdfToolInfo>>> =
    std::sync::OnceLock::new();
static PDF_REFRESHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PDF_INSTALL_LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();

fn pdf_hint() -> String {
    if cfg!(windows) {
        "Poppler auto-installs on first PDF job, or click Install in Settings.".to_owned()
    } else if cfg!(target_os = "macos") {
        "Install with: brew install poppler".to_owned()
    } else {
        "Install poppler-utils (or mupdf-tools) via your package manager.".to_owned()
    }
}

/// Pure filesystem/PATH check (zero subprocess spawns) used to avoid blocking
/// cold `/api/app` and to skip redundant `-v` spawns in production probing.
fn detect_backend_fast_in(tools_dir: &Path) -> PdfBackend {
    if let Some(value) = std::env::var_os("CARREL_PDFIUM")
        && !value.is_empty()
        && Path::new(&value).is_file()
    {
        return PdfBackend::Pdfium(PathBuf::from(value));
    }
    let on_path = |name: &str| {
        let exe = poppler_exe(name);
        crate::procutil::find_in_path(&[exe.as_str()]).is_some()
    };
    if on_path("pdfinfo") && on_path("pdftotext") && on_path("pdftoppm") {
        return PdfBackend::Poppler;
    }
    let managed = managed_poppler_bin_in(tools_dir);
    if poppler_dir_ready(&managed) {
        return PdfBackend::PopplerDir(managed);
    }
    if on_path("mutool") {
        return PdfBackend::Mutool;
    }
    PdfBackend::Unavailable
}

fn pdf_tool_info_from_backend(backend: PdfBackend, runner: Option<&dyn PdfRunner>) -> PdfToolInfo {
    let hint = pdf_hint();
    match backend {
        PdfBackend::Pdfium(_) => PdfToolInfo {
            installed: true,
            backend: "pdfium".to_owned(),
            managed: false,
            version: String::new(),
            auto_installable: cfg!(windows),
            hint,
        },
        PdfBackend::Poppler => PdfToolInfo {
            installed: true,
            backend: "poppler".to_owned(),
            managed: false,
            version: runner.map_or_else(String::new, |r| poppler_version("pdfinfo", r)),
            auto_installable: cfg!(windows),
            hint,
        },
        PdfBackend::PopplerDir(bin) => {
            let prog = poppler_program(Some(&bin), "pdfinfo");
            PdfToolInfo {
                installed: true,
                backend: "poppler".to_owned(),
                managed: true,
                version: runner.map_or_else(String::new, |r| poppler_version(&prog, r)),
                auto_installable: cfg!(windows),
                hint,
            }
        }
        PdfBackend::Mutool => PdfToolInfo {
            installed: true,
            backend: "mutool".to_owned(),
            managed: false,
            version: String::new(),
            auto_installable: cfg!(windows),
            hint,
        },
        PdfBackend::Unavailable => PdfToolInfo {
            installed: false,
            backend: "none".to_owned(),
            managed: false,
            version: String::new(),
            auto_installable: cfg!(windows),
            hint,
        },
    }
}

fn poppler_version(program: &str, runner: &dyn PdfRunner) -> String {
    let Ok(out) = runner.run(&CommandSpec::new(program, ["-v".to_owned()])) else {
        return String::new();
    };
    let combined = if out.stderr.is_empty() {
        String::from_utf8_lossy(&out.stdout).into_owned()
    } else {
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    combined
        .lines()
        .find_map(|line| {
            let trimmed = line.trim();
            trimmed
                .split_whitespace()
                .last()
                .filter(|tok| tok.chars().any(|c| c.is_ascii_digit()))
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

pub fn detect_pdf_tool_in(tools_dir: &Path, runner: &dyn PdfRunner, force: bool) -> PdfToolInfo {
    let cache = PDF_CACHE.get_or_init(|| std::sync::Mutex::new(None));
    if !force && let Some(cached) = cache.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return cached;
    }
    let backend = detect_backend_in(tools_dir, runner);
    let info = pdf_tool_info_from_backend(backend, Some(runner));
    *cache.lock().unwrap_or_else(|e| e.into_inner()) = Some(info.clone());
    info
}

fn detect_pdf_tool_live(tools_dir: &Path) -> PdfToolInfo {
    let backend = detect_backend_fast_in(tools_dir);
    let info = pdf_tool_info_from_backend(backend, Some(&SystemPdfRunner));
    let cache = PDF_CACHE.get_or_init(|| std::sync::Mutex::new(None));
    *cache.lock().unwrap_or_else(|e| e.into_inner()) = Some(info.clone());
    info
}

pub fn detect_pdf_tool(force: bool) -> PdfToolInfo {
    let tools = crate::config::config_dir().join("tools");
    if !force {
        let fast = detect_backend_fast_in(&tools);
        let fast_name = match &fast {
            PdfBackend::Pdfium(_) => "pdfium",
            PdfBackend::Poppler | PdfBackend::PopplerDir(_) => "poppler",
            PdfBackend::Mutool => "mutool",
            PdfBackend::Unavailable => "none",
        };
        let fast_managed = matches!(fast, PdfBackend::PopplerDir(_));
        let cache = PDF_CACHE.get_or_init(|| std::sync::Mutex::new(None));
        if let Some(cached) = cache.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            if cached.backend == fast_name && cached.managed == fast_managed {
                return cached;
            }
            // Tool was moved, uninstalled, or newly installed externally: refresh immediately.
            *cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        if PDF_REFRESHING
            .compare_exchange(
                false,
                true,
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Acquire,
            )
            .is_ok()
        {
            let bg_tools = tools.clone();
            let _ = std::thread::Builder::new()
                .name("carrel-detect-pdf".into())
                .spawn(move || {
                    let _ = detect_pdf_tool_live(&bg_tools);
                    PDF_REFRESHING.store(false, std::sync::atomic::Ordering::Release);
                });
        }
        return pdf_tool_info_from_backend(detect_backend_fast_in(&tools), None);
    }
    detect_pdf_tool_live(&tools)
}

/// Download and unpack prebuilt Windows Poppler binaries (`poppler-windows`) into `tools_dir/poppler`.
pub fn install_poppler_windows_in(
    tools_dir: &Path,
    downloader: &dyn crate::visual::render::Downloader,
    progress: &dyn crate::visual::render::Progress,
) -> Result<PathBuf, PdfError> {
    let _guard = PDF_INSTALL_LOCK
        .get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    progress.log("Looking up the latest Windows Poppler release on GitHub");
    let rel_bytes = downloader
        .get(
            "https://api.github.com/repos/oschwartz10612/poppler-windows/releases/latest",
            Some("application/vnd.github+json"),
        )
        .map_err(|e| PdfError::Invalid(e.to_string()))?;
    let release: serde_json::Value = serde_json::from_slice(&rel_bytes)
        .map_err(|e| PdfError::Invalid(format!("Poppler release response: {e}")))?;
    let asset = release
        .get("assets")
        .and_then(|v| v.as_array())
        .and_then(|arr| {
            arr.iter().find(|a| {
                a.get("name")
                    .and_then(|n| n.as_str())
                    .is_some_and(|n| n.starts_with("Release-") && n.ends_with(".zip"))
            })
        })
        .ok_or_else(|| {
            PdfError::Invalid("no Release-*.zip asset found in poppler-windows release".to_owned())
        })?;
    let url = asset
        .get("browser_download_url")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| PdfError::Invalid("missing Poppler release download URL".to_owned()))?;
    let expected_size = asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
    progress.log(&format!(
        "Downloading {url} ({:.1} MB)",
        expected_size as f64 / 1_000_000.0
    ));
    let zip_bytes = downloader
        .get(url, None)
        .map_err(|e| PdfError::Invalid(e.to_string()))?;
    if expected_size > 0 && zip_bytes.len() as u64 != expected_size {
        return Err(PdfError::Invalid(format!(
            "Poppler download incomplete: {} of {expected_size} bytes",
            zip_bytes.len()
        )));
    }

    progress.log("Unpacking Poppler tools");
    std::fs::create_dir_all(tools_dir)?;
    let part = tools_dir.join("poppler.zip.part");
    std::fs::write(&part, &zip_bytes)?;
    let staging = tools_dir.join("poppler.new");
    if staging.exists() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    let stage_bin = staging.join("bin");
    let stage_share = staging.join("share").join("poppler");
    std::fs::create_dir_all(&stage_bin)?;

    let unpack_result = (|| -> Result<(), PdfError> {
        let file = std::fs::File::open(&part)?;
        let mut archive = zip::ZipArchive::new(file)
            .map_err(|e| PdfError::Invalid(format!("Poppler archive is invalid: {e}")))?;
        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| PdfError::Invalid(format!("Poppler archive entry: {e}")))?;
            if entry.is_dir() {
                continue;
            }
            let Some(name_str) = entry.name().ok().map(|s| s.into_owned()) else {
                continue;
            };
            let norm = name_str.replace('\\', "/");
            if norm.split('/').any(|seg| seg == "..") {
                return Err(PdfError::Invalid(format!(
                    "unsafe path in Poppler archive: {norm}"
                )));
            }
            let lower = norm.to_ascii_lowercase();
            let target_rel = if let Some(at) = lower.find("/library/bin/") {
                Some((&stage_bin, &norm[at + "/library/bin/".len()..]))
            } else if let Some(rest) = norm
                .strip_prefix("Library/bin/")
                .or_else(|| norm.strip_prefix("bin/"))
            {
                Some((&stage_bin, rest))
            } else {
                lower
                    .find("/share/poppler/")
                    .map(|at| (&stage_share, &norm[at + "/share/poppler/".len()..]))
            };
            let Some((base_dir, rel)) = target_rel else {
                continue;
            };
            if rel.is_empty() || rel.ends_with('/') {
                continue;
            }
            let out_path = fsutil::safe_join(base_dir, rel)?;
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut out = std::fs::File::create(&out_path)?;
            std::io::copy(&mut entry, &mut out)?;
        }
        Ok(())
    })();
    let _ = std::fs::remove_file(&part);
    if let Err(err) = unpack_result {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(err);
    }

    for tool in ["pdfinfo.exe", "pdftotext.exe", "pdftoppm.exe"] {
        if !stage_bin.join(tool).is_file() {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(PdfError::Invalid(format!(
                "Poppler archive is missing {tool}"
            )));
        }
    }

    let final_dir = tools_dir.join("poppler");
    if final_dir.exists() {
        let _ = std::fs::remove_dir_all(&final_dir);
    }
    if let Err(err) = std::fs::rename(&staging, &final_dir) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(err.into());
    }
    let bin_dir = final_dir.join("bin");
    progress.log(&format!("Installed Poppler in {}", bin_dir.display()));
    Ok(bin_dir)
}

pub fn install_pdf_tools(
    progress: &dyn crate::visual::render::Progress,
) -> Result<PathBuf, PdfError> {
    if !cfg!(windows) {
        return Err(PdfError::Invalid(if cfg!(target_os = "macos") {
            "automatic PDF tool download is Windows-only; on macOS run: brew install poppler"
                .to_owned()
        } else {
            "automatic PDF tool download is Windows-only; on Linux install poppler-utils or mupdf-tools"
                .to_owned()
        }));
    }
    install_poppler_windows_in(
        &crate::config::config_dir().join("tools"),
        &crate::visual::render::HttpDownloader,
        progress,
    )
}

pub fn pdfium_pages_command(helper: &Path, pdf: &Path) -> CommandSpec {
    CommandSpec::new(
        helper.as_os_str().to_string_lossy().into_owned(),
        [
            pdf.as_os_str().to_string_lossy().into_owned(),
            "pages".into(),
        ],
    )
}

pub fn pdfium_text_command(helper: &Path, pdf: &Path) -> CommandSpec {
    CommandSpec::new(
        helper.as_os_str().to_string_lossy().into_owned(),
        [
            pdf.as_os_str().to_string_lossy().into_owned(),
            "text".into(),
        ],
    )
}

pub fn pdfium_render_command(
    helper: &Path,
    pdf: &Path,
    page: i32,
    dpi: i32,
    out: &Path,
) -> CommandSpec {
    CommandSpec::new(
        helper.as_os_str().to_string_lossy().into_owned(),
        [
            pdf.as_os_str().to_string_lossy().into_owned(),
            "render".into(),
            page.to_string(),
            dpi.to_string(),
            out.as_os_str().to_string_lossy().into_owned(),
        ],
    )
}

pub fn poppler_info_command_in(bin_dir: Option<&Path>, pdf: &Path) -> CommandSpec {
    CommandSpec::new(
        poppler_program(bin_dir, "pdfinfo"),
        [pdf.as_os_str().to_string_lossy().into_owned()],
    )
}

pub fn poppler_text_command_in(bin_dir: Option<&Path>, pdf: &Path) -> CommandSpec {
    CommandSpec::new(
        poppler_program(bin_dir, "pdftotext"),
        [
            "-layout".into(),
            "-enc".into(),
            "UTF-8".into(),
            pdf.as_os_str().to_string_lossy().into_owned(),
            "-".into(),
        ],
    )
}

pub fn poppler_render_command_in(
    bin_dir: Option<&Path>,
    pdf: &Path,
    page: i32,
    dpi: i32,
    base: &Path,
) -> CommandSpec {
    CommandSpec::new(
        poppler_program(bin_dir, "pdftoppm"),
        [
            "-png".into(),
            "-singlefile".into(),
            "-r".into(),
            dpi.to_string(),
            "-f".into(),
            page.to_string(),
            "-l".into(),
            page.to_string(),
            pdf.as_os_str().to_string_lossy().into_owned(),
            base.as_os_str().to_string_lossy().into_owned(),
        ],
    )
}

pub fn poppler_info_command(pdf: &Path) -> CommandSpec {
    poppler_info_command_in(None, pdf)
}

pub fn poppler_text_command(pdf: &Path) -> CommandSpec {
    poppler_text_command_in(None, pdf)
}

pub fn poppler_render_command(pdf: &Path, page: i32, dpi: i32, base: &Path) -> CommandSpec {
    poppler_render_command_in(None, pdf, page, dpi, base)
}

pub fn mutool_info_command(pdf: &Path) -> CommandSpec {
    CommandSpec::new(
        "mutool",
        [
            "info".into(),
            pdf.as_os_str().to_string_lossy().into_owned(),
        ],
    )
}

pub fn mutool_text_command(pdf: &Path) -> CommandSpec {
    CommandSpec::new(
        "mutool",
        [
            "draw".into(),
            "-F".into(),
            "txt".into(),
            "-o".into(),
            "-".into(),
            pdf.as_os_str().to_string_lossy().into_owned(),
        ],
    )
}

pub fn mutool_render_command(pdf: &Path, page: i32, dpi: i32, dir: &Path) -> CommandSpec {
    CommandSpec::new(
        "mutool",
        [
            "draw".into(),
            "-F".into(),
            "png".into(),
            "-r".into(),
            dpi.to_string(),
            "-o".into(),
            dir.join("page-%d.png")
                .as_os_str()
                .to_string_lossy()
                .into_owned(),
            pdf.as_os_str().to_string_lossy().into_owned(),
            page.to_string(),
        ],
    )
}

/// Parse the `Pages: N` line from `pdfinfo` or `mutool info`.
pub fn parse_page_count(output: &[u8]) -> Result<i32, PdfError> {
    let text = String::from_utf8_lossy(output);
    for line in text.lines() {
        if let Some(value) = line.trim().strip_prefix("Pages:")
            && let Ok(count) = value.trim().parse::<i32>()
            && count > 0
        {
            return Ok(count);
        }
    }
    Err(PdfError::Invalid(
        "no page count reported by the PDF tool".into(),
    ))
}

/// Split a text layer on form feeds into 1-based pages, padding short extracts.
pub fn split_page_text(text: &str, count: Option<i32>) -> Vec<Page> {
    let mut bodies: Vec<String> = text.split('\x0c').map(str::to_owned).collect();
    if bodies.last().is_some_and(String::is_empty) {
        bodies.pop();
    }
    if let Some(count) = count {
        let count = count.max(0) as usize;
        bodies.resize(count, String::new());
        bodies.truncate(count);
    }
    bodies
        .into_iter()
        .enumerate()
        .map(|(i, body)| Page {
            n: i as i32 + 1,
            text: body,
            ..Page::default()
        })
        .collect()
}

fn checked_output(spec: &CommandSpec, output: CommandOutput) -> Result<Vec<u8>, PdfError> {
    if !output.success {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(PdfError::Invalid(format!(
            "{} failed: {}",
            spec.program,
            if detail.is_empty() {
                "non-zero exit status"
            } else {
                &detail
            }
        )));
    }
    Ok(output.stdout)
}

fn clamped_dpi(dpi: i32) -> i32 {
    if dpi <= 0 { 200 } else { dpi.clamp(72, 300) }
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

#[cfg(test)]
mod tests {
    use super::*;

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
                } else if spec.program == "mutool" && spec.args.first().is_some_and(|a| a == "draw")
                {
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
        let engine =
            ProductionPdfEngine::with_backend(tmp.path(), runner.clone(), PdfBackend::Poppler);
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
        impl crate::visual::render::Downloader for FakePdfDl {
            fn get(
                &self,
                url: &str,
                _accept: Option<&str>,
            ) -> Result<Vec<u8>, crate::visual::VisualError> {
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
}
