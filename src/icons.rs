//! Course-badge SVG sanitizer for 24x24 inline course icons inheriting `currentColor`.

/// Maximum byte length of a sanitized inline course icon SVG.
pub const MAX_COURSE_SVG_BYTES: usize = 8192;

#[inline]
fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0c)
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && is_ws(b[i]) {
        i += 1;
    }
    i
}

fn find_tag_end(b: &[u8], mut i: usize) -> Option<usize> {
    let mut quote = None;
    while i < b.len() {
        match quote {
            Some(q) if b[i] == q => quote = None,
            None if matches!(b[i], b'"' | b'\'') => quote = Some(b[i]),
            None if b[i] == b'>' => return Some(i),
            _ => {}
        }
        i += 1;
    }
    None
}

fn find_svg_open_tag(s: &str) -> Option<(usize, usize)> {
    let lower = s.to_ascii_lowercase();
    let b = lower.as_bytes();
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find("<svg") {
        let start = pos + rel;
        if b.get(start + 4)
            .is_some_and(|&c| is_ws(c) || c == b'>' || c == b'/')
        {
            return find_tag_end(b, start + 4).map(|gt| (start, gt + 1));
        }
        pos = start + 4;
    }
    None
}

fn extract_svg_block(raw: &str) -> Result<&str, String> {
    let (open_start, open_end) =
        find_svg_open_tag(raw).ok_or_else(|| "no <svg> element found".to_owned())?;
    if raw[..open_end].trim_end().ends_with("/>") {
        return Err("missing closing </svg> tag".to_owned());
    }
    let lower = raw.to_ascii_lowercase();
    let b = lower.as_bytes();
    let (mut depth, mut i) = (1usize, open_end);
    while i < b.len() {
        if b[i] == b'<' {
            if lower[i..].starts_with("</svg") {
                let k = skip_ws(b, i + 5);
                if b.get(k) == Some(&b'>') {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(&raw[open_start..=k]);
                    }
                    i = k + 1;
                    continue;
                }
            } else if lower[i..].starts_with("<svg")
                && b.get(i + 4)
                    .is_some_and(|&c| is_ws(c) || c == b'>' || c == b'/')
                && let Some(gt) = find_tag_end(b, i + 4)
            {
                if !raw[i..gt].trim_end().ends_with('/') {
                    depth += 1;
                }
                i = gt + 1;
                continue;
            }
        }
        i += 1;
    }
    Err("missing closing </svg> tag".to_owned())
}

fn strip_comments(mut rest: &str) -> String {
    let mut out = String::with_capacity(rest.len());
    while let Some(s) = rest.find("<!--") {
        out.push_str(&rest[..s]);
        match rest[s + 4..].find("-->") {
            Some(e) => rest = &rest[s + 4 + e + 3..],
            None => {
                out.push_str(&rest[s..]);
                return out;
            }
        }
    }
    out.push_str(rest);
    out
}

fn strip_tag_block_ci(input: &str, tag: &str) -> String {
    let mut out = input.to_owned();
    let (open, close) = (format!("<{tag}"), format!("</{tag}"));
    let mut from = 0;
    loop {
        let lower = out.to_ascii_lowercase();
        let Some(rel) = lower[from..].find(&open) else {
            break;
        };
        let start = from + rel;
        if !lower
            .as_bytes()
            .get(start + open.len())
            .is_some_and(|&c| is_ws(c) || c == b'>' || c == b'/')
        {
            from = start + open.len();
            continue;
        }
        let Some(gt) = find_tag_end(out.as_bytes(), start + open.len()) else {
            break;
        };
        if out[start..gt].trim_end().ends_with('/') {
            out.replace_range(start..=gt, "");
            continue;
        }
        let mut scan = gt + 1;
        let closed = loop {
            let Some(crel) = lower[scan..].find(&close) else {
                break None;
            };
            let cstart = scan + crel;
            let k = skip_ws(lower.as_bytes(), cstart + close.len());
            if lower.as_bytes().get(k) == Some(&b'>') {
                break Some(k + 1);
            }
            scan = cstart + close.len();
        };
        match closed {
            Some(end) => out.replace_range(start..end, ""),
            None => from = gt + 1,
        }
    }
    out
}

