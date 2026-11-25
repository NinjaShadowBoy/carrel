//! Shared 2D bounding-box and label-placement helpers for SVG engines.

use super::theme::plain_math_fallback;

#[allow(dead_code)]
pub(crate) const SVG_TEXT_HALO: &str = r##" paint-order="stroke" stroke="var(--diag-bg, #ffffff)" stroke-width="3.5" stroke-linejoin="round""##;

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RectBox {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

#[allow(dead_code)]
impl RectBox {
    pub fn overlaps(self, other: RectBox, pad: f64) -> bool {
        !(self.x1 + pad < other.x0
            || other.x1 + pad < self.x0
            || self.y1 + pad < other.y0
            || other.y1 + pad < self.y0)
    }

    pub fn intersection_area(self, other: RectBox) -> f64 {
        let iw = self.x1.min(other.x1) - self.x0.max(other.x0);
        let ih = self.y1.min(other.y1) - self.y0.max(other.y0);
        if iw <= 0.0 || ih <= 0.0 { 0.0 } else { iw * ih }
    }

    pub fn area(self) -> f64 {
        let w = self.x1 - self.x0;
        let h = self.y1 - self.y0;
        if w <= 0.0 || h <= 0.0 { 0.0 } else { w * h }
    }
}

#[allow(dead_code)]
pub(crate) fn text_rect(x: f64, y: f64, text: &str, font_size: f64, anchor: &str) -> RectBox {
    let plain = plain_math_fallback(text);
    let mut max_chars = 0usize;
    let mut line_count = 0usize;
    for line in plain.lines() {
        line_count += 1;
        max_chars = max_chars.max(line.chars().count());
    }
    if line_count == 0 {
        line_count = 1;
    }
    let w = (max_chars as f64) * font_size * 0.56 + 6.0;
    let h = (line_count as f64) * font_size * 1.15 + 2.0;
    let x0 = match anchor {
        "end" => x - w,
        "middle" => x - w / 2.0,
        _ => x,
    };
    let y0 = y - h / 2.0;
    RectBox {
        x0,
        y0,
        x1: x0 + w,
        y1: y0 + h,
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct LabelCandidate {
    pub x: f64,
    pub y: f64,
    pub anchor: &'static str,
    pub pen: f64,
}

#[allow(dead_code)]
pub(crate) fn place_label_2d(
    candidates: &[LabelCandidate],
    text: &str,
    font_size: f64,
    placed: &[RectBox],
    obstacles: &[RectBox],
    bounds: RectBox,
    pad: f64,
) -> (LabelCandidate, RectBox) {
    if candidates.is_empty() {
        let cand = LabelCandidate {
            x: bounds.x0,
            y: bounds.y0,
            anchor: "start",
            pen: 0.0,
        };
        let box_ = text_rect(cand.x, cand.y, text, font_size, cand.anchor);
        return (cand, box_);
    }

    let sample = text_rect(0.0, 0.0, text, font_size, "start");
    let w = sample.x1 - sample.x0;
    let h = sample.y1 - sample.y0;

    let mut best_cand = candidates[0];
    let mut best_box = text_rect(best_cand.x, best_cand.y, text, font_size, best_cand.anchor);
    let mut best_score = f64::INFINITY;

    for &c in candidates {
        let mut cx = c.x;
        let cy = if bounds.y1 - bounds.y0 >= h {
            c.y.clamp(bounds.y0 + h / 2.0, bounds.y1 - h / 2.0)
        } else {
            (bounds.y0 + bounds.y1) / 2.0
        };
        match c.anchor {
            "end" => {
                if cx - w < bounds.x0 {
                    cx = bounds.x0 + w;
                }
                if cx > bounds.x1 {
                    cx = bounds.x1;
                }
            }
            "middle" => {
                if cx - w / 2.0 < bounds.x0 {
                    cx = bounds.x0 + w / 2.0;
                }
                if cx + w / 2.0 > bounds.x1 {
                    cx = bounds.x1 - w / 2.0;
                }
            }
            _ => {
                if cx + w > bounds.x1 {
                    cx = bounds.x1 - w;
                }
                if cx < bounds.x0 {
                    cx = bounds.x0;
                }
            }
        }

        let box_ = text_rect(cx, cy, text, font_size, c.anchor);
        let mut score = c.pen + ((cx - c.x).abs() + (cy - c.y).abs()) * 10.0;
        if box_.x0 < bounds.x0 || box_.x1 > bounds.x1 || box_.y0 < bounds.y0 || box_.y1 > bounds.y1
        {
            score += 20_000.0;
        }
        for &o in placed {
            if box_.overlaps(o, pad) {
                score += 8000.0 + box_.intersection_area(o);
            }
        }
        for &obs in obstacles {
            if box_.overlaps(obs, pad) {
                score += 900.0 + box_.intersection_area(obs);
            }
        }
        if score < best_score {
            best_score = score;
            best_cand = LabelCandidate {
                x: cx,
                y: cy,
                anchor: c.anchor,
                pen: c.pen,
            };
            best_box = box_;
        }
    }

    (best_cand, best_box)
}

#[allow(dead_code)]
pub(crate) fn label_positions(x: f64, y: f64, w: f64, h: f64, gap: f64) -> Vec<LabelCandidate> {
    vec![
        LabelCandidate {
            x,
            y: y - h / 2.0 - gap,
            anchor: "middle",
            pen: 0.0,
        },
        LabelCandidate {
            x: x + w / 2.0 + gap,
            y,
            anchor: "start",
            pen: 0.0,
        },
        LabelCandidate {
            x,
            y: y + h / 2.0 + gap,
            anchor: "middle",
            pen: 0.0,
        },
        LabelCandidate {
            x: x - w / 2.0 - gap,
            y,
            anchor: "end",
            pen: 0.0,
        },
        LabelCandidate {
            x: x + w / 2.0 + gap,
            y: y - h / 2.0 - gap,
            anchor: "start",
            pen: 0.0,
        },
        LabelCandidate {
            x: x + w / 2.0 + gap,
            y: y + h / 2.0 + gap,
            anchor: "start",
            pen: 0.0,
        },
        LabelCandidate {
            x: x - w / 2.0 - gap,
            y: y + h / 2.0 + gap,
            anchor: "end",
            pen: 0.0,
        },
        LabelCandidate {
            x: x - w / 2.0 - gap,
            y: y - h / 2.0 - gap,
            anchor: "end",
            pen: 0.0,
        },
    ]
}

#[allow(dead_code)]
pub(crate) fn label_position_override(
    pos: &str,
    dx: f64,
    dy: f64,
    mut x: f64,
    mut y: f64,
    w: f64,
    h: f64,
) -> Option<LabelCandidate> {
    match pos.trim().to_ascii_lowercase().as_str() {
        "n" => y -= h / 2.0 + 10.0,
        "ne" => {
            x += w / 2.0 + 10.0;
            y -= h / 2.0 + 10.0;
        }
        "e" => x += w / 2.0 + 10.0,
        "se" => {
            x += w / 2.0 + 10.0;
            y += h / 2.0 + 10.0;
        }
        "s" => y += h / 2.0 + 10.0,
        "sw" => {
            x -= w / 2.0 + 10.0;
            y += h / 2.0 + 10.0;
        }
        "w" => x -= w / 2.0 + 10.0,
        "nw" => {
            x -= w / 2.0 + 10.0;
            y -= h / 2.0 + 10.0;
        }
        "center" => {}
        "" => {
            if dx != 0.0 || dy != 0.0 {
                return Some(LabelCandidate {
                    x: x + dx,
                    y: y + dy,
                    anchor: "middle",
                    pen: 0.0,
                });
            }
            return None;
        }
        _ => return None,
    }
    Some(LabelCandidate {
        x: x + dx,
        y: y + dy,
        anchor: "middle",
        pen: 0.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_box_geometry_and_overlap() {
        let a = RectBox {
            x0: 0.0,
            y0: 0.0,
            x1: 10.0,
            y1: 10.0,
        };
        let b = RectBox {
            x0: 5.0,
            y0: 5.0,
            x1: 15.0,
            y1: 15.0,
        };
        let c = RectBox {
            x0: 12.0,
            y0: 0.0,
            x1: 20.0,
            y1: 10.0,
        };
        assert_eq!(a.area(), 100.0);
        assert_eq!(a.intersection_area(b), 25.0);
        assert_eq!(a.intersection_area(c), 0.0);
        assert!(a.overlaps(b, 0.0));
        assert!(!a.overlaps(c, 1.0));
        assert!(a.overlaps(c, 2.5));
        assert!(SVG_TEXT_HALO.contains(r#"paint-order="stroke""#));
    }

    #[test]
    fn label_placement_avoids_placed_and_obstacles() {
        let bounds = RectBox {
            x0: 0.0,
            y0: 0.0,
            x1: 300.0,
            y1: 200.0,
        };
        let cands = label_positions(100.0, 100.0, 40.0, 16.0, 8.0);
        assert_eq!(cands.len(), 8);
        let placed = vec![text_rect(
            cands[0].x,
            cands[0].y,
            "Alpha",
            12.0,
            cands[0].anchor,
        )];
        let obstacles = vec![RectBox {
            x0: 98.0,
            y0: 98.0,
            x1: 102.0,
            y1: 102.0,
        }];
        let (chosen, box_) =
            place_label_2d(&cands, "Alpha", 12.0, &placed, &obstacles, bounds, 3.0);
        assert!(!box_.overlaps(placed[0], 3.0));
        assert!(!box_.overlaps(obstacles[0], 3.0));
        assert_eq!(chosen.anchor, "start");
    }

    #[test]
    fn label_overrides_resolve_compass_and_offsets() {
        let n = label_position_override("N", 2.0, -3.0, 50.0, 50.0, 20.0, 10.0).unwrap();
        assert_eq!(n.x, 52.0);
        assert_eq!(n.y, 32.0);
        assert_eq!(n.anchor, "middle");
        assert!(label_position_override("", 0.0, 0.0, 50.0, 50.0, 20.0, 10.0).is_none());
        assert!(label_position_override("", 4.0, 0.0, 50.0, 50.0, 20.0, 10.0).is_some());
        assert!(label_position_override("bogus", 0.0, 0.0, 50.0, 50.0, 20.0, 10.0).is_none());
    }
}
