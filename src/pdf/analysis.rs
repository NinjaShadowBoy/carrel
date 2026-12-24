//! Page text cleanup and the figure/scan verdict for each page.

use super::{BBox, Page};

/// Tells which PDF pages need a vision model, and why.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Verdict {
    pub n: i32,
    pub figure: bool,
    pub no_text: bool,
    pub reason: String,
}

impl Verdict {
    /// Reports whether the page should be sent to a vision model.
    pub fn needs_vision(&self) -> bool {
        self.figure || self.no_text
    }
}

pub(super) const MIN_FIGURE_AREA: f64 = 0.07;
pub(super) const EXTRA_PATHS: i32 = 25;
pub(super) const MIN_TEXT_LEN: usize = 40;

pub(super) fn box_key(b: BBox) -> String {
    let q = |x: f64| -> i64 { (x * 50.0 + 0.5).floor() as i64 };
    format!("{}:{}:{}:{}", q(b.l), q(b.b), q(b.r), q(b.t))
}

/// Normalize PDF text line endings, trailing whitespace, repeated blank lines,
/// and common Symbol-font Latin-1 arrows.
pub fn clean_text(input: &str) -> String {
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = Vec::new();
    let mut blank = 0usize;
    for raw in normalized.split('\n') {
        let trimmed_end = raw.trim_end();
        if trimmed_end.trim().is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
            out.push(String::new());
        } else {
            blank = 0;
            out.push(trimmed_end.to_owned());
        }
    }
    let joined = out.join("\n");
    joined
        .trim()
        .replace(" \u{00de} ", " \u{21d2} ")
        .replace(" \u{00db} ", " \u{21d4} ")
        .replace(" \u{00dc} ", " \u{21d0} ")
        .replace("\n\u{00de} ", "\n\u{21d2} ")
        .replace(" \u{00de}\n", " \u{21d2}\n")
}

/// Decides per page whether a vision model is needed, ignoring objects that
/// repeat across at least half the pages (slide template logos/backgrounds).
pub fn analyze(pages: &[Page]) -> Vec<Verdict> {
    use std::collections::{HashMap, HashSet};

    let mut template = HashSet::new();
    if pages.len() >= 4 {
        let mut count: HashMap<String, usize> = HashMap::new();
        for p in pages {
            let mut seen = HashSet::new();
            for b in &p.boxes {
                let k = box_key(*b);
                if seen.insert(k.clone()) {
                    *count.entry(k).or_insert(0) += 1;
                }
            }
        }
        for (k, n) in count {
            if n * 2 >= pages.len() {
                template.insert(k);
            }
        }
    }
    let mut paths: Vec<i32> = pages.iter().map(|p| p.paths).collect();
    paths.sort_unstable();
    let typical = paths.get(paths.len() / 2).copied().unwrap_or(0);
    // Poppler/Mutool text extraction has no vector boxes or path counts.
    let has_geometry = pages.iter().any(|p| !p.boxes.is_empty() || p.paths > 0);

    pages
        .iter()
        .map(|p| {
            let mut v = Verdict {
                n: p.n,
                ..Verdict::default()
            };
            let mut own = 0.0_f64;
            for b in &p.boxes {
                if !template.contains(&box_key(*b)) {
                    own += (b.r - b.l) * (b.t - b.b);
                }
            }
            let text_len = p.text.trim().len();
            if text_len < MIN_TEXT_LEN && (!has_geometry || own > 0.0 || p.paths > typical) {
                v.no_text = true;
                v.reason = "no text layer".to_owned();
            } else if own >= MIN_FIGURE_AREA {
                v.figure = true;
                v.reason = format!("image covers {:.0}% of the page", own.min(1.0) * 100.0);
            } else if p.paths >= typical + EXTRA_PATHS {
                v.figure = true;
                v.reason = format!("{} drawn shapes (typical page: {typical})", p.paths);
            }
            v
        })
        .collect()
}

pub(super) fn mask_digits(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_digits = false;
    for ch in line.trim().chars() {
        if ch.is_ascii_digit() {
            if !in_digits {
                out.push('#');
                in_digits = true;
            }
        } else {
            in_digits = false;
            out.push(ch);
        }
    }
    out
}

/// Removes running headers/footers/page numbers appearing (after masking
/// digit runs with `#`) on at least half of all pages. Documents under 4 pages
/// are left untouched.
pub fn strip_repeated(pages: &mut [Page]) {
    use std::collections::{HashMap, HashSet};

    if pages.len() < 4 {
        return;
    }
    let total = pages.len();
    let mut count: HashMap<String, usize> = HashMap::new();
    for p in &*pages {
        let mut seen = HashSet::new();
        for line in p.text.split('\n') {
            let key = mask_digits(line);
            if !key.is_empty() && seen.insert(key.clone()) {
                *count.entry(key).or_insert(0) += 1;
            }
        }
    }
    for p in pages.iter_mut() {
        let kept: Vec<&str> = p
            .text
            .split('\n')
            .filter(|line| {
                let key = mask_digits(line);
                key.is_empty() || count.get(&key).copied().unwrap_or(0) * 2 < total
            })
            .collect();
        p.text = clean_text(&kept.join("\n"));
    }
}

pub(super) fn template_boxes(pages: &[Page]) -> std::collections::HashSet<String> {
    use std::collections::{HashMap, HashSet};

    let mut template = HashSet::new();
    if pages.len() < 4 {
        return template;
    }
    let mut count: HashMap<String, usize> = HashMap::new();
    for page in pages {
        let mut seen = HashSet::new();
        for b in &page.boxes {
            let key = box_key(*b);
            if seen.insert(key.clone()) {
                *count.entry(key).or_insert(0) += 1;
            }
        }
    }
    for (key, n) in count {
        if n * 2 >= pages.len() {
            template.insert(key);
        }
    }
    template
}
