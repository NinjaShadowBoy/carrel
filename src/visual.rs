//! Offline-safe parts of the visual engine: envelope, semantic SVG helpers,
//! crop wrapping, Tier B validation and static guides.
//!
//! D2, PlantUML and PDF rendering are deliberately absent: this module never
//! turns a PDF or a diagram source into an SVG or a PNG.

pub mod atlas;
mod crop;
pub mod d2;
mod engine;
pub mod envelope;
mod guide;
pub mod labelplace;
pub mod layout;
pub mod plot;
mod png;
pub mod puml;
mod quality;
mod relevance;
pub mod render;
pub mod scene;
pub mod source;
pub mod structure;
mod theme;
mod util;
mod validate;

use crate::fsutil;
use serde_json::json;
use std::fmt;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

pub use atlas::{AtlasBundle, AtlasRegion, crop_atlas};
pub use crop::{
    ProductionRasterCropper, RasterCrop, RasterCropper, ScriptedRasterCropper,
    UnsupportedRasterCropper, render_crop,
};
pub use engine::{
    DefaultDiagramEngine, DiagramEngine, RenderEvent, RenderOutcome, ScriptedDiagramEngine,
    render_diagram,
};
pub use envelope::{Credit, Fig, Text, find_source, parse_fig, resolve_label, strip_ext, term_for};
pub use guide::{example, guide, guide_engines};
pub use png::{image_dimensions, jpeg_dimensions, png_dimensions};
pub use quality::{Metrics, analyze_svg};
pub use render::{
    D2Info, PLANTUML_VERSION, PlantUmlInfo, ProductionDiagramEngine, detect_d2, detect_plantuml,
    detect_plantuml_with, install_d2, install_d2_in, install_plantuml, install_plantuml_in,
};
pub use theme::{
    ColorAccent, ColorAccentSoft, ColorBG, ColorBad, ColorBadSoft, ColorInk, ColorInk2, ColorMuted,
    ColorOK, ColorOKSoft, ColorRule, ColorRuleStrong, ColorSurface, ColorSurface2, ColorWarn,
    ColorWarnSoft, FontMono, FontSans, ToneStyle, esc, math_attr, plain_math_fallback,
    semantic_attrs, series_color, svg_open, tone,
};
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

impl From<crate::download::DownloadError> for VisualError {
    fn from(error: crate::download::DownloadError) -> Self {
        Self::Invalid(error.to_string())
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
pub fn stamp_svg(svg: &str) -> String {
    let mut text = svg.to_owned();
    if text.contains("</svg>") {
        while let Some(start) = text.find("<!-- carrel:generated=") {
            let Some(rel_end) = text[start..].find("-->") else {
                break;
            };
            let mut end = start + rel_end + 3;
            while let Some(c) = text[end..].chars().next() {
                if !c.is_whitespace() {
                    break;
                }
                end += c.len_utf8();
            }
            text.replace_range(start..end, "");
        }
        let stamp = format!(
            "<!-- carrel:generated={} -->\n</svg>",
            crate::timeutil::now_iso()
        );
        text = text.replacen("</svg>", &stamp, 1);
    }
    text
}

/// Stamp and atomically write a generated SVG, replacing an earlier Carrel stamp.
pub fn write_svg(path: &Path, svg: &[u8]) -> Result<(), VisualError> {
    let text = stamp_svg(&String::from_utf8_lossy(svg));
    fsutil::write_atomic(path, text.as_bytes())
        .map_err(|error| VisualError::Invalid(error.to_string()))
}

/// Append Go's compact render record when `CARREL_RENDER_LOG` is configured.
pub fn note_render_event(path: &Path, engine: &str, redrawn: bool) -> Result<(), VisualError> {
    let Some(log) = std::env::var_os("CARREL_RENDER_LOG").filter(|value| !value.is_empty()) else {
        return Ok(());
    };
    let record = json!({
        "timestamp": crate::timeutil::now_iso(),
        "file": path.to_string_lossy(),
        "engine": engine,
        "redrawn": redrawn,
    });
    let mut file = OpenOptions::new().create(true).append(true).open(log)?;
    writeln!(file, "{record}")?;
    Ok(())
}

fn fig_svg_target(file: &Path) -> Result<PathBuf, VisualError> {
    let abs = std::path::absolute(file)?;
    let text = abs.to_string_lossy();
    if let Some(base) = text.strip_suffix(".fig.json") {
        Ok(PathBuf::from(format!("{base}.svg")))
    } else {
        Ok(abs.with_extension("svg"))
    }
}

fn collect_render_inputs(files: &[PathBuf]) -> Result<Vec<PathBuf>, VisualError> {
    let mut out = Vec::new();
    for input in files {
        let Ok(meta) = std::fs::metadata(input) else {
            out.push(input.clone());
            continue;
        };
        if !meta.is_dir() {
            out.push(input.clone());
            continue;
        }
        fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), VisualError> {
            let mut entries = std::fs::read_dir(dir)?
                .filter_map(Result::ok)
                .map(|e| e.path())
                .collect::<Vec<_>>();
            entries.sort();
            for path in entries {
                if path.is_dir() {
                    walk(&path, out)?;
                } else {
                    let lower = path.to_string_lossy().to_ascii_lowercase();
                    if lower.ends_with(".fig.json")
                        || lower.ends_with(".d2")
                        || lower.ends_with(".puml")
                    {
                        out.push(path);
                    }
                }
            }
            Ok(())
        }
        walk(input, &mut out)?;
    }
    if out.is_empty() {
        return Err(VisualError::Invalid("no renderable files found".to_owned()));
    }
    Ok(out)
}

/// What drawing one file produced: the SVG, if this engine makes one here, and
/// the lines to show whoever wrote the source.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub target: Option<PathBuf>,
    pub lines: Vec<String>,
}

