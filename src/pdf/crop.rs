//! Crop boxes and page cropping.

use super::analysis::{box_key, template_boxes};
use super::{Page, PdfEngine, PdfError};
use image::GenericImageView as _;

pub(super) const BODY_BOX: CropBox = CropBox {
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

pub(super) fn validate_crop_box(box_: CropBox) -> Result<CropBox, PdfError> {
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

pub(super) fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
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
