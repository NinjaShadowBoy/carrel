//! Tiny local text/encoding helpers (no new dependencies).

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let a = chunk[0];
        let b = chunk.get(1).copied().unwrap_or(0);
        let c = chunk.get(2).copied().unwrap_or(0);
        out.push(B64[(a >> 2) as usize] as char);
        out.push(B64[(((a & 0x03) << 4) | (b >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64[(((b & 0x0f) << 2) | (c >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64[(c & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Matches Go's `html.EscapeString`, including `&#34;` and `&#39;`.
pub fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '\'' => out.push_str("&#39;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&#34;"),
            _ => out.push(c),
        }
    }
    out
}

pub fn html_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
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
            "quot" | "#34" | "#x22" => Some('"'),
            "#39" | "#x27" => Some('\''),
            _ => entity
                .strip_prefix('#')
                .and_then(|n| {
                    n.parse::<u32>().ok().or_else(|| {
                        n.strip_prefix('x')
                            .and_then(|h| u32::from_str_radix(h, 16).ok())
                    })
                })
                .and_then(char::from_u32),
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

/// True when the text contains at least one non-empty `$...$` span.
pub fn has_math(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut open: Option<usize> = None;
    for (i, b) in bytes.iter().enumerate() {
        if *b != b'$' {
            continue;
        }
        if let Some(start) = open {
            if i > start + 1 {
                return true;
            }
            open = None;
        } else {
            open = Some(i);
        }
    }
    false
}

/// Strip `$` delimiters, leaving the math expression as readable plain text.
pub fn plain_math(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$'
            && let Some(rel) = text[i + 1..].find('$')
            && rel > 0
        {
            let end = i + 1 + rel;
            out.push_str(&text[i + 1..end]);
            i = end + 1;
            continue;
        }
        let c = text[i..].chars().next().unwrap_or('$');
        out.push(c);
        i += c.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_and_math_helpers() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert!(has_math("Prepare phase $T_1$"));
        assert!(!has_math("cost $$ nothing"));
        assert_eq!(plain_math("Prepare phase $T_1$"), "Prepare phase T_1");
        assert_eq!(html_escape("\"<&"), "&#34;&lt;&amp;");
    }
}
