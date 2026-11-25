//! Go-equivalent PDF reads through the native PDFium library.
//!
//! The library is loaded lazily; callers use `PdfiumEngine::available()` to
//! fall back to the existing Poppler path when no `pdfium.dll`/`.so` is present.

use super::{BBox, Page, PdfError, clean_text};
use image::ImageFormat;
use pdfium::{ObjectType, PdfiumDocument, PdfiumError, PdfiumRenderConfig};
use std::{collections::BTreeMap, io::Cursor, path::Path};

fn map_error(error: PdfiumError) -> PdfError {
    if matches!(error, PdfiumError::LibraryError(_)) {
        PdfError::Unported(format!("PDFium: {error}"))
    } else {
        PdfError::Invalid(format!("PDFium: {error}"))
    }
}

pub(super) fn available() -> bool {
    pdfium::try_lib().is_ok()
}

fn open(path: &Path) -> Result<PdfiumDocument, PdfError> {
    if !available() {
        return Err(PdfError::Unported(
            "PDFium native library is not installed".into(),
        ));
    }
    let bytes = std::fs::read(path)?;
    PdfiumDocument::new_from_reader(Cursor::new(bytes), None).map_err(map_error)
}

/// Read every page's cleaned text and figure objects, as Go's `Pages` does.
pub(super) fn pages(path: &Path) -> Result<Vec<Page>, PdfError> {
    let document = open(path)?;
    let count = document.page_count().max(0);
    let mut out = Vec::with_capacity(count as usize);
    for index in 0..count {
        let mut page = Page {
            n: index + 1,
            ..Page::default()
        };
        let Ok(pdf_page) = document.page(index) else {
            out.push(page);
            continue;
        };
        if let Ok(text) = pdf_page.text() {
            page.text = clean_text(&text.full());
        }
        let width = pdf_page.width() as f64;
        let height = pdf_page.height() as f64;
        let mut area = 0.0_f64;
        for object in pdf_page.objects().flatten() {
            match object.get_type() {
                ObjectType::Image => {
                    page.images += 1;
                    let (mut left, mut bottom, mut right, mut top) = (0.0_f32, 0.0, 0.0, 0.0);
                    if object
                        .get_bounds(&mut left, &mut bottom, &mut right, &mut top)
                        .is_ok()
                    {
                        area += f64::from((right - left) * (top - bottom));
                        if width > 0.0 && height > 0.0 {
                            page.boxes.push(BBox {
                                l: f64::from(left) / width,
                                b: f64::from(bottom) / height,
                                r: f64::from(right) / width,
                                t: f64::from(top) / height,
                            });
                        }
                    }
                }
                ObjectType::Path => page.paths += 1,
                _ => {}
            }
        }
        if width > 0.0 && height > 0.0 {
            page.image_area = (area / (width * height)).min(1.0);
        }
        out.push(page);
    }
    Ok(out)
}

/// Render the requested 1-based pages at `dpi`, skipping out-of-range pages.
pub(super) fn render_png(
    path: &Path,
    pages: &[i32],
    dpi: i32,
) -> Result<BTreeMap<i32, Vec<u8>>, PdfError> {
    if dpi < 1 {
        return Err(PdfError::Invalid(format!("invalid DPI {dpi}")));
    }
    let document = open(path)?;
    let count = document.page_count();
    let scale = dpi as f32 / 72.0;
    let mut out = BTreeMap::new();
    for number in pages {
        if *number < 1 || *number > count {
            continue;
        }
        let page = document.page(number - 1).map_err(map_error)?;
        let width = ((page.width() * scale).round() as i32).max(1);
        let height = ((page.height() * scale).round() as i32).max(1);
        let config = PdfiumRenderConfig::new()
            .with_size(width, height)
            .with_scale(scale);
        let bitmap = page.render(&config).map_err(map_error)?;
        let image = bitmap.as_rgba8_image().map_err(map_error)?;
        let mut bytes = Cursor::new(Vec::new());
        image
            .write_to(&mut bytes, ImageFormat::Png)
            .map_err(|error| PdfError::Invalid(format!("PNG encode: {error}")))?;
        out.insert(*number, bytes.into_inner());
    }
    Ok(out)
}
