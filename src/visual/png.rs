//! PNG IHDR reader. No pixel decoding and no image generation.

use super::VisualError;

const SIGNATURE: &[u8; 8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

fn be_u32(bytes: &[u8]) -> u32 {
    let mut buf = [0u8; 4];
    buf.copy_from_slice(bytes);
    u32::from_be_bytes(buf)
}

/// Return `(width, height)` from a PNG IHDR chunk.
pub fn png_dimensions(bytes: &[u8]) -> Result<(u32, u32), VisualError> {
    if bytes.len() < 24 || !bytes.starts_with(SIGNATURE) {
        return Err(VisualError::Invalid("invalid PNG signature".to_owned()));
    }
    if &bytes[12..16] != b"IHDR" {
        return Err(VisualError::Invalid("PNG IHDR chunk is missing".to_owned()));
    }
    if be_u32(&bytes[8..12]) != 13 {
        return Err(VisualError::Invalid("invalid PNG IHDR length".to_owned()));
    }
    let (w, h) = (be_u32(&bytes[16..20]), be_u32(&bytes[20..24]));
    if w == 0 || h == 0 {
        return Err(VisualError::Invalid("PNG has empty dimensions".to_owned()));
    }
    Ok((w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_broken_headers() {
        assert!(png_dimensions(b"not a png at all").is_err());
        let mut header = [0u8; 24];
        header[..8].copy_from_slice(SIGNATURE);
        assert!(png_dimensions(&header).is_err());
    }
}