fn report(source: &Path, target: PathBuf, engine: &str, svg: &[u8], hint: &str) -> Report {
    let m = quality::analyze_svg(svg, engine, hint);
    let size = if m.aspect_ratio > 0.0 {
        format!(
            " ({:.0}x{:.0}, ratio {:.2})",
            m.width, m.height, m.aspect_ratio
        )
    } else {
        String::new()
    };
    let mut lines = vec![format!("OK {}{size}", target.display())];
    lines.extend(
        m.warnings
            .into_iter()
            .chain(relevance::check(source, &String::from_utf8_lossy(svg)))
            .map(|w| format!("WARN {w}")),
    );
    Report {
        target: Some(target),
        lines,
    }
}

pub(crate) fn fetch_visual_asset(spec: &str) -> Result<Vec<u8>, String> {
    let cache = crate::config::config_dir().join("tools").join("icons");
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let svg_path = dir.path().join("asset.svg");
    match crate::assets::fetch(&cache, spec, &svg_path, crate::assets::DEFAULT_SIZE) {
        Ok(_) => std::fs::read(&svg_path).map_err(|e| e.to_string()),
        Err(err) if err.contains(".png") => {
            let png_path = dir.path().join("asset.png");
            crate::assets::fetch(&cache, spec, &png_path, crate::assets::DEFAULT_SIZE)?;
            std::fs::read(&png_path).map_err(|e| e.to_string())
        }
        Err(err) => Err(err),
    }
}

/// Compile or validate one source file (`.d2`, `.puml`, or `.fig.json`),
/// writing its sibling `.svg` on Tier A success and returning its path (`None` for Tier B validate-only).
pub fn render_single_file(file: &Path, lang: Option<&str>) -> Result<Option<PathBuf>, VisualError> {
    render_report(file, lang).map(|report| report.target)
}