/// Returns `(full_start, full_end, val_start, val_end)` for every quoted `name="..."` in `tag`.
fn find_attr_spans(tag: &str, name: &str) -> Vec<(usize, usize, usize, usize)> {
    let mut spans = Vec::new();
    let b = tag.as_bytes();
    let (mut i, mut quote) = (0, None::<u8>);
    while i < b.len() {
        if let Some(q) = quote {
            if b[i] == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if matches!(b[i], b'"' | b'\'') {
            quote = Some(b[i]);
            i += 1;
            continue;
        }
        if is_ws(b[i])
            && tag
                .get(i + 1..i + 1 + name.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(name))
        {
            let eq = skip_ws(b, i + 1 + name.len());
            if b.get(eq) == Some(&b'=') {
                let qpos = skip_ws(b, eq + 1);
                if let Some(&q @ (b'"' | b'\'')) = b.get(qpos)
                    && let Some(rel_end) = tag[qpos + 1..].find(q as char)
                {
                    let val_end = qpos + 1 + rel_end;
                    spans.push((i, val_end + 1, qpos + 1, val_end));
                    i = val_end + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    spans
}

fn remove_attr(tag: &str, name: &str) -> String {
    let spans = find_attr_spans(tag, name);
    if spans.is_empty() {
        return tag.to_owned();
    }
    let mut out = String::with_capacity(tag.len());
    let mut last = 0;
    for (s, e, _, _) in spans {
        out.push_str(&tag[last..s]);
        last = e;
    }
    out.push_str(&tag[last..]);
    out
}

fn attr_value<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    find_attr_spans(tag, name)
        .first()
        .map(|&(_, _, vs, ve)| &tag[vs..ve])
}

fn contains_tag_word_ci(lower: &str, needle: &str) -> bool {
    let b = lower.as_bytes();
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find(needle) {
        let end = pos + rel + needle.len();
        if b.get(end)
            .is_none_or(|&c| !c.is_ascii_alphanumeric() && c != b'_')
        {
            return true;
        }
        pos = end;
    }
    false
}

fn is_unsafe_url(lower: &str) -> bool {
    ["http://", "https://", "//", "data:"]
        .iter()
        .any(|p| lower.starts_with(p))
}

fn has_unsafe_attr_or_event(lower: &str) -> bool {
    let b = lower.as_bytes();
    for i in 0..b.len() {
        if !(is_ws(b[i]) || b[i] == b'/') {
            continue;
        }
        let rest = &lower[i + 1..];
        if rest.starts_with("on") && rest.as_bytes().get(2).is_some_and(u8::is_ascii_alphabetic) {
            let mut k = i + 4;
            while k < b.len() && b[k].is_ascii_alphabetic() {
                k += 1;
            }
            if b.get(skip_ws(b, k)) == Some(&b'=') {
                return true;
            }
        }
        let attr_len = ["xlink:href", "href", "src"]
            .iter()
            .find(|&&a| rest.starts_with(a))
            .map_or(0, |a| a.len());
        if attr_len > 0 {
            let eq = skip_ws(b, i + 1 + attr_len);
            if b.get(eq) == Some(&b'=') {
                let mut v = skip_ws(b, eq + 1);
                if matches!(b.get(v), Some(b'"' | b'\'')) {
                    v = skip_ws(b, v + 1);
                }
                if is_unsafe_url(&lower[v..]) {
                    return true;
                }
            }
        }
    }
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find("url") {
        let start = pos + rel;
        let prev_ok = start == 0 || (!b[start - 1].is_ascii_alphanumeric() && b[start - 1] != b'_');
        if prev_ok {
            let open = skip_ws(b, start + 3);
            if b.get(open) == Some(&b'(') {
                let mut v = skip_ws(b, open + 1);
                if matches!(b.get(v), Some(b'"' | b'\'')) {
                    v = skip_ws(b, v + 1);
                }
                if is_unsafe_url(&lower[v..]) {
                    return true;
                }
            }
        }
        pos = start + 3;
    }
    false
}

fn has_course_unsafe(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    [
        "<script",
        "<foreignobject",
        "<image",
        "<iframe",
        "<object",
        "<embed",
        "javascript:",
        "<!entity",
    ]
    .iter()
    .any(|bad| lower.contains(bad))
        || contains_tag_word_ci(&lower, "<use")
        || has_unsafe_attr_or_event(&lower)
}

fn has_course_primitive(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    [
        "<path",
        "<circle",
        "<rect",
        "<line",
        "<polyline",
        "<polygon",
        "<ellipse",
    ]
    .iter()
    .any(|tag| contains_tag_word_ci(&lower, tag))
}

fn replace_bw_color_attr(s: &str, attr_name: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let (mut last, mut pos) = (0, 0);
    while let Some(rel) = lower[pos..].find(attr_name) {
        let i = pos + rel;
        let prev_ok =
            i == 0 || !matches!(b[i - 1], b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'-');
        let eq = skip_ws(b, i + attr_name.len());
        let qpos = skip_ws(b, eq + 1);
        if prev_ok
            && b.get(eq) == Some(&b'=')
            && let Some(&q @ (b'"' | b'\'')) = b.get(qpos)
            && let Some(rel_end) = s[qpos + 1..].find(q as char)
        {
            let val_end = qpos + 1 + rel_end;
            if matches!(
                &lower[qpos + 1..val_end],
                "#000000" | "#000" | "#ffffff" | "#fff" | "black" | "white"
            ) {
                out.push_str(&s[last..i]);
                out.push_str(&format!(r#"{attr_name}="currentColor""#));
                last = val_end + 1;
            }
            pos = val_end + 1;
        } else {
            pos = i + attr_name.len();
        }
    }
    out.push_str(&s[last..]);
    out
}

fn parse_view_box(vb: &str) -> Result<(f64, f64, f64, f64), String> {
    let parts: Vec<f64> = vb
        .split([' ', ',', '\t', '\n', '\r'])
        .filter(|p| !p.is_empty())
        .map(|p| p.parse::<f64>().ok().filter(|v| v.is_finite()))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| format!("bad viewBox {vb:?}"))?;
    match parts.as_slice() {
        &[x, y, w, h] => Ok((x, y, w, h)),
        _ => Err(format!("bad viewBox {vb:?}")),
    }
}

fn num_prefix(s: &str) -> Option<f64> {
    let end = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(s.len());
    (end > 0)
        .then(|| s[..end].parse::<f64>().ok())
        .flatten()
        .filter(|v| v.is_finite())
}

fn format_num(f: f64) -> String {
    let s = format!("{f:.4}");
    let t = s.trim_end_matches('0').trim_end_matches('.');
    if t.is_empty() || t == "-0" || t == "-" {
        "0".to_owned()
    } else {
        t.to_owned()
    }
}

/// Extract, validate, and normalize an SVG intended as a 24x24 course badge icon
/// inheriting `currentColor`.
pub fn sanitize_course_svg(raw: &str) -> Result<String, String> {
    let mut m = strip_comments(extract_svg_block(raw)?);
    for tag in ["title", "desc", "metadata", "style"] {
        m = strip_tag_block_ci(&m, tag);
    }
    let m = m.trim();
    if m.len() > MAX_COURSE_SVG_BYTES {
        return Err(format!(
            "SVG is too large ({} bytes, max {MAX_COURSE_SVG_BYTES})",
            m.len()
        ));
    }
    if has_course_unsafe(m) {
        return Err("SVG contains disallowed elements or attributes".to_owned());
    }
    if !has_course_primitive(m) {
        return Err("SVG contains no drawing shapes".to_owned());
    }
    let (loc_start, loc_end) =
        find_svg_open_tag(m).ok_or_else(|| "malformed <svg> tag".to_owned())?;
    let end = m
        .to_ascii_lowercase()
        .rfind("</svg>")
        .filter(|&pos| pos >= loc_end)
        .ok_or_else(|| "missing closing </svg> tag".to_owned())?;

    let root_slice = &m[loc_start..loc_end];
    let (min_x, min_y, w, h) = if let Some(vb) = attr_value(root_slice, "viewBox") {
        parse_view_box(vb)?
    } else {
        match (
            attr_value(root_slice, "width").and_then(num_prefix),
            attr_value(root_slice, "height").and_then(num_prefix),
        ) {
            (Some(w), Some(h)) if w > 0.0 && h > 0.0 => (0.0, 0.0, w, h),
            _ => (0.0, 0.0, 24.0, 24.0),
        }
    };
    if w <= 0.0 || h <= 0.0 {
        return Err("SVG has an empty viewBox".to_owned());
    }

    let mut root = root_slice.to_owned();
    for attr in ["width", "height", "viewBox", "class", "style"] {
        root = remove_attr(&root, attr);
    }
    root = replace_bw_color_attr(&replace_bw_color_attr(&root, "stroke"), "fill");
    if find_attr_spans(&root, "xmlns").is_empty() && root.len() >= 4 {
        root.replace_range(..4, r#"<svg xmlns="http://www.w3.org/2000/svg""#);
    }
    if root.len() >= 4 {
        root.replace_range(..4, r#"<svg viewBox="0 0 24 24""#);
    }

    let inner = replace_bw_color_attr(
        &replace_bw_color_attr(m[loc_end..end].trim(), "stroke"),
        "fill",
    );
    let mut out = String::with_capacity(root.len() + inner.len() + 64);
    out.push_str(&root);
    if min_x != 0.0
        || min_y != 0.0
        || (w - 24.0).abs() > f64::EPSILON
        || (h - 24.0).abs() > f64::EPSILON
    {
        let scale = 24.0 / w.max(h);
        let dx = (24.0 - w * scale) / 2.0 - min_x * scale;
        let dy = (24.0 - h * scale) / 2.0 - min_y * scale;
        out.push_str(&format!(
            r#"<g transform="translate({} {}) scale({})">{inner}</g>"#,
            format_num(dx),
            format_num(dy),
            format_num(scale)
        ));
    } else {
        out.push_str(&inner);
    }
    out.push_str("</svg>");

    if out.len() > MAX_COURSE_SVG_BYTES {
        return Err(format!(
            "SVG is too large ({} bytes, max {MAX_COURSE_SVG_BYTES})",
            out.len()
        ));
    }
    Ok(out)
}

/// Report whether `svg` is a safe, valid inline course icon SVG.
pub fn valid_course_svg(svg: &str) -> bool {
    if svg.is_empty() || svg.len() > MAX_COURSE_SVG_BYTES {
        return false;
    }
    let trimmed = svg.trim();
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("<svg")
        && lower.ends_with("</svg>")
        && !has_course_unsafe(trimmed)
        && has_course_primitive(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_course_svg_valid_and_fenced() {
        let raw = "Here is an icon:\n```svg\n<svg width=\"48\" height=\"48\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"#000000\" stroke-width=\"2\"><circle cx=\"12\" cy=\"12\" r=\"9\"/></svg>\n```\nEnjoy!";
        let got = sanitize_course_svg(raw).unwrap();
        assert!(got.contains(r#"viewBox="0 0 24 24""#));
        assert!(got.contains(r#"xmlns="http://www.w3.org/2000/svg""#));
        assert!(got.contains(r#"stroke="currentColor""#));
        assert!(!got.contains(" width=") && !got.contains(" height="));
        assert!(!got.contains("Here is an icon"));
        assert!(valid_course_svg(&got));

        let scaled = sanitize_course_svg(
            r#"<svg viewBox="0 0 48 48"><path d="M4 4h40v40H4z" fill="black"/></svg>"#,
        )
        .unwrap();
        assert!(scaled.contains("scale(0.5)") && scaled.contains(r#"fill="currentColor""#));
        assert!(valid_course_svg(&scaled));
    }

    #[test]
    fn sanitize_course_svg_rejects_unsafe_and_malformed() {
        for bad in [
            "no svg here",
            r#"<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="5"/>"#,
            r#"<svg viewBox="0 0 24 24"></svg>"#,
            r#"<svg viewBox="0 0 24 24"><script>alert(1)</script><circle cx="12" cy="12" r="5"/></svg>"#,
            r#"<svg viewBox="0 0 24 24"><foreignObject width="10" height="10"/><circle cx="12" cy="12" r="5"/></svg>"#,
            r#"<svg viewBox="0 0 24 24" onload="x()"><circle cx="12" cy="12" r="5"/></svg>"#,
            r#"<svg viewBox="0 0 24 24" onclick="x()"><circle cx="12" cy="12" r="5"/></svg>"#,
            r#"<svg viewBox="0 0 24 24"><a href="javascript:alert(1)"><circle cx="12" cy="12" r="5"/></a></svg>"#,
            r#"<svg viewBox="0 0 24 24"><a href="https://evil.example/x"><circle cx="12" cy="12" r="5"/></a></svg>"#,
            r#"<svg viewBox="0 0 24 24"><path xlink:href="https://evil.example/x" d="M0 0"/></svg>"#,
            r#"<svg viewBox="0 0 24 24"><path src="https://evil.example/x" d="M0 0"/></svg>"#,
            r#"<svg viewBox="0 0 24 24"><image href="https://evil.example/x.png"/></svg>"#,
            r##"<svg viewBox="0 0 24 24"><use href="#x"/><circle cx="12" cy="12" r="5"/></svg>"##,
            r#"<svg viewBox="0 0 24 24"><rect fill="url(https://evil.example/a)"/></svg>"#,
        ] {
            assert!(
                sanitize_course_svg(bad).is_err(),
                "expected rejection: {bad}"
            );
        }
        assert!(!valid_course_svg(
            r#"<svg viewBox="0 0 24 24"><script>x</script><circle cx="1" cy="1" r="1"/></svg>"#
        ));
    }
}
