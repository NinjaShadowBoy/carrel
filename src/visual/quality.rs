//! Deterministic, zero-token layout diagnostics for rendered SVGs.

use serde::Serialize;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Metrics {
    #[serde(skip_serializing_if = "is_zero")]
    pub width: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub height: f64,
    #[serde(rename = "aspect_ratio", skip_serializing_if = "is_zero")]
    pub aspect_ratio: f64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

fn root_open_tag(svg: &str) -> Option<&str> {
    let start = svg.find("<svg")?;
    let end = svg[start..].find('>')?;
    Some(&svg[start..start + end + 1])
}

fn attr(tag: &str, name: &str) -> Option<String> {
    for (i, _) in tag.match_indices(name) {
        let prev = if i == 0 {
            None
        } else {
            tag[..i].chars().last()
        };
        if !prev.is_none_or(|c| c.is_ascii_whitespace() || c == '<') {
            continue;
        }
        let rest = tag[i + name.len()..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
        let Some(rest) = rest.trim_start().strip_prefix('"') else {
            continue;
        };
        if let Some(end) = rest.find('"') {
            return Some(rest[..end].to_owned());
        }
    }
    None
}

fn num_prefix(s: &str) -> Option<f64> {
    let end = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(s.len());
    s[..end].parse::<f64>().ok()
}

fn parse_root_box(svg: &str) -> (f64, f64, f64) {
    let Some(tag) = root_open_tag(svg) else {
        return (0.0, 0.0, 0.0);
    };
    if let Some(vb) = attr(tag, "viewBox") {
        let normalized = vb.replace(',', " ");
        let parts: Vec<&str> = normalized.split_whitespace().collect();
        if parts.len() == 4 {
            let x0 = parts[0].parse::<f64>().unwrap_or(0.0);
            let w = parts[2].parse::<f64>().unwrap_or(0.0);
            let h = parts[3].parse::<f64>().unwrap_or(0.0);
            if w > 0.0 && h > 0.0 {
                return (x0, w, h);
            }
        }
    }
    let w = attr(tag, "width")
        .and_then(|v| num_prefix(&v))
        .unwrap_or(0.0);
    let h = attr(tag, "height")
        .and_then(|v| num_prefix(&v))
        .unwrap_or(0.0);
    (0.0, w, h)
}

fn strip_tags(inner: &str) -> String {
    let mut out = String::new();
    let mut rest = inner;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        out.push('\n');
        let Some(end) = rest[start..].find('>') else {
            return out;
        };
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    out
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        let Some(end) = rest.find(';') else {
            out.push_str(rest);
            return out;
        };
        let entity = &rest[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" | "#34" => Some('"'),
            "#39" => Some('\''),
            _ => None,
        };
        if let Some(c) = decoded {
            out.push(c);
        } else {
            out.push_str(&rest[..=end]);
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

#[derive(Clone, Copy)]
struct TextBox {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl TextBox {
    fn area(self) -> f64 {
        let w = self.x1 - self.x0;
        let h = self.y1 - self.y0;
        if w > 0.0 && h > 0.0 { w * h } else { 0.0 }
    }
}

pub fn analyze_svg(svg: &[u8], engine: &str, src_hint: &str) -> Metrics {
    let mut m = Metrics::default();
    let s = String::from_utf8_lossy(svg);
    if s.is_empty() {
        return m;
    }
    let (min_x, w, h) = parse_root_box(&s);
    m.width = (w * 10.0).round() / 10.0;
    m.height = (h * 10.0).round() / 10.0;
    if w > 0.0 && h > 0.0 {
        m.aspect_ratio = ((w / h) * 100.0).round() / 100.0;
        let wide_limit = if engine == "structure" || engine == "wave" {
            3.60
        } else {
            2.50
        };
        if m.aspect_ratio < 0.60 {
            m.warnings.push(format!(
                "very tall diagram ({:.0}x{:.0}, ratio {:.2}) — consider `direction: right` or `grid-columns: 2`",
                w, h, m.aspect_ratio
            ));
        } else if m.aspect_ratio > wide_limit {
            m.warnings.push(format!(
                "very wide diagram ({:.0}x{:.0}, ratio {:.2}) — consider `grid-columns` or `direction: down`",
                w, h, m.aspect_ratio
            ));
        }
    }

    if w > 0.0 {
        let mut clipped_left = 0;
        let mut clipped_right = 0;
        let mut boxes = Vec::new();
        let check_overlaps = matches!(engine, "plot" | "structure" | "scene" | "crop" | "geo");
        let mut pos = 0;
        while let Some(rel) = s[pos..].find("<text") {
            let start = pos + rel;
            let Some(gt) = s[start..].find('>') else {
                break;
            };
            let tag = &s[start..start + gt];
            let content_start = start + gt + 1;
            let Some(close) = s[content_start..].find("</text>") else {
                break;
            };
            let inner = &s[content_start..content_start + close];
            pos = content_start + close + 7;
            if tag.contains("rotate(") {
                continue;
            }
            let Some(x) = attr(tag, "x").and_then(|v| num_prefix(&v)) else {
                continue;
            };
            let plain = unescape(&strip_tags(inner));
            let mut max_len = 0;
            let mut line_count = 0;
            for line in plain.split('\n') {
                let n = line.trim().chars().count();
                if n > 0 {
                    line_count += 1;
                    max_len = max_len.max(n);
                }
            }
            if max_len == 0 {
                continue;
            }
            let fs = attr(tag, "font-size")
                .and_then(|v| num_prefix(&v))
                .filter(|v| *v > 0.0)
                .unwrap_or(12.0);
            let est_w = max_len as f64 * fs * 0.56;
            let anchor = attr(tag, "text-anchor").unwrap_or_default();
            let (left_edge, right_edge) = match anchor.as_str() {
                "end" => (x - est_w, x),
                "middle" => (x - est_w / 2.0, x + est_w / 2.0),
                _ => (x, x + est_w),
            };
            if left_edge < min_x - 8.0 {
                clipped_left += 1;
            }
            if right_edge > min_x + w + 8.0 {
                clipped_right += 1;
            }
            if check_overlaps
                && max_len >= 3
                && let Some(y) = attr(tag, "y").and_then(|v| num_prefix(&v))
            {
                let est_h = line_count as f64 * fs * 1.15;
                let y0 = if tag.contains(r#"dominant-baseline="central""#) {
                    y - est_h / 2.0
                } else {
                    y - fs * 0.85
                };
                boxes.push(TextBox {
                    x0: left_edge,
                    y0,
                    x1: right_edge,
                    y1: y0 + est_h,
                });
            }
        }
        if clipped_left > 0 || clipped_right > 0 {
            m.warnings.push(format!(
                "possible text clipping ({clipped_left} left, {clipped_right} right) outside viewBox — shorten labels or widen margins"
            ));
        }
        if boxes.len() > 1 {
            let mut overlaps = 0;
            for i in 0..boxes.len() {
                for j in (i + 1)..boxes.len() {
                    let iw = boxes[i].x1.min(boxes[j].x1) - boxes[i].x0.max(boxes[j].x0);
                    let ih = boxes[i].y1.min(boxes[j].y1) - boxes[i].y0.max(boxes[j].y0);
                    let min_area = boxes[i].area().min(boxes[j].area());
                    if iw > 6.0 && ih > 5.0 && min_area > 0.0 && iw * ih / min_area > 0.25 {
                        overlaps += 1;
                    }
                }
            }
            if overlaps > 0 {
                m.warnings.push(format!(
                    "possible overlapping text labels ({overlaps} pairs) — shorten labels or increase spacing"
                ));
            }
        }
    }

    let marker = "data-scene-warning=\"";
    let mut rest = s.as_ref();
    while let Some(pos) = rest.find(marker) {
        rest = &rest[pos + marker.len()..];
        if let Some(end) = rest.find('"') {
            m.warnings.push(unescape(&rest[..end]));
            rest = &rest[end + 1..];
        } else {
            break;
        }
    }

    if engine == "d2" && !src_hint.is_empty() {
        let lower = src_hint.to_ascii_lowercase();
        let has_c4 = lower.contains("c4_boundary")
            || lower.contains("c4_container")
            || lower.contains("c4_system");
        let has_legend =
            lower.contains("legend=") || lower.contains("legend:") || lower.contains("clé");
        if has_c4 && !has_legend {
            m.warnings.push(
                "C4 diagram has no legend — add `# carrel: legend=focus:Core,c4_container:Component`"
                    .to_owned(),
            );
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratio_and_c4_warnings() {
        let svg = r##"<svg viewBox="0 0 1000 100"><text x="10" y="20">hello</text></svg>"##;
        let m = analyze_svg(svg.as_bytes(), "d2", "c4_boundary x");
        assert_eq!(m.aspect_ratio, 10.0);
        assert!(m.warnings.iter().any(|w| w.contains("very wide diagram")));
        assert!(
            m.warnings
                .iter()
                .any(|w| w.contains("C4 diagram has no legend"))
        );
    }
}
