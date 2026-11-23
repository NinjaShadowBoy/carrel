//! Offline-safe parts of the visual engine: envelope, semantic SVG helpers,
//! crop wrapping, Tier B validation and static guides.
//!
//! D2, PlantUML and PDF rendering are deliberately absent: this module never
//! turns a PDF or a diagram source into an SVG or a PNG.

// The domain surface is exercised through the integration contract test's
// `#[path]` shim; the binary only calls the CLI-facing pieces.
#![allow(dead_code)]

// Explicit paths keep rustfmt's module resolution aligned with rustc.
#[path = "visual/crop.rs"]
mod crop;
#[path = "visual/envelope.rs"]
mod envelope;
#[path = "visual/guide.rs"]
mod guide;
#[path = "visual/png.rs"]
mod png;
#[path = "visual/quality.rs"]
mod quality;
#[path = "visual/theme.rs"]
mod theme;
#[path = "visual/util.rs"]
mod util;
#[path = "visual/validate.rs"]
mod validate;

use crate::fsutil;
use std::fmt;
use std::path::Path;

// Public surface for the integration contract test; the binary uses a subset.
#[allow(unused_imports)]
pub use crop::render_crop;
#[allow(unused_imports)]
pub use envelope::{Credit, Fig, Text, find_source, parse_fig, resolve_label, strip_ext, term_for};
#[allow(unused_imports)]
pub use guide::{guide, guide_engines};
#[allow(unused_imports)]
pub use png::png_dimensions;
#[allow(unused_imports)]
pub use quality::{Metrics, analyze_svg};
#[allow(unused_imports)]
pub use theme::{
    ColorAccent, ColorAccentSoft, ColorBG, ColorBad, ColorBadSoft, ColorInk, ColorInk2, ColorMuted,
    ColorOK, ColorOKSoft, ColorRule, ColorRuleStrong, ColorSurface, ColorSurface2, ColorWarn,
    ColorWarnSoft, FontMono, FontSans, ToneStyle, esc, math_attr, plain_math_fallback,
    semantic_attrs, series_color, svg_open, tone,
};
#[allow(unused_imports)]
pub use validate::{FieldError, validate_tier_b};

const FIG_ENGINES: &[&str] = &[
    "atlas",
    "chart",
    "chem",
    "crop",
    "geo",
    "plot",
    "scene",
    "structure",
    "wave",
];
const TIER_A: &[&str] = &["atlas", "crop", "d2", "plot", "puml", "scene", "structure"];
const TIER_B: &[&str] = &["chart", "chem", "geo", "wave"];

#[derive(Debug)]
pub enum VisualError {
    Invalid(String),
    Io(std::io::Error),
    Json(serde_json::Error),
    Fs(fsutil::FsError),
    Unported(String),
}

impl fmt::Display for VisualError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(s) | Self::Unported(s) => write!(f, "{s}"),
            Self::Io(e) => write!(f, "{e}"),
            Self::Json(e) => write!(f, "{e}"),
            Self::Fs(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for VisualError {}

impl From<std::io::Error> for VisualError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<serde_json::Error> for VisualError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e)
    }
}

impl From<fsutil::FsError> for VisualError {
    fn from(e: fsutil::FsError) -> Self {
        Self::Fs(e)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub lang: String,
    pub primary_language: String,
}

/// Engines handled by `.fig.json` renderers, in stable (sorted) order.
pub fn engines() -> &'static [&'static str] {
    FIG_ENGINES
}

pub fn tier_a() -> &'static [&'static str] {
    TIER_A
}

pub fn tier_b() -> &'static [&'static str] {
    TIER_B
}

/// Both commands are explicit stubs: no SVG, PNG or temporary file is made.
pub fn render_unported(path: &Path) -> Result<(), VisualError> {
    Err(VisualError::Unported(format!(
        "render: unported in Rust port (no D2, PlantUML or PDF rendering): {}",
        path.display()
    )))
}

pub fn crop_unported(path: &Path) -> Result<(), VisualError> {
    Err(VisualError::Unported(format!(
        "crop: unported in Rust port (never renders a PDF page): {}",
        path.display()
    )))
}
