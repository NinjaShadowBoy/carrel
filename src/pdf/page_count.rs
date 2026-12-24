//! Page counting straight from the PDF bytes, without an engine.

use super::PdfError;
use flate2::read::ZlibDecoder;
use std::io::Read as _;
use std::path::Path;

pub(super) const MAX_PAGE_COUNT_FILE: u64 = 300 << 20;
pub(super) const MAX_OBJSTM_BYTES: u64 = 64 << 20;

pub(super) fn is_page_dict(bytes: &[u8], at: usize) -> bool {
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

pub(super) fn count_page_dicts(bytes: &[u8]) -> usize {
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

pub(super) fn find_stream(bytes: &[u8]) -> Option<(usize, usize)> {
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