/// Like [`render_single_file`], with the size and layout warnings.
pub fn render_report(file: &Path, lang: Option<&str>) -> Result<Report, VisualError> {
    let lang = lang.filter(|value| !value.is_empty()).unwrap_or("en");
    if !matches!(lang, "en" | "fr") {
        return Err(VisualError::Invalid(format!(
            "bad language {lang:?}: want en or fr"
        )));
    }
    let opts = Options {
        lang: lang.to_owned(),
        primary_language: lang.to_owned(),
    };
    let lower = file.to_string_lossy().to_ascii_lowercase();
    if lower.ends_with(".d2") || lower.ends_with(".puml") {
        let base = std::path::absolute(file)?
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let engine = render::ProductionDiagramEngine::new(base).in_language(lang);
        let drawn = engine::render_diagram(&engine, file)?;
        tracing::info!(file = %file.display(), "visual render ok");
        let svg_target = std::path::absolute(file)?.with_extension("svg");
        let hint = std::fs::read_to_string(file).unwrap_or_default();
        return Ok(report(file, svg_target, drawn.engine, &drawn.svg, &hint));
    }
    if lower.ends_with(".fig.json") {
        let data = std::fs::read(file)?;
        let fig = envelope::parse_fig(&data)?;
        if tier_b().contains(&fig.engine.as_str()) {
            if let Err(errors) = validate_tier_b(&fig.engine, &fig.spec) {
                return Err(VisualError::Invalid(
                    errors
                        .iter()
                        .map(|error| format!("{}: {}", error.field, error.message))
                        .collect::<Vec<_>>()
                        .join("; "),
                ));
            }
            tracing::info!(file = %file.display(), engine = %fig.engine, "visual spec ok");
            return Ok(Report {
                target: None,
                lines: vec![format!("VALID {}", file.display())],
            });
        }
        let svg = match fig.engine.as_str() {
            "crop" => crop::render_crop(file, &fig, &opts)?,
            "atlas" => atlas::render_atlas(file, &fig, &opts)?,
            "plot" => plot::render_plot(file, &fig, &opts)?,
            "structure" => structure::render_structure(file, &fig, &opts)?,
            "scene" => scene::render_scene_with(file, &fig, &opts, Some(&fetch_visual_asset))?,
            other => {
                return Err(VisualError::Unported(format!(
                    "{other} engine is not rendered by the Rust port"
                )));
            }
        };
        let target = fig_svg_target(file)?;
        let redrawn = target.is_file();
        write_svg(&target, &svg)?;
        note_render_event(&target, &fig.engine, redrawn)?;
        tracing::info!(file = %file.display(), "visual render ok");
        return Ok(report(
            file,
            target,
            &fig.engine,
            &svg,
            &String::from_utf8_lossy(&data),
        ));
    }
    Err(VisualError::Invalid(format!(
        "unsupported diagram source: {}",
        file.display()
    )))
}

