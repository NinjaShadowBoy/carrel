//! Wrap an existing `<name>.crop.png` in a semantic SVG.

use super::envelope::{Fig, resolve_label, term_for};
use super::png::{CropBox, crop_to_box, image_dimensions, parse_crop_box};
use super::theme::{
    ColorInk, ColorMuted, ColorRule, esc, math_attr, plain_math_fallback, semantic_attrs, svg_open,
    theme_base64_encode, tone,
};
use super::{Options, VisualError};
use crate::{fsutil, pdf::PdfEngine};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Debug, Deserialize)]
struct CropSpec {
    #[serde(default)]
    source: String,
    #[serde(default)]
    page: i32,
    #[serde(default)]
    image: String,
    #[serde(default)]
    callouts: Vec<CropCallout>,
}

#[derive(Debug, Deserialize)]
struct CropCallout {
    #[serde(default)]
    id: String,
    #[serde(default)]
    target: [f64; 2],
    #[serde(default)]
    anchor: [f64; 2],
    #[serde(default)]
    label: super::Text,
    #[serde(default)]
    term: String,
    #[serde(default)]
    tone: String,
}

#[derive(Debug)]
struct Resolved {
    id: String,
    term: String,
    tone: String,
    label: String,
    lines: Vec<String>,
    pill_w: f64,
    pill_h: f64,
    ax: f64,
    ay: f64,
    tx: f64,
    ty: f64,
}

/// Matches Go's `wrapAtlasText`/`finishWrap`: words, long-word splitting,
/// capped lines and a final ellipsis when wrapping stopped early.
fn wrap(text: &str, width: usize, limit: usize) -> Vec<String> {
    fn finish(mut lines: Vec<String>) -> Vec<String> {
        if let Some(last) = lines.last_mut() {
            last.pop();
            last.push('…');
        }
        lines
    }

    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let mut rest = word;
        while rest.chars().count() > width {
            if !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
                if lines.len() >= limit {
                    return finish(lines);
                }
            }
            let head: String = rest.chars().take(width).collect();
            lines.push(head.clone());
            if lines.len() >= limit {
                return finish(lines);
            }
            rest = &rest[head.len()..];
        }
        if rest.is_empty() {
            continue;
        }
        if cur.is_empty() {
            cur.push_str(rest);
        } else if cur.chars().count() + 1 + rest.chars().count() <= width {
            cur.push(' ');
            cur.push_str(rest);
        } else {
            lines.push(std::mem::take(&mut cur));
            if lines.len() >= limit {
                return finish(lines);
            }
            cur.push_str(rest);
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines.truncate(limit);
    lines
}

