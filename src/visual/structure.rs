//! Semantic structure diagram renderer (`engine: "structure"`):
//! `timeline`, `pyramid`, `stack`, and `strata` layouts.

use super::envelope::{Fig, Text, resolve_label, term_for};
use super::theme::{
    ColorBG, ColorInk, ColorInk2, ColorMuted, ColorRuleStrong, esc, math_attr, plain_math_fallback,
    semantic_attrs, svg_open, tone,
};
use super::{Options, VisualError};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct StructureSpec {
    layout: String,
    direction: String,
    items: Vec<StructureItem>,
    eras: Vec<StructureEra>,
    brackets: Vec<StructureBracket>,
    arrows: Vec<StructureArrow>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct StructureItem {
    id: String,
    date: String,
    pos: Option<f64>,
    #[allow(dead_code)]
    lane: String,
    label: Text,
    detail: Text,
    tone: String,
    term: String,
    width: Option<f64>,
    thickness: f64,
    pattern: String,
    age: String,
    boundary: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct StructureEra {
    id: String,
    from: serde_json::Value,
    to: serde_json::Value,
    label: Text,
    tone: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct StructureBracket {
    id: String,
    from: String,
    to: String,
    side: String,
    label: Text,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct StructureArrow {
    id: String,
    from: String,
    to: String,
    side: String,
    label: Text,
}

struct WrappedTextBlock<'a> {
    x: f64,
    first_y: f64,
    line_h: f64,
    font_size: f64,
    weight: &'a str,
    fill: &'a str,
    extra_attrs: &'a str,
    lines: &'a [String],
}

pub fn render_structure(
    _file_path: &Path,
    fig: &Fig,
    opts: &Options,
) -> Result<Vec<u8>, VisualError> {
    let mut spec: StructureSpec = serde_json::from_value(fig.spec.clone())
        .map_err(|e| VisualError::Invalid(format!("structure spec: {e}")))?;
    spec.layout = spec.layout.trim().to_ascii_lowercase();
    if spec.items.is_empty() {
        return Err(VisualError::Invalid(
            "structure spec: items must not be empty".to_owned(),
        ));
    }
    let lang = if opts.lang.is_empty() {
        "en"
    } else {
        opts.lang.as_str()
    };

    match spec.layout.as_str() {
        "timeline" => Ok(render_timeline(fig, &spec, lang)),
        "pyramid" => Ok(render_pyramid(fig, &spec, lang)),
        "stack" => Ok(render_stack(fig, &spec, lang)),
        "strata" => Ok(render_strata(fig, &spec, lang)),
        other => Err(VisualError::Invalid(format!(
            "structure spec: unknown layout {other:?} (expected timeline, pyramid, stack, or strata)"
        ))),
    }
}

fn structure_title_height(fig: &Fig, lang: &str) -> (String, f64) {
    if fig.title.is_empty() {
        return (String::new(), 0.0);
    }
    let title = fig.title.resolve(lang, "en");
    if title.trim().is_empty() {
        return (String::new(), 0.0);
    }
    (title, 36.0)
}

fn write_structure_title(b: &mut String, width: f64, title: &str) {
    if title.is_empty() {
        return;
    }
    let _ = writeln!(
        b,
        r#"<text x="{:.1}" y="28" text-anchor="middle" font-size="16" font-weight="600" fill="{ColorInk}"{}>{}</text>"#,
        width / 2.0,
        math_attr(title),
        esc(&plain_math_fallback(title))
    );
}

fn item_label_id(item: &StructureItem, idx: usize) -> String {
    if !item.id.is_empty() {
        item.id.clone()
    } else {
        format!("item-{idx}")
    }
}

fn resolve_item_text(
    fig: &Fig,
    item: &StructureItem,
    idx: usize,
    lang: &str,
) -> (String, String, String, String) {
    let id = item_label_id(item, idx);
    let label = resolve_label(fig, &id, &item.label, lang);
    let detail = if !item.detail.is_empty() {
        item.detail.resolve(lang, "en")
    } else {
        String::new()
    };
    let term = term_for(fig, &id, &item.term);
    (label, detail, id, term)
}

fn wrap_atlas_text(s: &str, max: usize, max_lines: usize) -> Vec<String> {
    let words: Vec<&str> = s.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let finish = |mut lines: Vec<String>| -> Vec<String> {
        if let Some(last) = lines.last_mut() {
            let mut chars: Vec<char> = last.chars().collect();
            if !chars.is_empty() {
                chars.pop();
                chars.push('…');
                *last = chars.into_iter().collect();
            }
        }
        lines
    };
    let mut lines = Vec::new();
    let mut cur = String::new();
    for mut word in words {
        while word.chars().count() > max {
            if !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
                if lines.len() >= max_lines {
                    return finish(lines);
                }
            }
            let head: String = word.chars().take(max).collect();
            let byte_len = head.len();
            lines.push(head);
            if lines.len() >= max_lines {
                return finish(lines);
            }
            word = &word[byte_len..];
        }
        if word.is_empty() {
            continue;
        }
        if cur.is_empty() {
            cur = word.to_owned();
        } else if cur.chars().count() + 1 + word.chars().count() <= max {
            cur.push(' ');
            cur.push_str(word);
        } else {
            lines.push(cur);
            if lines.len() >= max_lines {
                return finish(lines);
            }
            cur = word.to_owned();
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines.truncate(max_lines);
    lines
}

fn max_chars_for_width(avail_w: f64, font_size: f64) -> usize {
    let n = (avail_w / (font_size * 0.57)).floor() as usize;
    n.max(12)
}

fn write_wrapped_svg_text(b: &mut String, spec: WrappedTextBlock<'_>) {
    if spec.lines.is_empty() {
        return;
    }
    let w_attr = if spec.weight.is_empty() {
        String::new()
    } else {
        format!(r#" font-weight="{}""#, spec.weight)
    };
    let _ = write!(
        b,
        r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="{:.1}"{w_attr} fill="{}"{}>"#,
        spec.x, spec.first_y, spec.font_size, spec.fill, spec.extra_attrs
    );
    for (i, ln) in spec.lines.iter().enumerate() {
        if i == 0 {
            b.push_str(&esc(ln));
        } else {
            let _ = write!(
                b,
                r#"<tspan x="{:.1}" dy="{:.1}">{}</tspan>"#,
                spec.x,
                spec.line_h,
                esc(ln)
            );
        }
    }
    b.push_str("</text>\n");
}

fn parse_era_bound(
    raw: &serde_json::Value,
    items: &[StructureItem],
    positions: &[f64],
) -> Option<f64> {
    if let Some(v) = raw.as_f64()
        && v.is_finite()
    {
        return Some(v);
    }
    if let Some(raw_str) = raw.as_str() {
        let s = raw_str.trim();
        if let Ok(v) = s.parse::<f64>()
            && v.is_finite()
        {
            return Some(v);
        }
        for (i, it) in items.iter().enumerate() {
            if it.id == s || it.date == s {
                return Some(positions[i]);
            }
        }
    }
    None
}

fn render_timeline(fig: &Fig, spec: &StructureSpec, lang: &str) -> Vec<u8> {
    let n = spec.items.len();
    let (title, title_h) = structure_title_height(fig, lang);

    let has_pos = spec.items.iter().any(|it| it.pos.is_some());
    let pos: Vec<f64> = spec
        .items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            if has_pos {
                it.pos.unwrap_or(i as f64)
            } else {
                i as f64
            }
        })
        .collect();

    let mut min_pos = pos[0];
    let mut max_pos = pos[0];
    for &p in &pos[1..] {
        min_pos = min_pos.min(p);
        max_pos = max_pos.max(p);
    }
    for era in &spec.eras {
        if let Some(f) = parse_era_bound(&era.from, &spec.items, &pos) {
            min_pos = min_pos.min(f);
        }
        if let Some(t) = parse_era_bound(&era.to, &spec.items, &pos) {
            max_pos = max_pos.max(t);
        }
    }
    let mut span = max_pos - min_pos;
    if span <= 0.0 {
        span = 1.0;
    }

    let pad_x = 88.0;
    let min_slot_w = 136.0;
    let mut width = (760.0_f64)
        .max((n as f64) * min_slot_w + pad_x * 2.0)
        .min(1280.0);
    let axis_start = pad_x;
    let axis_end = width - pad_x;
    let axis_w = axis_end - axis_start;

    let map_x = |v: f64| -> f64 {
        if n == 1 && max_pos == min_pos {
            (axis_start + axis_end) / 2.0
        } else {
            axis_start + ((v - min_pos) / span) * axis_w
        }
    };

    let era_band_h = if spec.eras.is_empty() { 0.0 } else { 26.0 };
    let stem_h = 28.0;
    let card_w = ((axis_w / (n as f64).max(1.0)) * 1.55).clamp(126.0, 172.0);

    struct TlCard {
        idx: usize,
        cx: f64,
        card_x: f64,
        above: bool,
        label: String,
        detail: String,
        id: String,
        term: String,
        label_lines: Vec<String>,
        detail_lines: Vec<String>,
    }

    let mut cards = Vec::with_capacity(n);
    let mut max_card_h = 64.0_f64;
    let avail_w = card_w - 14.0;
    let label_max = max_chars_for_width(avail_w, 12.0);
    let detail_max = max_chars_for_width(avail_w, 10.0);

    for (i, it) in spec.items.iter().enumerate() {
        let (label, detail, id, term) = resolve_item_text(fig, it, i, lang);
        let label_lines = wrap_atlas_text(&plain_math_fallback(&label), label_max, 2);
        let detail_lines = wrap_atlas_text(&plain_math_fallback(&detail), detail_max, 2);
        let mut need = 18.0 + (label_lines.len() as f64) * 14.5;
        if !it.date.is_empty() {
            need += 16.0;
        }
        if !detail_lines.is_empty() {
            need += 3.0 + (detail_lines.len() as f64) * 12.5;
        }
        max_card_h = max_card_h.max(need);
        cards.push(TlCard {
            idx: i,
            cx: map_x(pos[i]),
            card_x: 0.0,
            above: i % 2 == 0,
            label,
            detail,
            id,
            term,
            label_lines,
            detail_lines,
        });
    }

    // Separate overlapping cards on the same side (above or below) in left-to-right order.
    for want_above in [true, false] {
        let mut side_idx: Vec<usize> = (0..n).filter(|&i| cards[i].above == want_above).collect();
        side_idx.sort_by(|&a, &b| cards[a].cx.total_cmp(&cards[b].cx));
        const MIN_GAP: f64 = 10.0;
        for (k, &ci) in side_idx.iter().enumerate() {
            let mut x = (cards[ci].cx - card_w / 2.0).max(10.0);
            if k > 0 {
                let prev_right = cards[side_idx[k - 1]].card_x + card_w + MIN_GAP;
                if x < prev_right {
                    x = prev_right;
                }
            }
            cards[ci].card_x = x;
        }
        if let Some(&last) = side_idx.last() {
            let mut over = cards[last].card_x + card_w - (width - 10.0);
            if over > 0.0 {
                for k in (0..side_idx.len()).rev() {
                    let ci = side_idx[k];
                    cards[ci].card_x -= over;
                    if k > 0 {
                        let prev_right = cards[side_idx[k - 1]].card_x + card_w + MIN_GAP;
                        if cards[ci].card_x < prev_right {
                            over = prev_right - cards[ci].card_x;
                            cards[ci].card_x = prev_right;
                        } else {
                            break;
                        }
                    }
                }
                let first = side_idx[0];
                if cards[first].card_x < 10.0 {
                    let shift = 10.0 - cards[first].card_x;
                    for &ci in &side_idx {
                        cards[ci].card_x += shift;
                    }
                }
            }
        }
    }

    for c in &cards {
        let right = c.card_x + card_w + 12.0;
        if right > width {
            width = right;
        }
    }

    let card_h = max_card_h;
    let axis_y = title_h + era_band_h + 24.0 + card_h + stem_h;
    let height = axis_y + stem_h + card_h + 30.0;

    let mut b = svg_open(width, height, "structure", true);
    b.push('\n');
    write_structure_title(&mut b, width, &title);

    // Shaded era bands.
    for (i, era) in spec.eras.iter().enumerate() {
        let Some(f) = parse_era_bound(&era.from, &spec.items, &pos) else {
            continue;
        };
        let Some(t) = parse_era_bound(&era.to, &spec.items, &pos) else {
            continue;
        };
        let (x1, x2) = {
            let a = map_x(f);
            let c = map_x(t);
            if c < a { (c, a) } else { (a, c) }
        };
        // Wide enough to read as a stage and to hold its own name, even when it
        // covers a single event.
        let name_w = era.label.resolve(lang, "en").chars().count() as f64 * 6.4 + 20.0;
        let band_w = (x2 - x1 + 40.0).max(name_w);
        let x1 = ((x1 + x2 - band_w) / 2.0).max(4.0);
        let cat_name = format!("cat-{}", (i % 6) + 1);
        let tone_name = if era.tone.is_empty() {
            cat_name.as_str()
        } else {
            &era.tone
        };
        let st = tone(tone_name);
        let era_top = title_h + 8.0;
        let era_h = height - era_top - 16.0;
        let era_id = if era.id.is_empty() {
            format!("era-{i}")
        } else {
            era.id.clone()
        };
        let _ = writeln!(b, "<g{}>", semantic_attrs("", &era_id, "", ""));
        let _ = writeln!(
            b,
            r#"  <rect x="{x1:.1}" y="{era_top:.1}" width="{band_w:.1}" height="{era_h:.1}" rx="6" fill="{}" stroke="{}" stroke-opacity="0.35" stroke-width="1" fill-opacity="0.55"/>"#,
            st.fill, st.stroke
        );
        if !era.label.is_empty() {
            let lbl = era.label.resolve(lang, "en");
            let _ = writeln!(
                b,
                r#"  <text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="11" font-weight="600" fill="{}"{}>{}</text>"#,
                x1 + band_w / 2.0,
                era_top + 16.0,
                st.stroke,
                semantic_attrs(&era_id, "", "", &lbl),
                esc(&plain_math_fallback(&lbl))
            );
        }
        b.push_str("</g>\n");
    }

    // Main horizontal axis line + end arrowhead.
    let _ = writeln!(
        b,
        r#"<line x1="{:.1}" y1="{axis_y:.1}" x2="{:.1}" y2="{axis_y:.1}" stroke="{ColorRuleStrong}" stroke-width="2.5" stroke-linecap="round"/>"#,
        axis_start - 24.0,
        axis_end + 24.0
    );
    let _ = writeln!(
        b,
        r#"<polygon points="{:.1},{axis_y:.1} {:.1},{:.1} {:.1},{:.1}" fill="{ColorRuleStrong}"/>"#,
        axis_end + 30.0,
        axis_end + 21.0,
        axis_y - 5.0,
        axis_end + 21.0,
        axis_y + 5.0
    );

    for c in &cards {
        let it = &spec.items[c.idx];
        let cat_name = format!("cat-{}", (c.idx % 6) + 1);
        let tone_name = if it.tone.is_empty() {
            cat_name.as_str()
        } else {
            &it.tone
        };
        let st = tone(tone_name);

        let (card_y, stem_y1, stem_y2) = if c.above {
            let cy = axis_y - stem_h - card_h;
            (cy, axis_y - 6.0, cy + card_h)
        } else {
            let cy = axis_y + stem_h;
            (cy, axis_y + 6.0, cy)
        };
        let text_center_x = c.card_x + card_w / 2.0;

        let _ = writeln!(b, "<g{}>", semantic_attrs("", &c.id, &c.term, ""));
        let _ = writeln!(
            b,
            r#"  <line x1="{:.1}" y1="{stem_y1:.1}" x2="{text_center_x:.1}" y2="{stem_y2:.1}" stroke="{}" stroke-width="1.5"/>"#,
            c.cx, st.stroke
        );
        let _ = writeln!(
            b,
            r#"  <circle cx="{:.1}" cy="{axis_y:.1}" r="5.5" fill="{ColorBG}" stroke="{}" stroke-width="2"/>"#,
            c.cx, st.stroke
        );
        let _ = writeln!(
            b,
            r#"  <rect x="{:.1}" y="{card_y:.1}" width="{card_w:.1}" height="{card_h:.1}" rx="6" fill="{}" stroke="{}" stroke-width="1.5"/>"#,
            c.card_x, st.fill, st.stroke
        );

        let mut cur_y = card_y + 16.0;
        if !it.date.is_empty() {
            let _ = writeln!(
                b,
                r#"  <text x="{text_center_x:.1}" y="{cur_y:.1}" text-anchor="middle" font-size="10.5" font-weight="700" fill="{}">{}</text>"#,
                st.stroke,
                esc(&it.date)
            );
            cur_y += 15.0;
        } else {
            cur_y += 5.0;
        }
        let label_attrs = semantic_attrs(&c.id, "", &c.term, &c.label);
        write_wrapped_svg_text(
            &mut b,
            WrappedTextBlock {
                x: text_center_x,
                first_y: cur_y,
                line_h: 14.5,
                font_size: 12.0,
                weight: "600",
                fill: &st.text,
                extra_attrs: &label_attrs,
                lines: &c.label_lines,
            },
        );
        if !c.detail_lines.is_empty() {
            let detail_y = cur_y + ((c.label_lines.len().saturating_sub(1)) as f64) * 14.5 + 14.5;
            let detail_attrs = math_attr(&c.detail);
            write_wrapped_svg_text(
                &mut b,
                WrappedTextBlock {
                    x: text_center_x,
                    first_y: detail_y,
                    line_h: 12.5,
                    font_size: 10.0,
                    weight: "",
                    fill: ColorMuted,
                    extra_attrs: &detail_attrs,
                    lines: &c.detail_lines,
                },
            );
        }
        b.push_str("</g>\n");
    }

    b.push_str("</svg>\n");
    b.into_bytes()
}

fn render_pyramid(fig: &Fig, spec: &StructureSpec, lang: &str) -> Vec<u8> {
    let n = spec.items.len();
    let (title, title_h) = structure_title_height(fig, lang);
    let dir = spec.direction.trim().to_ascii_lowercase();
    let dir = if dir.is_empty() {
        "top-down"
    } else {
        dir.as_str()
    };

    let mut has_left_bracket = false;
    let mut has_right_bracket = false;
    for br in &spec.brackets {
        if br.side.trim().eq_ignore_ascii_case("left") {
            has_left_bracket = true;
        } else {
            has_right_bracket = true;
        }
    }

    let left_margin = if has_left_bracket { 190.0 } else { 36.0 };
    let right_margin = if has_right_bracket { 190.0 } else { 36.0 };
    let pyr_max_w = 480.0;
    let pyr_min_w = 160.0;
    let width = left_margin + pyr_max_w + right_margin;
    let gap = 6.0;
    let top_y = title_h + 18.0;

    struct PyrRow<'a> {
        item: &'a StructureItem,
        idx: usize,
        label: String,
        detail: String,
        id: String,
        term: String,
        label_lines: Vec<String>,
        detail_lines: Vec<String>,
        tier_h: f64,
        y0: f64,
        y1: f64,
    }

    let mut rows = Vec::with_capacity(n);
    let mut rows_by_level = vec![0usize; n];
    for (i, it) in spec.items.iter().enumerate() {
        let level = if dir == "bottom-up" { n - 1 - i } else { i };
        let t_mid = ((level as f64) + 0.5) / (n as f64);
        let w_mid = pyr_min_w + (pyr_max_w - pyr_min_w) * t_mid;
        let avail_w = (w_mid - 26.0).max(110.0);
        let (label, detail, id, term) = resolve_item_text(fig, it, i, lang);
        let label_lines = wrap_atlas_text(
            &plain_math_fallback(&label),
            max_chars_for_width(avail_w, 13.0),
            3,
        );
        let detail_lines = wrap_atlas_text(
            &plain_math_fallback(&detail),
            max_chars_for_width(avail_w, 10.5),
            3,
        );
        let mut need = 18.0 + (label_lines.len() as f64) * 16.0;
        if !detail_lines.is_empty() {
            need += 4.0 + (detail_lines.len() as f64) * 13.5;
        }
        let h = 56.0_f64.max(need);
        rows.push(PyrRow {
            item: it,
            idx: i,
            label,
            detail,
            id,
            term,
            label_lines,
            detail_lines,
            tier_h: h,
            y0: 0.0,
            y1: 0.0,
        });
        rows_by_level[level] = i;
    }

    let mut cur_y = top_y;
    for &ri in &rows_by_level {
        rows[ri].y0 = cur_y;
        rows[ri].y1 = cur_y + rows[ri].tier_h;
        cur_y = rows[ri].y1 + gap;
    }
    let total_pyr_h = cur_y - gap - top_y;
    let height = top_y + total_pyr_h + 24.0;
    let center_x = left_margin + pyr_max_w / 2.0;

    #[derive(Clone, Copy)]
    struct TierBounds {
        top_y: f64,
        bot_y: f64,
    }
    let mut bounds_by_id: HashMap<String, TierBounds> = HashMap::new();

    let mut b = svg_open(width, height, "structure", true);
    b.push('\n');
    write_structure_title(&mut b, width, &title);

    for r in &rows {
        let t0 = (r.y0 - top_y) / total_pyr_h;
        let t1 = (r.y1 - top_y) / total_pyr_h;
        let w0 = pyr_min_w + (pyr_max_w - pyr_min_w) * t0;
        let w1 = pyr_min_w + (pyr_max_w - pyr_min_w) * t1;

        let (x0_l, x0_r) = (center_x - w0 / 2.0, center_x + w0 / 2.0);
        let (x1_l, x1_r) = (center_x - w1 / 2.0, center_x + w1 / 2.0);

        let cat_name = format!("cat-{}", (r.idx % 6) + 1);
        let tone_name = if r.item.tone.is_empty() {
            cat_name.as_str()
        } else {
            &r.item.tone
        };
        let st = tone(tone_name);

        bounds_by_id.insert(
            r.id.clone(),
            TierBounds {
                top_y: r.y0,
                bot_y: r.y1,
            },
        );

        let _ = writeln!(b, "<g{}>", semantic_attrs("", &r.id, &r.term, ""));
        let _ = writeln!(
            b,
            r#"  <polygon points="{x0_l:.1},{:.1} {x0_r:.1},{:.1} {x1_r:.1},{:.1} {x1_l:.1},{:.1}" fill="{}" stroke="{}" stroke-width="1.5" stroke-linejoin="round"/>"#,
            r.y0, r.y0, r.y1, r.y1, st.fill, st.stroke
        );

        let mut content_h = (r.label_lines.len() as f64) * 16.0;
        if !r.detail_lines.is_empty() {
            content_h += 4.0 + (r.detail_lines.len() as f64) * 13.5;
        }
        let start_y = r.y0 + (r.tier_h - content_h) / 2.0 + 12.0;
        let label_attrs = semantic_attrs(&r.id, "", &r.term, &r.label);
        write_wrapped_svg_text(
            &mut b,
            WrappedTextBlock {
                x: center_x,
                first_y: start_y,
                line_h: 16.0,
                font_size: 13.0,
                weight: "600",
                fill: &st.text,
                extra_attrs: &label_attrs,
                lines: &r.label_lines,
            },
        );
        if !r.detail_lines.is_empty() {
            let detail_y = start_y + ((r.label_lines.len().saturating_sub(1)) as f64) * 16.0 + 16.0;
            let detail_attrs = math_attr(&r.detail);
            write_wrapped_svg_text(
                &mut b,
                WrappedTextBlock {
                    x: center_x,
                    first_y: detail_y,
                    line_h: 13.5,
                    font_size: 10.5,
                    weight: "",
                    fill: ColorMuted,
                    extra_attrs: &detail_attrs,
                    lines: &r.detail_lines,
                },
            );
        }
        b.push_str("</g>\n");
    }

    // Side brackets.
    for (i, br) in spec.brackets.iter().enumerate() {
        let Some(&b_from) = bounds_by_id.get(&br.from) else {
            continue;
        };
        let Some(&b_to) = bounds_by_id.get(&br.to) else {
            continue;
        };
        let y_top = b_from.top_y.min(b_to.top_y) + 4.0;
        let y_bot = b_from.bot_y.max(b_to.bot_y) - 4.0;
        let y_mid = (y_top + y_bot) / 2.0;
        let side = br.side.trim().to_ascii_lowercase();
        let side = if side.is_empty() {
            "right"
        } else {
            side.as_str()
        };
        let br_id = if br.id.is_empty() {
            format!("bracket-{i}")
        } else {
            br.id.clone()
        };
        let lbl = resolve_label(fig, &br_id, &br.label, lang);

        if side == "left" {
            let bx = left_margin - 14.0;
            let _ = writeln!(
                b,
                r#"<path d="M {:.1} {y_top:.1} L {bx:.1} {y_top:.1} L {bx:.1} {y_bot:.1} L {:.1} {y_bot:.1}" fill="none" stroke="{ColorInk2}" stroke-width="1.5"/>"#,
                bx + 10.0,
                bx + 10.0
            );
            if !lbl.is_empty() && lbl != br_id {
                let _ = writeln!(
                    b,
                    r#"<text x="{:.1}" y="{:.1}" text-anchor="end" font-size="11.5" font-weight="500" fill="{ColorInk2}"{}>{}</text>"#,
                    bx - 8.0,
                    y_mid + 4.0,
                    semantic_attrs(&br_id, "", "", &lbl),
                    esc(&plain_math_fallback(&lbl))
                );
            }
        } else {
            let bx = left_margin + pyr_max_w + 14.0;
            let _ = writeln!(
                b,
                r#"<path d="M {:.1} {y_top:.1} L {bx:.1} {y_top:.1} L {bx:.1} {y_bot:.1} L {:.1} {y_bot:.1}" fill="none" stroke="{ColorInk2}" stroke-width="1.5"/>"#,
                bx - 10.0,
                bx - 10.0
            );
            if !lbl.is_empty() && lbl != br_id {
                let _ = writeln!(
                    b,
                    r#"<text x="{:.1}" y="{:.1}" text-anchor="start" font-size="11.5" font-weight="500" fill="{ColorInk2}"{}>{}</text>"#,
                    bx + 8.0,
                    y_mid + 4.0,
                    semantic_attrs(&br_id, "", "", &lbl),
                    esc(&plain_math_fallback(&lbl))
                );
            }
        }
    }

    b.push_str("</svg>\n");
    b.into_bytes()
}

fn render_stack(fig: &Fig, spec: &StructureSpec, lang: &str) -> Vec<u8> {
    let n = spec.items.len();
    let (title, title_h) = structure_title_height(fig, lang);

    let mut has_left_arrow = false;
    let mut has_right_arrow = false;
    for ar in &spec.arrows {
        if ar.side.trim().eq_ignore_ascii_case("left") {
            has_left_arrow = true;
        } else {
            has_right_arrow = true;
        }
    }

    let left_margin = if has_left_arrow { 148.0 } else { 36.0 };
    let right_margin = if has_right_arrow { 148.0 } else { 36.0 };
    let stack_w = 480.0;
    let width = left_margin + stack_w + right_margin;
    let gap = 8.0;
    let top_y = title_h + 18.0;

    struct StackRow<'a> {
        item: &'a StructureItem,
        idx: usize,
        box_w: f64,
        layer_h: f64,
        y: f64,
        label: String,
        detail: String,
        id: String,
        term: String,
        label_lines: Vec<String>,
        detail_lines: Vec<String>,
    }

    let mut rows = Vec::with_capacity(n);
    let mut cur_y = top_y;
    for (i, it) in spec.items.iter().enumerate() {
        let mut w_frac = 1.0;
        if let Some(w) = it.width
            && w > 0.0
        {
            w_frac = w;
            if w_frac > 1.0 {
                w_frac /= 100.0;
            }
            w_frac = w_frac.clamp(0.35, 1.0);
        }
        let (label, detail, id, term) = resolve_item_text(fig, it, i, lang);
        let mut box_w = stack_w * w_frac;
        if (label.chars().count() > 26 || detail.chars().count() > 32) && box_w < 250.0 {
            box_w = stack_w.min(250.0);
        }
        let avail_w = (box_w - 22.0).max(130.0);
        let label_lines = wrap_atlas_text(
            &plain_math_fallback(&label),
            max_chars_for_width(avail_w, 12.5),
            3,
        );
        let detail_lines = wrap_atlas_text(
            &plain_math_fallback(&detail),
            max_chars_for_width(avail_w, 10.5),
            3,
        );
        let mut need = 18.0 + (label_lines.len() as f64) * 15.5;
        if !detail_lines.is_empty() {
            need += 4.0 + (detail_lines.len() as f64) * 13.5;
        }
        let layer_h = 52.0_f64.max(need);

        rows.push(StackRow {
            item: it,
            idx: i,
            box_w,
            layer_h,
            y: cur_y,
            label,
            detail,
            id,
            term,
            label_lines,
            detail_lines,
        });
        cur_y += layer_h + gap;
    }
    let height = cur_y - gap + 24.0;
    let center_x = left_margin + stack_w / 2.0;
    let mut mid_y_by_id: HashMap<String, f64> = HashMap::new();

    let mut b = svg_open(width, height, "structure", true);
    b.push('\n');
    if !spec.arrows.is_empty() {
        let _ = writeln!(
            b,
            r#"<defs><marker id="stack-arrow" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse"><path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="{ColorInk2}"/></marker></defs>"#
        );
    }
    write_structure_title(&mut b, width, &title);

    for r in &rows {
        let box_x = center_x - r.box_w / 2.0;
        let cat_name = format!("cat-{}", (r.idx % 6) + 1);
        let tone_name = if r.item.tone.is_empty() {
            cat_name.as_str()
        } else {
            &r.item.tone
        };
        let st = tone(tone_name);
        mid_y_by_id.insert(r.id.clone(), r.y + r.layer_h / 2.0);

        let _ = writeln!(b, "<g{}>", semantic_attrs("", &r.id, &r.term, ""));
        let _ = writeln!(
            b,
            r#"  <rect x="{box_x:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="6" fill="{}" stroke="{}" stroke-width="1.5"/>"#,
            r.y, r.box_w, r.layer_h, st.fill, st.stroke
        );
        let mut content_h = (r.label_lines.len() as f64) * 15.5;
        if !r.detail_lines.is_empty() {
            content_h += 4.0 + (r.detail_lines.len() as f64) * 13.5;
        }
        let start_y = r.y + (r.layer_h - content_h) / 2.0 + 12.0;
        let label_attrs = semantic_attrs(&r.id, "", &r.term, &r.label);
        write_wrapped_svg_text(
            &mut b,
            WrappedTextBlock {
                x: center_x,
                first_y: start_y,
                line_h: 15.5,
                font_size: 12.5,
                weight: "600",
                fill: &st.text,
                extra_attrs: &label_attrs,
                lines: &r.label_lines,
            },
        );
        if !r.detail_lines.is_empty() {
            let detail_y = start_y + ((r.label_lines.len().saturating_sub(1)) as f64) * 15.5 + 15.5;
            let detail_attrs = math_attr(&r.detail);
            write_wrapped_svg_text(
                &mut b,
                WrappedTextBlock {
                    x: center_x,
                    first_y: detail_y,
                    line_h: 13.5,
                    font_size: 10.5,
                    weight: "",
                    fill: ColorMuted,
                    extra_attrs: &detail_attrs,
                    lines: &r.detail_lines,
                },
            );
        }
        b.push_str("</g>\n");
    }

    // Side arrows between layers.
    for (i, ar) in spec.arrows.iter().enumerate() {
        let Some(&y1) = mid_y_by_id.get(&ar.from) else {
            continue;
        };
        let Some(&y2) = mid_y_by_id.get(&ar.to) else {
            continue;
        };
        let side = ar.side.trim().to_ascii_lowercase();
        let side = if side.is_empty() {
            "right"
        } else {
            side.as_str()
        };
        let ar_id = if ar.id.is_empty() {
            format!("arrow-{i}")
        } else {
            ar.id.clone()
        };
        let lbl = resolve_label(fig, &ar_id, &ar.label, lang);
        let y_mid = (y1 + y2) / 2.0;

        if side == "left" {
            let ax = left_margin - 18.0;
            let _ = writeln!(
                b,
                r#"<line x1="{ax:.1}" y1="{y1:.1}" x2="{ax:.1}" y2="{y2:.1}" stroke="{ColorInk2}" stroke-width="1.5" marker-end="url(#stack-arrow)"/>"#
            );
            if !lbl.is_empty() && lbl != ar_id {
                let _ = writeln!(
                    b,
                    r#"<text x="{:.1}" y="{:.1}" text-anchor="end" font-size="11" font-weight="500" fill="{ColorInk2}"{}>{}</text>"#,
                    ax - 8.0,
                    y_mid + 4.0,
                    semantic_attrs(&ar_id, "", "", &lbl),
                    esc(&plain_math_fallback(&lbl))
                );
            }
        } else {
            let ax = left_margin + stack_w + 18.0;
            let _ = writeln!(
                b,
                r#"<line x1="{ax:.1}" y1="{y1:.1}" x2="{ax:.1}" y2="{y2:.1}" stroke="{ColorInk2}" stroke-width="1.5" marker-end="url(#stack-arrow)"/>"#
            );
            if !lbl.is_empty() && lbl != ar_id {
                let _ = writeln!(
                    b,
                    r#"<text x="{:.1}" y="{:.1}" text-anchor="start" font-size="11" font-weight="500" fill="{ColorInk2}"{}>{}</text>"#,
                    ax + 8.0,
                    y_mid + 4.0,
                    semantic_attrs(&ar_id, "", "", &lbl),
                    esc(&plain_math_fallback(&lbl))
                );
            }
        }
    }

    b.push_str("</svg>\n");
    b.into_bytes()
}

fn lithology_pattern_def(name: &str) -> Option<String> {
    let ink = ColorInk;
    let muted = ColorMuted;
    match name.trim().to_ascii_lowercase().as_str() {
        "sandstone" => Some(format!(
            r#"<pattern id="pat-sandstone" width="12" height="12" patternUnits="userSpaceOnUse"><circle cx="3" cy="3" r="1" fill="{muted}" opacity="0.55"/><circle cx="9" cy="5" r="0.9" fill="{muted}" opacity="0.55"/><circle cx="5" cy="9" r="1" fill="{muted}" opacity="0.55"/><circle cx="11" cy="10" r="0.8" fill="{muted}" opacity="0.45"/></pattern>"#
        )),
        "limestone" => Some(format!(
            r#"<pattern id="pat-limestone" width="24" height="14" patternUnits="userSpaceOnUse"><path d="M0 7 H24 M0 14 H24 M12 0 V7 M0 7 V14 M24 7 V14" fill="none" stroke="{muted}" stroke-width="0.9" opacity="0.5"/></pattern>"#
        )),
        "shale" => Some(format!(
            r#"<pattern id="pat-shale" width="20" height="10" patternUnits="userSpaceOnUse"><path d="M2 3 H10 M12 8 H19" fill="none" stroke="{muted}" stroke-width="1" opacity="0.55"/></pattern>"#
        )),
        "granite" => Some(format!(
            r#"<pattern id="pat-granite" width="16" height="16" patternUnits="userSpaceOnUse"><path d="M3 5 H7 M5 3 V7 M11 12 H15 M13 10 V14" fill="none" stroke="{ink}" stroke-width="1" opacity="0.55"/></pattern>"#
        )),
        "basalt" => Some(format!(
            r#"<pattern id="pat-basalt" width="14" height="14" patternUnits="userSpaceOnUse"><path d="M2 3 L5 9 L8 3 M9 11 L12 6" fill="none" stroke="{ink}" stroke-width="1" opacity="0.55"/></pattern>"#
        )),
        "conglomerate" => Some(format!(
            r#"<pattern id="pat-conglomerate" width="20" height="16" patternUnits="userSpaceOnUse"><ellipse cx="6" cy="5" rx="3.2" ry="2.2" fill="none" stroke="{muted}" stroke-width="1" opacity="0.55"/><ellipse cx="15" cy="11" rx="2.8" ry="2" fill="none" stroke="{muted}" stroke-width="1" opacity="0.55"/><circle cx="14" cy="4" r="1" fill="{muted}" opacity="0.5"/></pattern>"#
        )),
        "alluvium" => Some(format!(
            r#"<pattern id="pat-alluvium" width="18" height="12" patternUnits="userSpaceOnUse"><circle cx="4" cy="4" r="1.2" fill="{muted}" opacity="0.5"/><circle cx="13" cy="9" r="1.4" fill="none" stroke="{muted}" stroke-width="0.9" opacity="0.5"/><path d="M9 3 H14" stroke="{muted}" stroke-width="0.8" opacity="0.45"/></pattern>"#
        )),
        "clay" => Some(format!(
            r#"<pattern id="pat-clay" width="16" height="10" patternUnits="userSpaceOnUse"><path d="M1 3 H6 M9 3 H14 M4 8 H11" fill="none" stroke="{muted}" stroke-width="0.9" opacity="0.5"/></pattern>"#
        )),
        "coal" => Some(format!(
            r#"<pattern id="pat-coal" width="10" height="10" patternUnits="userSpaceOnUse"><path d="M0 10 L10 0 M-2 2 L2 -2 M8 12 L12 8" stroke="{ink}" stroke-width="1.4" opacity="0.5"/></pattern>"#
        )),
        "metamorphic" => Some(format!(
            r#"<pattern id="pat-metamorphic" width="20" height="12" patternUnits="userSpaceOnUse"><path d="M0 4 Q5 1 10 4 T20 4 M0 10 Q5 7 10 10 T20 10" fill="none" stroke="{ink}" stroke-width="1" opacity="0.55"/></pattern>"#
        )),
        _ => None,
    }
}

fn wavy_line_path(x1: f64, x2: f64, y: f64) -> String {
    let mut b = String::new();
    let step = 14.0;
    let amp = 3.0;
    let _ = write!(b, "M {x1:.1} {y:.1}");
    let mut dir = -1.0;
    let mut x = x1;
    while x < x2 {
        let nx = (x + step).min(x2);
        let mx = (x + nx) / 2.0;
        let _ = write!(b, " Q {mx:.1} {:.1} {nx:.1} {y:.1}", y + dir * amp);
        dir = -dir;
        x += step;
    }
    b
}

fn render_strata(fig: &Fig, spec: &StructureSpec, lang: &str) -> Vec<u8> {
    let (title, title_h) = structure_title_height(fig, lang);

    let mut has_age = false;
    let mut used_patterns: HashSet<String> = HashSet::new();
    let mut total_weight = 0.0;
    let mut weights = Vec::with_capacity(spec.items.len());
    for it in &spec.items {
        if !it.age.is_empty() {
            has_age = true;
        }
        let pat = it.pattern.trim().to_ascii_lowercase();
        if !pat.is_empty() && lithology_pattern_def(&pat).is_some() {
            used_patterns.insert(pat);
        }
        let w = if it.thickness <= 0.0 {
            1.0
        } else {
            it.thickness
        };
        weights.push(w);
        total_weight += w;
    }

    let age_col_w = if has_age { 116.0 } else { 24.0 };
    let col_w = 240.0;
    let desc_w = 300.0;
    let width = age_col_w + col_w + desc_w + 32.0;

    let base_h = (260.0_f64).max((spec.items.len() as f64) * 54.0).min(540.0);
    let top_y = title_h + 18.0;

    struct StrataRow<'a> {
        item: &'a StructureItem,
        h: f64,
        label: String,
        detail: String,
        id: String,
        term: String,
        label_lines: Vec<String>,
        detail_lines: Vec<String>,
    }

    let desc_max_label = max_chars_for_width(desc_w - 24.0, 12.5);
    let desc_max_detail = max_chars_for_width(desc_w - 24.0, 10.5);
    let mut rows = Vec::with_capacity(spec.items.len());
    let mut total_h = 0.0;
    for (i, it) in spec.items.iter().enumerate() {
        let mut h = ((weights[i] / total_weight) * base_h).max(34.0);
        let (label, detail, id, term) = resolve_item_text(fig, it, i, lang);
        let label_lines = wrap_atlas_text(&plain_math_fallback(&label), desc_max_label, 2);
        let detail_lines = wrap_atlas_text(&plain_math_fallback(&detail), desc_max_detail, 2);
        let mut need = 14.0 + (label_lines.len() as f64) * 15.5;
        if !detail_lines.is_empty() {
            need += 3.0 + (detail_lines.len() as f64) * 13.5;
        }
        h = h.max(need);
        rows.push(StrataRow {
            item: it,
            h,
            label,
            detail,
            id,
            term,
            label_lines,
            detail_lines,
        });
        total_h += h;
    }
    let height = top_y + total_h + 24.0;
    let col_x = age_col_w;

    let mut b = svg_open(width, height, "structure", true);
    b.push('\n');

    if !used_patterns.is_empty() {
        b.push_str("<defs>\n");
        for pat_name in [
            "sandstone",
            "limestone",
            "shale",
            "granite",
            "basalt",
            "conglomerate",
            "alluvium",
            "clay",
            "coal",
            "metamorphic",
        ] {
            if used_patterns.contains(pat_name)
                && let Some(def) = lithology_pattern_def(pat_name)
            {
                let _ = writeln!(b, "  {def}");
            }
        }
        b.push_str("</defs>\n");
    }

    write_structure_title(&mut b, width, &title);

    let mut cur_y = top_y;
    for (i, r) in rows.iter().enumerate() {
        let it = r.item;
        let h = r.h;
        let cat_name = format!("cat-{}", (i % 6) + 1);
        let tone_name = if it.tone.is_empty() {
            cat_name.as_str()
        } else {
            &it.tone
        };
        let st = tone(tone_name);
        let pat = it.pattern.trim().to_ascii_lowercase();
        let has_pat = lithology_pattern_def(&pat).is_some();

        let _ = writeln!(b, "<g{}>", semantic_attrs("", &r.id, &r.term, ""));
        let _ = writeln!(
            b,
            r#"  <rect x="{col_x:.1}" y="{cur_y:.1}" width="{col_w:.1}" height="{h:.1}" fill="{}" stroke="{ColorRuleStrong}" stroke-width="1"/>"#,
            st.fill
        );
        if has_pat {
            let _ = writeln!(
                b,
                r#"  <rect x="{col_x:.1}" y="{cur_y:.1}" width="{col_w:.1}" height="{h:.1}" fill="url(#pat-{pat})"/>"#
            );
        }
        if !it.age.is_empty() {
            let _ = writeln!(
                b,
                r#"  <text x="{:.1}" y="{:.1}" text-anchor="end" font-size="11" font-weight="500" fill="{ColorMuted}">{}</text>"#,
                col_x - 12.0,
                cur_y + h / 2.0 + 4.0,
                esc(&it.age)
            );
        }

        let mid_y = cur_y + h / 2.0;
        let _ = writeln!(
            b,
            r#"  <line x1="{:.1}" y1="{mid_y:.1}" x2="{:.1}" y2="{mid_y:.1}" stroke="{ColorRuleStrong}" stroke-width="1"/>"#,
            col_x + col_w,
            col_x + col_w + 14.0
        );
        let mut content_h = (r.label_lines.len() as f64) * 15.5;
        if !r.detail_lines.is_empty() {
            content_h += 3.0 + (r.detail_lines.len() as f64) * 13.5;
        }
        let tx = col_x + col_w + 20.0;
        let lbl_y = cur_y + (h - content_h) / 2.0 + 12.0;
        let _ = write!(
            b,
            r#"  <text x="{tx:.1}" y="{lbl_y:.1}" text-anchor="start" font-size="12.5" font-weight="600" fill="{ColorInk}"{}>"#,
            semantic_attrs(&r.id, "", &r.term, &r.label)
        );
        for (li, ln) in r.label_lines.iter().enumerate() {
            if li == 0 {
                b.push_str(&esc(ln));
            } else {
                let _ = write!(b, r#"<tspan x="{tx:.1}" dy="15.5">{}</tspan>"#, esc(ln));
            }
        }
        b.push_str("</text>\n");
        if !r.detail_lines.is_empty() {
            let det_y = lbl_y + ((r.label_lines.len().saturating_sub(1)) as f64) * 15.5 + 15.0;
            let _ = write!(
                b,
                r#"  <text x="{tx:.1}" y="{det_y:.1}" text-anchor="start" font-size="10.5" fill="{ColorMuted}"{}>"#,
                math_attr(&r.detail)
            );
            for (li, ln) in r.detail_lines.iter().enumerate() {
                if li == 0 {
                    b.push_str(&esc(ln));
                } else {
                    let _ = write!(b, r#"<tspan x="{tx:.1}" dy="13.5">{}</tspan>"#, esc(ln));
                }
            }
            b.push_str("</text>\n");
        }
        b.push_str("</g>\n");

        if i + 1 < rows.len() {
            let by = cur_y + h;
            match it.boundary.trim().to_ascii_lowercase().as_str() {
                "wavy" => {
                    let _ = writeln!(
                        b,
                        r#"<path d="{}" fill="none" stroke="{ColorInk}" stroke-width="1.8"/>"#,
                        wavy_line_path(col_x, col_x + col_w, by)
                    );
                }
                "dashed" => {
                    let _ = writeln!(
                        b,
                        r#"<line x1="{col_x:.1}" y1="{by:.1}" x2="{:.1}" y2="{by:.1}" stroke="{ColorInk2}" stroke-width="1.5" stroke-dasharray="5,4"/>"#,
                        col_x + col_w
                    );
                }
                _ => {
                    let _ = writeln!(
                        b,
                        r#"<line x1="{col_x:.1}" y1="{by:.1}" x2="{:.1}" y2="{by:.1}" stroke="{ColorInk2}" stroke-width="1.2"/>"#,
                        col_x + col_w
                    );
                }
            }
        }

        cur_y += h;
    }

    let _ = writeln!(
        b,
        r#"<rect x="{col_x:.1}" y="{top_y:.1}" width="{col_w:.1}" height="{:.1}" fill="none" stroke="{ColorInk}" stroke-width="1.5"/>"#,
        cur_y - top_y
    );

    b.push_str("</svg>\n");
    b.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::super::envelope::parse_fig;
    use super::super::quality::analyze_svg;
    use super::*;

    fn render_test(src: &str, lang: &str) -> String {
        let fig = parse_fig(src.as_bytes()).unwrap();
        let bytes = render_structure(
            Path::new("test.fig.json"),
            &fig,
            &Options {
                lang: lang.to_owned(),
                primary_language: lang.to_owned(),
            },
        )
        .unwrap();
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn structure_timeline_renders_bilingual_and_eras() {
        let src = r#"{
            "version": 1,
            "engine": "structure",
            "title": {"en": "French Constitutional History", "fr": "Histoire constitutionnelle"},
            "labels": {"e1": {"en": "Declaration of Rights", "fr": "DDHC"}},
            "terms": {"e1": "ddhc-1789"},
            "spec": {
                "layout": "timeline",
                "eras": [
                    {"id": "rev", "from": 1789, "to": 1799, "label": {"en": "Revolution", "fr": "Révolution"}, "tone": "warn"},
                    {"id": "mod", "from": 1958, "to": 2008, "label": {"en": "Fifth Republic", "fr": "Ve République"}, "tone": "focus"}
                ],
                "items": [
                    {"id": "e1", "date": "1789", "pos": 1789, "label": {"en": "Fallback"}, "detail": {"en": "August 26", "fr": "26 août"}, "tone": "cat-1"},
                    {"id": "e2", "date": "1958", "pos": 1958, "label": {"en": "Constitution", "fr": "Constitution de 1958"}, "tone": "focus"},
                    {"id": "e3", "date": "2008", "pos": 2008, "label": {"en": "QPC Reform", "fr": "Réforme QPC"}, "tone": "ok"}
                ]
            }
        }"#;

        let svg_en = render_test(src, "en");
        for want in [
            r#"data-carrel-engine="structure""#,
            r#"data-carrel-theme="adaptive""#,
            "French Constitutional History",
            "Declaration of Rights",
            r#"data-label-id="e1""#,
            r#"data-region="e1""#,
            r#"data-term="ddhc-1789""#,
            "Revolution",
        ] {
            assert!(svg_en.contains(want), "EN timeline SVG missing {want}");
        }

        let svg_fr = render_test(src, "fr");
        for want in [
            "Histoire constitutionnelle",
            "DDHC",
            "Ve République",
            "Réforme QPC",
        ] {
            assert!(svg_fr.contains(want), "FR timeline SVG missing {want}");
        }
    }

    #[test]
    fn structure_pyramid_and_brackets() {
        let src = r#"{
            "version": 1,
            "engine": "structure",
            "title": {"en": "Kelsen Hierarchy", "fr": "Hiérarchie de Kelsen"},
            "spec": {
                "layout": "pyramid",
                "direction": "top-down",
                "items": [
                    {"id": "const", "label": {"en": "Constitution $C$", "fr": "Bloc de constitutionnalité"}, "detail": {"en": "1958"}, "tone": "focus", "term": "bloc-const"},
                    {"id": "treaty", "label": {"en": "Treaties", "fr": "Traités"}, "tone": "cat-2"},
                    {"id": "statute", "label": {"en": "Statutes", "fr": "Lois"}, "tone": "cat-3"}
                ],
                "brackets": [
                    {"from": "const", "to": "treaty", "side": "right", "label": {"en": "Constitutional review", "fr": "Contrôle"}},
                    {"from": "treaty", "to": "statute", "side": "left", "label": {"en": "Conventionality", "fr": "Conventionnalité"}}
                ]
            }
        }"#;
        let svg = render_test(src, "en");
        for want in [
            "<polygon",
            r#"data-region="const""#,
            r#"data-term="bloc-const""#,
            r#"data-math="Constitution $C$""#,
            "Constitutional review",
            "Conventionality",
        ] {
            assert!(svg.contains(want), "pyramid SVG missing {want}");
        }

        let bottom_up = src.replace("\"top-down\"", "\"bottom-up\"");
        let svg_bu = render_test(&bottom_up, "fr");
        assert!(svg_bu.contains("Hiérarchie de Kelsen"));
    }

    #[test]
    fn structure_stack_and_wrapping() {
        let src = r#"{
            "version": 1,
            "engine": "structure",
            "spec": {
                "layout": "stack",
                "items": [
                    {"id": "app", "label": {"en": "Application"}, "detail": {"en": "HTTP, DNS"}, "width": 0.85, "tone": "focus"},
                    {"id": "tcp", "label": {"en": "Transport"}, "detail": {"en": "TCP, UDP"}, "width": 0.92, "tone": "cat-2"},
                    {"id": "ip", "label": {"en": "Network"}, "detail": {"en": "IPv4/IPv6"}, "tone": "cat-3"}
                ],
                "arrows": [
                    {"from": "app", "to": "ip", "side": "right", "label": {"en": "Encapsulation"}},
                    {"from": "ip", "to": "app", "side": "left", "label": {"en": "Decapsulation"}}
                ]
            }
        }"#;
        let svg = render_test(src, "en");
        for want in [
            r#"marker-end="url(#stack-arrow)""#,
            "Encapsulation",
            "Decapsulation",
            r#"data-region="tcp""#,
        ] {
            assert!(svg.contains(want), "stack SVG missing {want}");
        }

        let wrap_src = r#"{
            "version": 1,
            "engine": "structure",
            "title": {"en": "Environmental gradient"},
            "spec": {
                "layout": "stack",
                "items": [
                    {
                        "id": "sahel",
                        "label": {"en": "Far North (~10 N to 13 N): Sahelian steppe & Lake Chad plains"},
                        "detail": {"en": "Semi-arid, dry Harmattan wind, narrow northern apex"},
                        "width": 0.45,
                        "tone": "warn"
                    },
                    {
                        "id": "coast",
                        "label": {"en": "Southwest: Bight of Biafra & coastal mangroves"},
                        "width": 1.0,
                        "tone": "cat-1"
                    }
                ]
            }
        }"#;
        let wrapped_svg = render_test(wrap_src, "en");
        assert!(wrapped_svg.contains("<tspan "));
        let metrics = analyze_svg(wrapped_svg.as_bytes(), "structure", wrap_src);
        for w in metrics.warnings {
            assert!(
                !w.to_ascii_lowercase().contains("clipping"),
                "wrapped stack warning: {w}"
            );
        }
    }

    #[test]
    fn structure_strata_patterns_and_errors() {
        let src = r#"{
            "version": 1,
            "engine": "structure",
            "title": {"en": "Stratigraphic Column"},
            "spec": {
                "layout": "strata",
                "items": [
                    {"id": "l1", "label": {"en": "Alluvium"}, "thickness": 1, "pattern": "alluvium", "age": "Holocene", "boundary": "wavy"},
                    {"id": "l2", "label": {"en": "Sandstone"}, "thickness": 2, "pattern": "sandstone", "age": "Miocene", "boundary": "dashed"},
                    {"id": "l3", "label": {"en": "Limestone"}, "thickness": 2, "pattern": "limestone", "age": "Jurassic", "boundary": "solid"},
                    {"id": "l4", "label": {"en": "Shale"}, "thickness": 1.5, "pattern": "shale"},
                    {"id": "l5", "label": {"en": "Clay"}, "thickness": 1, "pattern": "clay"},
                    {"id": "l6", "label": {"en": "Coal"}, "thickness": 1, "pattern": "coal"},
                    {"id": "l7", "label": {"en": "Conglomerate"}, "thickness": 1.5, "pattern": "conglomerate"},
                    {"id": "l8", "label": {"en": "Basalt"}, "thickness": 1.5, "pattern": "basalt"},
                    {"id": "l9", "label": {"en": "Metamorphic"}, "thickness": 2, "pattern": "metamorphic"},
                    {"id": "l10", "label": {"en": "Granite"}, "thickness": 2, "pattern": "granite", "age": "Precambrian"}
                ]
            }
        }"#;
        let svg = render_test(src, "en");
        for pat in [
            "pat-sandstone",
            "pat-limestone",
            "pat-shale",
            "pat-granite",
            "pat-basalt",
            "pat-conglomerate",
            "pat-alluvium",
            "pat-clay",
            "pat-coal",
            "pat-metamorphic",
        ] {
            assert!(svg.contains(&format!(r#"id="{pat}""#)), "missing def {pat}");
            assert!(svg.contains(&format!("url(#{pat})")), "missing usage {pat}");
        }
        assert!(svg.contains(r#"stroke-dasharray="5,4""#));
        assert!(svg.contains("Holocene"));
        assert!(svg.contains("Precambrian"));

        for (bad, want) in [
            (
                r#"{"version":1,"engine":"structure","spec":{"layout":"spiral","items":[{"id":"a","label":{"en":"A"}}]}}"#,
                "unknown layout",
            ),
            (
                r#"{"version":1,"engine":"structure","spec":{"layout":"pyramid","items":[]}}"#,
                "items must not be empty",
            ),
        ] {
            let fig = parse_fig(bad.as_bytes()).unwrap();
            let err = render_structure(Path::new("bad.fig.json"), &fig, &Options::default())
                .unwrap_err()
                .to_string();
            assert!(err.contains(want), "expected {want} in {err}");
        }
    }
}