/// Production `carrel render`: D2/PlantUML through their engines, Tier A `.fig.json`
/// figures (`atlas`, `crop`, `plot`, `scene`, `structure`) through their renderers,
/// and Tier B specs through the validator.
pub fn render_command(files: &[PathBuf], lang: Option<&str>) -> Result<(), VisualError> {
    let lang = lang.filter(|value| !value.is_empty()).unwrap_or("en");
    if !matches!(lang, "en" | "fr") {
        return Err(VisualError::Invalid(format!(
            "bad language {lang:?}: want en or fr"
        )));
    }
    if files.is_empty() {
        return Err(VisualError::Invalid("render: no source files".to_owned()));
    }
    let resolved = collect_render_inputs(files)?;
    let has = |ext: &str| {
        resolved
            .iter()
            .any(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)))
    };
    render::install_missing(has("d2"), has("puml"));
    // A few at a time: PlantUML takes about 150 MB per drawing.
    let next = std::sync::atomic::AtomicUsize::new(0);
    let reports: Vec<std::sync::OnceLock<Result<Report, VisualError>>> = resolved
        .iter()
        .map(|_| std::sync::OnceLock::new())
        .collect();
    std::thread::scope(|scope| {
        for _ in 0..resolved.len().min(3) {
            scope.spawn(|| {
                while let Some(at) = Some(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                    .filter(|at| *at < resolved.len())
                {
                    let _ = reports[at].set(render_report(&resolved[at], Some(lang)));
                }
            });
        }
    });
    // Every file is reported, so one round of fixes can cover all of them.
    let mut failures = Vec::new();
    for (file, slot) in resolved.iter().zip(reports) {
        match slot.into_inner() {
            Some(Ok(report)) => report.lines.iter().for_each(|line| println!("{line}")),
            Some(Err(error)) => {
                let text = error.to_string();
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                failures.push(if text.contains(name.as_ref()) {
                    text
                } else {
                    format!("{}: {text}", file.display())
                });
            }
            None => failures.push(format!("{}: not drawn", file.display())),
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(VisualError::Invalid(failures.join("\n")))
    }
}

/// Production `carrel crop`: render a PDF page, crop it and write
/// `<out-base>.crop.png` inside the course's `study` folder.
pub fn crop_command(
    course: &Path,
    pdf_rel: &str,
    page: i32,
    out_base: &Path,
    box_arg: Option<&str>,
    auto: bool,
    dpi: i32,
) -> Result<(), VisualError> {
    let course = std::path::absolute(course)?;
    let id = course
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| VisualError::Invalid("course folder has no name".to_owned()))?;
    let root = course.parent().unwrap_or_else(|| Path::new("."));
    if crate::fsutil::course_is_restricted(root, id)
        .map_err(|error| VisualError::Invalid(error.to_string()))?
    {
        return Err(VisualError::Invalid(
            "restricted course: PDF crops are disabled".to_owned(),
        ));
    }
    fsutil::safe_join(&course, pdf_rel)?;
    if page < 1 {
        return Err(VisualError::Invalid(format!(
            "bad page number {page}: want >= 1"
        )));
    }
    let abs_out = std::path::absolute(out_base)?;
    let rel_out = abs_out
        .strip_prefix(&course)
        .map_err(|_| VisualError::Invalid("crop output must be inside the course".to_owned()))?;
    if !rel_out.starts_with("study") || rel_out.file_name().is_none() {
        return Err(VisualError::Invalid(
            "write crops inside a course's study folder".to_owned(),
        ));
    }
    let rel_out = rel_out.to_string_lossy();
    let out = fsutil::safe_join(&course, &rel_out)?;
    let out_text = out.to_string_lossy();
    let out = PathBuf::from(if out_text.ends_with(".crop.png") {
        out_text.into_owned()
    } else {
        format!("{out_text}.crop.png")
    });

    let selected = box_arg
        .filter(|value| !value.trim().is_empty())
        .map(|value| {
            crate::pdf::parse_crop_box(value)
                .map_err(|error| VisualError::Invalid(error.to_string()))
        })
        .transpose()?;
    let engine = crate::pdf::production_engine(&course);
    let crop = crate::pdf::crop_page(engine.as_ref(), pdf_rel, page, selected, auto, dpi)
        .map_err(|error| VisualError::Invalid(error.to_string()))?;
    fsutil::write_atomic(&out, &crop.png)
        .map_err(|error| VisualError::Invalid(error.to_string()))?;
    tracing::info!(file = %out.display(), width = crop.width, height = crop.height, dpi, "crop written");
    Ok(())
}

#[cfg(test)]
mod render_wave6_tests {
    use super::*;

    #[test]
    fn render_command_renders_atlas_directory_and_validates_tier_b() {
        let dir = tempfile::tempdir().unwrap();
        let fig = dir.path().join("heart.fig.json");
        std::fs::write(
            &fig,
            r#"{"version":1,"engine":"atlas","spec":{"template":"human-heart","callouts":[{"region":"right-atrium","label":{"en":"Right Atrium"}}]}}"#,
        )
        .unwrap();
        let tier_b = dir.path().join("plot.fig.json");
        std::fs::write(
            &tier_b,
            r#"{"version":1,"engine":"chart","spec":{"mark":"bar","data":{"values":[{"a":"x","b":1}]},"encoding":{"x":{"field":"a"},"y":{"field":"b"}}}}"#,
        )
        .unwrap();
        let tier_b = dir.path().join("chart.fig.json");
        std::fs::write(
            &tier_b,
            r#"{"version":1,"engine":"chart","spec":{"mark":"bar","data":{"values":[{"a":"x","b":1}]},"encoding":{"x":{"field":"a"},"y":{"field":"b"}}}}"#,
        )
        .unwrap();

        render_command(&[dir.path().to_path_buf()], Some("en")).unwrap();
        let out_svg = dir.path().join("heart.svg");
        assert!(out_svg.is_file());
        let svg = std::fs::read_to_string(out_svg).unwrap();
        assert!(svg.contains(r#"data-carrel-engine="atlas""#));
    }
}