pub fn render_crop(file_path: &Path, fig: &Fig, opts: &Options) -> Result<Vec<u8>, VisualError> {
    let spec: CropSpec = serde_json::from_value(fig.spec.clone())
        .map_err(|e| VisualError::Invalid(format!("crop spec: {e}")))?;
    let image = spec.image.trim();
    if image.is_empty() {
        return Err(VisualError::Invalid(
            "crop spec: image is required".to_owned(),
        ));
    }
    let image_path =
        fsutil::safe_join(file_path.parent().unwrap_or_else(|| Path::new(".")), image)?;
    let bytes = std::fs::read(&image_path)
        .map_err(|e| VisualError::Invalid(format!("crop image {image:?}: {e}")))?;
    let (width, height) = image_dimensions(&bytes)?;
    let mut disp_w = f64::from(width);
    let mut disp_h = f64::from(height);
    if disp_w > 720.0 {
        let scale = 720.0 / disp_w;
        disp_w = 720.0;
        disp_h *= scale;
    } else if disp_w < 360.0 {
        let scale = 360.0 / disp_w;
        disp_w = 360.0;
        disp_h *= scale;
    }

    let title = if fig.title.is_empty() {
        String::new()
    } else {
        fig.title.resolve(&opts.lang, "en")
    };
    let mut pad_left: f64 = 20.0;
    let mut pad_right: f64 = 20.0;
    let mut pad_top: f64 = if title.is_empty() { 20.0 } else { 44.0 };
    let mut pad_bottom: f64 = if spec.source.is_empty() { 20.0 } else { 34.0 };

    let mut resolved: Vec<Resolved> = spec
        .callouts
        .iter()
        .map(|c| {
            let label = resolve_label(fig, &c.id, &c.label, &opts.lang);
            let plain = plain_math_fallback(&label);
            let mut lines = wrap(&plain, 28, 2);
            if lines.is_empty() {
                lines.push(plain);
            }
            let max_line = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
            let pill_w = (max_line as f64 * 6.8 + 36.0).max(96.0);
            let pill_h = if lines.len() > 1 {
                14.0 + lines.len() as f64 * 14.0
            } else {
                26.0
            };
            Resolved {
                id: c.id.clone(),
                term: term_for(fig, &c.id, &c.term),
                tone: if c.tone.trim().is_empty() {
                    "focus".to_owned()
                } else {
                    c.tone.clone()
                },
                label,
                lines,
                pill_w,
                pill_h,
                ax: c.anchor[0] * disp_w,
                ay: c.anchor[1] * disp_h,
                tx: c.target[0] * disp_w,
                ty: c.target[1] * disp_h,
            }
        })
        .collect();

    for _ in 0..8 {
        let mut moved = false;
        for i in 0..resolved.len() {
            for j in (i + 1)..resolved.len() {
                let (left, right) = resolved.split_at_mut(j);
                let (a, b) = (&mut left[i], &mut right[0]);
                let dx = (a.ax - b.ax).abs();
                let dy = (a.ay - b.ay).abs();
                let min_dx = (a.pill_w + b.pill_w) / 2.0 + 6.0;
                let min_dy = (a.pill_h + b.pill_h) / 2.0 + 6.0;
                if dx < min_dx && dy < min_dy {
                    let push = (min_dy - dy) / 2.0;
                    if a.ay <= b.ay {
                        a.ay -= push;
                        b.ay += push;
                    } else {
                        a.ay += push;
                        b.ay -= push;
                    }
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }

    for rc in &resolved {
        let left_edge = rc.ax - rc.pill_w / 2.0;
        let right_edge = rc.ax + rc.pill_w / 2.0;
        let top_edge = rc.ay - rc.pill_h / 2.0;
        let bottom_edge = rc.ay + rc.pill_h / 2.0;
        if left_edge < 0.0 {
            pad_left = pad_left.max(-left_edge + 16.0);
        }
        if right_edge > disp_w {
            pad_right = pad_right.max(right_edge - disp_w + 16.0);
        }
        if top_edge < 0.0 {
            let mut extra = -top_edge + 16.0;
            if !title.is_empty() {
                extra += 28.0;
            }
            pad_top = pad_top.max(extra);
        }
        if bottom_edge > disp_h {
            let mut extra = bottom_edge - disp_h + 16.0;
            if !spec.source.is_empty() {
                extra += 22.0;
            }
            pad_bottom = pad_bottom.max(extra);
        }
    }

    let total_w = pad_left + disp_w + pad_right;
    let total_h = pad_top + disp_h + pad_bottom;
    let mut out = String::new();
    out.push_str(&svg_open(total_w, total_h, "crop", false));
    out.push('\n');

    if !title.is_empty() {
        out.push_str(&format!(
            r##"  <text x="{:.1}" y="26" text-anchor="middle" font-size="14" font-weight="600" fill="{}"{}>{}</text>"##,
            total_w / 2.0,
            ColorInk,
            math_attr(&title),
            esc(&plain_math_fallback(&title))
        ));
        out.push('\n');
    }

    out.push_str(&format!(
        r##"  <rect x="{pad_left:.1}" y="{pad_top:.1}" width="{disp_w:.1}" height="{disp_h:.1}" rx="6" fill="#ffffff" stroke="{ColorRule}" stroke-width="1"/>"##,
    ));
    out.push('\n');

    let mime = if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "image/jpeg"
    } else {
        "image/png"
    };
    out.push_str(&format!(
        r##"  <image x="{pad_left:.1}" y="{pad_top:.1}" width="{disp_w:.1}" height="{disp_h:.1}" href="data:{mime};base64,{}" preserveAspectRatio="xMidYMid meet"/>"##,
        theme_base64_encode(&bytes)
    ));
    out.push('\n');

    for (i, rc) in resolved.iter().enumerate() {
        let style = tone(&rc.tone);
        let tx = pad_left + rc.tx;
        let ty = pad_top + rc.ty;
        let ax = pad_left + rc.ax;
        let ay = pad_top + rc.ay;
        let pill_x = ax - rc.pill_w / 2.0;
        let pill_y = ay - rc.pill_h / 2.0;
        let badge_x = pill_x + 13.0;
        let badge_y = pill_y + rc.pill_h / 2.0;
        let first_line_y = badge_y - (rc.lines.len() - 1) as f64 * 7.0;
        let label_x = pill_x + 27.0;

        out.push_str(&format!(
            r##"  <g class="carrel-callout"{}>"##,
            semantic_attrs(&rc.id, &rc.id, &rc.term, &rc.label)
        ));
        out.push('\n');
        out.push_str(&format!(
            r##"    <line x1="{ax:.1}" y1="{ay:.1}" x2="{tx:.1}" y2="{ty:.1}" stroke="#ffffff" stroke-opacity="0.85" stroke-width="4" stroke-linecap="round"/>"##
        ));
        out.push('\n');
        out.push_str(&format!(
            r##"    <line x1="{ax:.1}" y1="{ay:.1}" x2="{tx:.1}" y2="{ty:.1}" stroke="{}" stroke-width="1.8" stroke-linecap="round"/>"##,
            style.stroke
        ));
        out.push('\n');
        out.push_str(&format!(
            r##"    <circle cx="{tx:.1}" cy="{ty:.1}" r="5" fill="#ffffff" stroke="{}" stroke-width="2"/>"##,
            style.stroke
        ));
        out.push('\n');
        out.push_str(&format!(
            r##"    <circle cx="{tx:.1}" cy="{ty:.1}" r="2.2" fill="{}"/>"##,
            style.stroke
        ));
        out.push('\n');
        out.push_str(&format!(
            r##"    <rect x="{pill_x:.1}" y="{pill_y:.1}" width="{:.1}" height="{:.1}" rx="6" fill="{}" stroke="{}" stroke-width="1.5"/>"##,
            rc.pill_w,
            rc.pill_h,
            style.fill,
            style.stroke
        ));
        out.push('\n');
        out.push_str(&format!(
            r##"    <circle cx="{badge_x:.1}" cy="{badge_y:.1}" r="8.5" fill="{}"/>"##,
            style.stroke
        ));
        out.push('\n');
        out.push_str(&format!(
            r##"    <text x="{badge_x:.1}" y="{badge_y:.1}" text-anchor="middle" dominant-baseline="central" font-size="10" font-weight="700" fill="#ffffff">{}</text>"##,
            i + 1
        ));
        out.push('\n');
        out.push_str(&format!(
            r##"    <text x="{label_x:.1}" y="{first_line_y:.1}" dominant-baseline="central" font-size="11.5" font-weight="500" fill="{}">"##,
            style.text
        ));
        for (line_no, line) in rc.lines.iter().enumerate() {
            if line_no == 0 {
                out.push_str(&esc(line));
            } else {
                out.push_str(&format!(
                    r#"<tspan x="{label_x:.1}" dy="14.0">{}</tspan>"#,
                    esc(line)
                ));
            }
        }
        out.push_str("</text>\n  </g>\n");
    }

    if !spec.source.is_empty() {
        let footer = if spec.page > 0 {
            format!("{} p. {}", spec.source, spec.page)
        } else {
            spec.source.clone()
        };
        out.push_str(&format!(
            r##"  <text x="{:.1}" y="{:.1}" text-anchor="end" font-size="10" fill="{}">{}</text>"##,
            pad_left + disp_w,
            total_h - 10.0,
            ColorMuted,
            esc(&footer)
        ));
        out.push('\n');
    }
    out.push_str("</svg>\n");
    Ok(out.into_bytes())
}

/// The PNG bytes and pixel size of one crop.
#[derive(Clone, Debug, PartialEq)]
pub struct RasterCrop {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub box_: CropBox,
}

pub trait RasterCropper: Send + Sync {
    fn crop(
        &self,
        pdf_rel: &str,
        page: i32,
        box_arg: Option<&str>,
    ) -> Result<RasterCrop, VisualError>;
}

/// Go's fallback region when auto-detection finds no figure objects.
const BODY_BOX: &str = "0.04,0.12,0.92,0.80";

#[derive(Clone, Copy, Debug, Default)]
pub struct UnsupportedRasterCropper;

impl RasterCropper for UnsupportedRasterCropper {
    fn crop(
        &self,
        _pdf_rel: &str,
        _page: i32,
        _box_arg: Option<&str>,
    ) -> Result<RasterCrop, VisualError> {
        Err(VisualError::Unported(
            "PDF crop: unported in Rust port".to_owned(),
        ))
    }
}

/// Test-only double: fixture PNG bytes, with no PDF process or file write.
#[derive(Debug, Default)]
pub struct ScriptedRasterCropper {
    pages: Mutex<BTreeMap<(String, i32), Vec<u8>>>,
    calls: Mutex<Vec<String>>,
}

impl ScriptedRasterCropper {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_png(self, pdf_rel: &str, page: i32, png: impl Into<Vec<u8>>) -> Self {
        self.pages
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert((pdf_rel.to_owned(), page), png.into());
        self
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    fn record(&self, call: String) {
        self.calls
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(call);
    }
}

impl RasterCropper for ScriptedRasterCropper {
    fn crop(
        &self,
        pdf_rel: &str,
        page: i32,
        box_arg: Option<&str>,
    ) -> Result<RasterCrop, VisualError> {
        self.record(format!(
            "crop:{pdf_rel}#{page}:{}",
            box_arg
                .filter(|value| !value.trim().is_empty())
                .unwrap_or("auto")
        ));
        let source = self
            .pages
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(&(pdf_rel.to_owned(), page))
            .cloned()
            .ok_or_else(|| {
                VisualError::Invalid(format!("no scripted PNG for {pdf_rel:?} p.{page}"))
            })?;
        let selected = box_arg
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(BODY_BOX);
        let (png, width, height, box_) = crop_to_box(&source, parse_crop_box(selected)?)?;
        Ok(RasterCrop {
            png,
            width,
            height,
            box_,
        })
    }
}

/// Production cropper: every PDF page render goes through `PdfEngine`.
#[derive(Clone)]
pub struct ProductionRasterCropper {
    engine: Arc<dyn PdfEngine>,
    dpi: i32,
}

impl ProductionRasterCropper {
    pub fn new(course_dir: impl Into<PathBuf>) -> Self {
        Self::with_engine(crate::pdf::production_engine(course_dir), 200)
    }

    pub fn with_engine(engine: Arc<dyn PdfEngine>, dpi: i32) -> Self {
        Self { engine, dpi }
    }
}

impl RasterCropper for ProductionRasterCropper {
    fn crop(
        &self,
        pdf_rel: &str,
        page: i32,
        box_arg: Option<&str>,
    ) -> Result<RasterCrop, VisualError> {
        if page < 1 {
            return Err(VisualError::Invalid(format!(
                "bad page number {page}: want >= 1"
            )));
        }
        let rendered = self
            .engine
            .render_png(pdf_rel, &[page], self.dpi)
            .map_err(|error| VisualError::Invalid(error.to_string()))?;
        let source = rendered
            .get(&page)
            .ok_or_else(|| VisualError::Invalid(format!("no PNG produced for page {page}")))?;
        let selected = box_arg
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(BODY_BOX);
        let (png, width, height, box_) = crop_to_box(source, parse_crop_box(selected)?)?;
        Ok(RasterCrop {
            png,
            width,
            height,
            box_,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_caps_lines() {
        let lines = wrap("one two three four five six seven eight", 10, 2);
        assert_eq!(lines.len(), 2);
        assert!(lines[1].ends_with('…'));
    }
}
