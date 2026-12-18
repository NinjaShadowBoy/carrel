//! Semantic SVG helpers shared by every offline-safe engine.

// Names mirror the Go visual package's exported color/font identifiers.
#![allow(non_upper_case_globals)]

use super::util::{has_math, html_escape, plain_math};

pub const ColorBG: &str = "var(--diag-bg, #ffffff)";
pub const ColorSurface: &str = "var(--diag-surface, #fafafa)";
pub const ColorSurface2: &str = "var(--diag-surface-2, #f4f4f5)";
pub const ColorInk: &str = "var(--diag-ink, #18181b)";
pub const ColorInk2: &str = "var(--diag-ink-2, #3f3f46)";
pub const ColorMuted: &str = "var(--diag-muted, #67676f)";
pub const ColorRule: &str = "var(--diag-rule, #e7e7ea)";
pub const ColorRuleStrong: &str = "var(--diag-rule-strong, #d4d4d8)";
pub const ColorAccent: &str = "var(--diag-accent, #2563eb)";
pub const ColorAccentSoft: &str = "var(--diag-accent-soft, #eff6ff)";
pub const ColorOK: &str = "var(--diag-ok, #15803d)";
pub const ColorOKSoft: &str = "var(--diag-ok-soft, #ecf8f0)";
pub const ColorWarn: &str = "var(--diag-warn, #a15c07)";
pub const ColorWarnSoft: &str = "var(--diag-warn-soft, #fdf6e3)";
pub const ColorBad: &str = "var(--diag-bad, #b91c1c)";
pub const ColorBadSoft: &str = "var(--diag-bad-soft, #fdf0f0)";
pub const FontSans: &str = r#"var(--diag-font-sans, "Segoe UI", -apple-system, BlinkMacSystemFont, "Inter", system-ui, sans-serif)"#;
pub const FontMono: &str =
    r#"var(--diag-font-mono, ui-monospace, "Cascadia Code", "SF Mono", Consolas, monospace)"#;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToneStyle {
    pub fill: String,
    pub stroke: String,
    pub text: String,
}

pub fn tone(name: &str) -> ToneStyle {
    let style = |fill: &str, stroke: &str, text: &str| ToneStyle {
        fill: fill.to_owned(),
        stroke: stroke.to_owned(),
        text: text.to_owned(),
    };
    match name.trim().to_ascii_lowercase().as_str() {
        "focus" | "accent" | "primary" => style(ColorAccentSoft, ColorAccent, ColorInk),
        "ok" | "success" | "good" => style(ColorOKSoft, ColorOK, ColorInk),
        "warn" | "warning" => style(ColorWarnSoft, ColorWarn, ColorInk),
        "bad" | "danger" | "error" => style(ColorBadSoft, ColorBad, ColorInk),
        "muted" | "neutral" => style(ColorSurface2, ColorRuleStrong, ColorMuted),
        "cat-1" | "1" => style(
            "var(--diag-cat-1-soft, #eff6ff)",
            "var(--diag-cat-1, #2563eb)",
            ColorInk,
        ),
        "cat-2" | "2" => style(
            "var(--diag-cat-2-soft, #ecfdf5)",
            "var(--diag-cat-2, #059669)",
            ColorInk,
        ),
        "cat-3" | "3" => style(
            "var(--diag-cat-3-soft, #fffbeb)",
            "var(--diag-cat-3, #d97706)",
            ColorInk,
        ),
        "cat-4" | "4" => style(
            "var(--diag-cat-4-soft, #faf5ff)",
            "var(--diag-cat-4, #7c3aed)",
            ColorInk,
        ),
        "cat-5" | "5" => style(
            "var(--diag-cat-5-soft, #fff1f2)",
            "var(--diag-cat-5, #e11d48)",
            ColorInk,
        ),
        "cat-6" | "6" => style(
            "var(--diag-cat-6-soft, #ecfeff)",
            "var(--diag-cat-6, #0891b2)",
            ColorInk,
        ),
        _ => style(ColorSurface, ColorRuleStrong, ColorInk),
    }
}

pub fn series_color(i: usize) -> String {
    let names = ["cat-1", "cat-2", "cat-3", "cat-4", "cat-5", "cat-6"];
    tone(names[i % names.len()]).stroke
}

pub fn svg_open(width: f64, height: f64, engine: &str, adaptive: bool) -> String {
    let theme = if adaptive { "adaptive" } else { "fixed" };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width:.1} {height:.1}" width="{width:.0}" height="{height:.0}" data-carrel-engine="{}" data-carrel-theme="{theme}" style="font-family:{}">"#,
        esc(engine),
        esc(FontSans)
    )
}

pub fn esc(s: &str) -> String {
    html_escape(s)
}

pub fn math_attr(text: &str) -> String {
    if has_math(text) {
        format!(r#" data-math="{}""#, esc(text))
    } else {
        String::new()
    }
}

pub fn plain_math_fallback(text: &str) -> String {
    plain_math(text)
}

pub fn semantic_attrs(label_id: &str, region_id: &str, term_id: &str, text: &str) -> String {
    let mut out = String::new();
    if !label_id.is_empty() {
        out.push_str(&format!(r#" data-label-id="{}""#, esc(label_id)));
    }
    if !region_id.is_empty() {
        out.push_str(&format!(r#" data-region="{}""#, esc(region_id)));
    }
    if !term_id.is_empty() {
        out.push_str(&format!(r#" data-term="{}""#, esc(term_id)));
    }
    out.push_str(&math_attr(text));
    out
}

/// Kept private to the helper module; re-exported for the crop renderer.
pub(crate) use crate::visual::util::base64_encode as theme_base64_encode;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semantic_svg_contract() {
        assert_eq!(
            semantic_attrs("c1", "c1", "2pc", "phase $T_1$"),
            r#" data-label-id="c1" data-region="c1" data-term="2pc" data-math="phase $T_1$""#
        );
        assert!(svg_open(10.0, 20.0, "structure", true).contains("data-carrel-theme=\"adaptive\""));
        assert_eq!(tone("focus").stroke, ColorAccent);
        assert_eq!(theme_base64_encode(b"foo"), "Zm9v");
    }
}
