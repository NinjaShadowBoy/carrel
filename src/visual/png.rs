//! PNG/JPEG header readers and real crop/encode helpers.

use super::VisualError;
use image::{DynamicImage, GenericImageView, ImageFormat, ImageReader};
use std::io::Cursor;

fn checked_dimensions(dims: (u32, u32), label: &str) -> Result<(u32, u32), VisualError> {
    if dims.0 == 0 || dims.1 == 0 {
        return Err(VisualError::Invalid(format!(
            "{label} has empty dimensions"
        )));
    }
    Ok(dims)
}

/// Return `(width, height)` from a PNG header.
pub fn png_dimensions(bytes: &[u8]) -> Result<(u32, u32), VisualError> {
    let dims = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png)
        .into_dimensions()
        .map_err(|error| VisualError::Invalid(format!("PNG: {error}")))?;
    checked_dimensions(dims, "PNG")
}

/// Read dimensions from a JPEG header; no pixel decoding is needed.
pub fn jpeg_dimensions(bytes: &[u8]) -> Result<(u32, u32), VisualError> {
    let dims = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Jpeg)
        .into_dimensions()
        .map_err(|error| VisualError::Invalid(format!("JPEG: {error}")))?;
    checked_dimensions(dims, "JPEG")
}

pub fn image_dimensions(bytes: &[u8]) -> Result<(u32, u32), VisualError> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| VisualError::Invalid(format!("image: {error}")))?;
    if !matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg)) {
        return Err(VisualError::Invalid("unsupported image format".to_owned()));
    }
    let dims = reader
        .into_dimensions()
        .map_err(|error| VisualError::Invalid(format!("image: {error}")))?;
    checked_dimensions(dims, "image")
}

pub fn decode_image(bytes: &[u8]) -> Result<DynamicImage, VisualError> {
    image::load_from_memory(bytes).map_err(|error| VisualError::Invalid(format!("image: {error}")))
}

pub fn encode_png(image: &DynamicImage) -> Result<Vec<u8>, VisualError> {
    let mut out = Cursor::new(Vec::new());
    image
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|error| VisualError::Invalid(format!("PNG encode: {error}")))?;
    Ok(out.into_inner())
}

/// Normalized `[x, y, w, h]` rectangle in top-left coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CropBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub fn parse_crop_box(input: &str) -> Result<CropBox, VisualError> {
    let parts: Vec<&str> = input.split(',').map(str::trim).collect();
    if parts.len() != 4 {
        return Err(VisualError::Invalid(format!(
            "invalid crop box {input:?}: expected x,y,w,h"
        )));
    }
    let mut values = [0.0; 4];
    for (slot, part) in values.iter_mut().zip(parts) {
        *slot = part
            .parse::<f64>()
            .map_err(|_| VisualError::Invalid(format!("invalid crop box number {part:?}")))?;
    }
    let [x, y, w, h] = values;
    if !values.iter().all(|value| value.is_finite())
        || !(0.0..1.0).contains(&x)
        || !(0.0..1.0).contains(&y)
        || w <= 0.0
        || h <= 0.0
        || x + w > 1.0
        || y + h > 1.0
    {
        return Err(VisualError::Invalid(format!(
            "invalid crop box {input:?}: want x,y in [0,1) and positive w,h inside the page"
        )));
    }
    Ok(CropBox { x, y, w, h })
}

/// Crop to a normalized box, returning the bytes, pixel size and applied box.
pub fn crop_to_box(
    bytes: &[u8],
    box_: CropBox,
) -> Result<(Vec<u8>, u32, u32, CropBox), VisualError> {
    let image = decode_image(bytes)?;
    let (full_w, full_h) = image.dimensions();
    let x0 = ((box_.x * full_w as f64).floor() as u32).min(full_w.saturating_sub(1));
    let y0 = ((box_.y * full_h as f64).floor() as u32).min(full_h.saturating_sub(1));
    let x1 = (((box_.x + box_.w) * full_w as f64).ceil() as u32).clamp(x0 + 1, full_w);
    let y1 = (((box_.y + box_.h) * full_h as f64).ceil() as u32).clamp(y0 + 1, full_h);
    let width = x1 - x0;
    let height = y1 - y0;
    Ok((
        encode_png(&image.crop_imm(x0, y0, width, height))?,
        width,
        height,
        box_,
    ))
}

pub fn crop_with_box(
    bytes: &[u8],
    box_: CropBox,
) -> Result<(Vec<u8>, u32, u32, CropBox), VisualError> {
    crop_to_box(bytes, box_)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(w, h)
            .write_to(&mut buf, ImageFormat::Png)
            .unwrap();
        buf.into_inner()
    }

    #[test]
    fn rejects_broken_headers() {
        const SIGNATURE: &[u8; 8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        assert!(png_dimensions(b"not a png at all").is_err());
        let mut header = [0u8; 24];
        header[..8].copy_from_slice(SIGNATURE);
        assert!(png_dimensions(&header).is_err());
        assert!(jpeg_dimensions(b"not jpeg").is_err());
    }

    #[test]
    fn crops_normalized_boxes() {
        let source = png(200, 100);
        assert_eq!(image_dimensions(&source).unwrap(), (200, 100));
        let box_ = parse_crop_box("0.25,0.5,0.5,0.25").unwrap();
        let (out, w, h, _) = crop_to_box(&source, box_).unwrap();
        assert_eq!((w, h), (100, 25));
        assert_eq!(png_dimensions(&out).unwrap(), (100, 25));
        assert!(parse_crop_box("1,0,0.2,0.2").is_err());
        assert!(parse_crop_box("0,0,0,1").is_err());
        assert!(parse_crop_box("0,0,0.5").is_err());
    }
}
