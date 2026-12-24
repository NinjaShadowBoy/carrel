//! Command lines for the PDFium helper, Poppler and mutool, and parsing of their output.

use super::tools::poppler_program;
use super::{Page, PdfError};
use crate::procutil::{CommandOutput, CommandSpec};
use std::path::Path;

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

pub(super) fn checked_output(
    spec: &CommandSpec,
    output: CommandOutput,
) -> Result<Vec<u8>, PdfError> {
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

pub(super) fn clamped_dpi(dpi: i32) -> i32 {
    if dpi <= 0 { 200 } else { dpi.clamp(72, 300) }
}
