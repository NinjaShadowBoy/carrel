//! Collision-free label placement for `scene` physics and circuit diagrams.

use super::envelope::{Fig, Text, resolve_label};
use super::layout::{
    LabelCandidate, RectBox, label_position_override, label_positions, place_label_2d, text_rect,
};
use super::scene::{SceneElement, SceneSpec};
use super::theme::{esc, plain_math_fallback};
use std::fmt::Write as _;

#[derive(Clone, Copy, Debug)]
pub(super) struct SceneSeg {
    pub(super) x1: f64,
    pub(super) y1: f64,
    pub(super) x2: f64,
    pub(super) y2: f64,
}

#[derive(Clone, Debug)]
pub(super) struct SceneGeom {
    pub(super) id: String,
    pub(super) typ: String,
    pub(super) boxes: Vec<RectBox>,
    pub(super) segs: Vec<SceneSeg>,
    pub(super) point: [f64; 2],
    pub(super) small_dot: bool,
}

fn point_in_box(x: f64, y: f64, b: RectBox) -> bool {
    x >= b.x0 && x <= b.x1 && y >= b.y0 && y <= b.y1
}

#[allow(clippy::too_many_arguments)]
fn seg_cross(ax: f64, ay: f64, bx: f64, by: f64, cx: f64, cy: f64, dx: f64, dy: f64) -> bool {
    let cross = |px: f64, py: f64, qx: f64, qy: f64, rx: f64, ry: f64| -> f64 {
        (qx - px) * (ry - py) - (qy - py) * (rx - px)
    };
    let d1 = cross(ax, ay, bx, by, cx, cy);
    let d2 = cross(ax, ay, bx, by, dx, dy);
    let d3 = cross(cx, cy, dx, dy, ax, ay);
    let d4 = cross(cx, cy, dx, dy, bx, by);
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

impl SceneSeg {
    pub(super) fn hits_box(self, b: RectBox) -> bool {
        if point_in_box(self.x1, self.y1, b) || point_in_box(self.x2, self.y2, b) {
            return true;
        }
        seg_cross(self.x1, self.y1, self.x2, self.y2, b.x0, b.y0, b.x1, b.y0)
            || seg_cross(self.x1, self.y1, self.x2, self.y2, b.x1, b.y0, b.x1, b.y1)
            || seg_cross(self.x1, self.y1, self.x2, self.y2, b.x1, b.y1, b.x0, b.y1)
            || seg_cross(self.x1, self.y1, self.x2, self.y2, b.x0, b.y1, b.x0, b.y0)
    }
}

impl SceneGeom {
    /// Distance from the lines of this shape to a label.
    fn distance(&self, b: RectBox) -> f64 {
        self.segs
            .iter()
            .flat_map(|s| (0..=20).map(move |i| (s, f64::from(i) / 20.0)))
            .map(|(s, t)| {
                let (x, y) = (s.x1 + (s.x2 - s.x1) * t, s.y1 + (s.y2 - s.y1) * t);
                (x - x.clamp(b.x0, b.x1)).hypot(y - y.clamp(b.y0, b.y1))
            })
            .fold(f64::INFINITY, f64::min)
    }

    pub(super) fn hits(&self, box_: RectBox, pad: f64) -> bool {
        let probe = RectBox {
            x0: box_.x0 - pad,
            y0: box_.y0 - pad,
            x1: box_.x1 + pad,
            y1: box_.y1 + pad,
        };
        for &b in &self.boxes {
            if probe.overlaps(b, 0.0) {
                return true;
            }
        }
        for &s in &self.segs {
            if s.hits_box(probe) {
                return true;
            }
        }
        false
    }
}

fn box_rect(x: f64, y: f64, w: f64, h: f64) -> RectBox {
    RectBox {
        x0: x,
        y0: y,
        x1: x + w,
        y1: y + h,
    }
}

/// Mirrors the drawing geometry in `scene.rs` in SVG space before any label is placed.
pub(super) fn build_physics_geometry(
    spec: &SceneSpec,
    sx: &dyn Fn(f64) -> f64,
    sy: &dyn Fn(f64) -> f64,
    scale: f64,
) -> Vec<SceneGeom> {
    let (xmin, ymin, xmax, ymax) = spec.bounds.unwrap_or([0.0, 0.0, 10.0, 6.0]).into();
    let mut geoms = Vec::with_capacity(spec.elements.len() + if spec.axes { 2 } else { 0 });

    for (i, el) in spec.elements.iter().enumerate() {
        let id = if el.id.is_empty() {
            format!("element-{i}")
        } else {
            el.id.clone()
        };
        let typ = el.typ.trim().to_ascii_lowercase();
        let (cx, cy) = (sx(el.x), sy(el.y));
        let mut g = SceneGeom {
            id,
            typ,
            boxes: Vec::new(),
            segs: Vec::new(),
            point: [cx, cy],
            small_dot: false,
        };

        match g.typ.as_str() {
            "block" | "rect" | "image" => {
                let (w, h) = (el.w * scale, el.h * scale);
                let (mut rx, mut ry) = (cx - w / 2.0, cy - h / 2.0);
                match el.anchor.trim().to_ascii_lowercase().as_str() {
                    "" | "center" => {}
                    "bottom-left" => {
                        rx = cx;
                        ry = cy - h;
                    }
                    "bottom" => {
                        rx = cx - w / 2.0;
                        ry = cy - h;
                    }
                    "top-left" => {
                        rx = cx;
                        ry = cy;
                    }
                    _ => {}
                }
                g.boxes.push(box_rect(rx, ry, w, h));
                g.point = [rx + w / 2.0, ry + h / 2.0];
            }
            "circle" | "mass" => {
                let mut r = el.r * scale;
                if r <= 0.0 {
                    r = 0.35 * scale;
                }
                g.boxes.push(box_rect(cx - r, cy - r, 2.0 * r, 2.0 * r));
                g.small_dot = el.r > 0.0 && el.r < 0.25;
            }
            "incline" | "polygon" => {
                for pair in el.points.windows(2) {
                    let (q, p) = (pair[0], pair[1]);
                    g.segs.push(SceneSeg {
                        x1: sx(q[0]),
                        y1: sy(q[1]),
                        x2: sx(p[0]),
                        y2: sy(p[1]),
                    });
                }
                if !el.points.is_empty() {
                    let mut sum_x = 0.0;
                    let mut sum_y = 0.0;
                    for p in &el.points {
                        sum_x += sx(p[0]);
                        sum_y += sy(p[1]);
                    }
                    let n = el.points.len() as f64;
                    g.point = [sum_x / n, sum_y / n];
                }
            }
            "vector" | "line" | "spring" => {
                g.segs.push(SceneSeg {
                    x1: sx(el.from[0]),
                    y1: sy(el.from[1]),
                    x2: sx(el.to[0]),
                    y2: sy(el.to[1]),
                });
                g.point = [
                    (sx(el.from[0]) + sx(el.to[0])) / 2.0,
                    (sy(el.from[1]) + sy(el.to[1])) / 2.0,
                ];
            }
            "ray" => {
                for pair in el.points.windows(2) {
                    let (q, p) = (pair[0], pair[1]);
                    g.segs.push(SceneSeg {
                        x1: sx(q[0]),
                        y1: sy(q[1]),
                        x2: sx(p[0]),
                        y2: sy(p[1]),
                    });
                }
                if let Some(last) = el.points.last() {
                    g.point = [sx(last[0]), sy(last[1])];
                }
            }
            "lens" | "mirror" => {
                let mut h = el.height * scale;
                if h <= 0.0 {
                    h = 3.0 * scale;
                }
                let w = (h * 0.16).max(10.0);
                g.boxes.push(box_rect(cx - w / 2.0, cy - h / 2.0, w, h));
            }
            "angle" => {
                let (vx, vy) = (sx(el.vertex[0]), sy(el.vertex[1]));
                let mut r = el.r * scale;
                if r <= 0.0 {
                    r = 28.0;
                }
                let mid = (el.start_deg + el.end_deg) * std::f64::consts::PI / 360.0;
                g.point = [vx + (r + 14.0) * mid.cos(), vy - (r + 14.0) * mid.sin()];
                let steps = 8;
                for s in 1..=steps {
                    let a0 = (el.start_deg
                        + (el.end_deg - el.start_deg) * f64::from(s - 1) / f64::from(steps))
                        * std::f64::consts::PI
                        / 180.0;
                    let a1 = (el.start_deg
                        + (el.end_deg - el.start_deg) * f64::from(s) / f64::from(steps))
                        * std::f64::consts::PI
                        / 180.0;
                    g.segs.push(SceneSeg {
                        x1: vx + r * a0.cos(),
                        y1: vy - r * a0.sin(),
                        x2: vx + r * a1.cos(),
                        y2: vy - r * a1.sin(),
                    });
                }
            }
            _ => {}
        }
        geoms.push(g);
    }

    if spec.axes {
        let y_axis = sy(0.0_f64.clamp(ymin, ymax));
        let x_axis = sx(0.0_f64.clamp(xmin, xmax));
        geoms.push(SceneGeom {
            id: "axis-x".to_owned(),
            typ: "line".to_owned(),
            boxes: Vec::new(),
            segs: vec![SceneSeg {
                x1: sx(xmin),
                y1: y_axis,
                x2: sx(xmax),
                y2: y_axis,
            }],
            point: [sx(xmax), y_axis],
            small_dot: false,
        });
        geoms.push(SceneGeom {
            id: "axis-y".to_owned(),
            typ: "line".to_owned(),
            boxes: Vec::new(),
            segs: vec![SceneSeg {
                x1: x_axis,
                y1: sy(ymin),
                x2: x_axis,
                y2: sy(ymax),
            }],
            point: [x_axis, sy(ymax)],
            small_dot: false,
        });
    }

    geoms
}

pub(super) fn box_candidates(b: RectBox, w: f64, h: f64, gap: f64) -> Vec<LabelCandidate> {
    let (cx, cy) = ((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0);
    let (dx, dy) = (
        (b.x1 - b.x0) / 2.0 + w / 2.0 + gap,
        (b.y1 - b.y0) / 2.0 + h / 2.0 + gap,
    );
    vec![
        LabelCandidate {
            x: cx,
            y: cy - dy,
            anchor: "middle",
            pen: 0.0,
        },
        LabelCandidate {
            x: cx + dx,
            y: cy,
            anchor: "start",
            pen: 1.0,
        },
        LabelCandidate {
            x: cx,
            y: cy + dy,
            anchor: "middle",
            pen: 2.0,
        },
        LabelCandidate {
            x: cx - dx,
            y: cy,
            anchor: "end",
            pen: 3.0,
        },
        LabelCandidate {
            x: cx + dx,
            y: cy - dy,
            anchor: "start",
            pen: 4.0,
        },
        LabelCandidate {
            x: cx + dx,
            y: cy + dy,
            anchor: "start",
            pen: 5.0,
        },
        LabelCandidate {
            x: cx - dx,
            y: cy + dy,
            anchor: "end",
            pen: 6.0,
        },
        LabelCandidate {
            x: cx - dx,
            y: cy - dy,
            anchor: "end",
            pen: 7.0,
        },
    ]
}

pub(super) fn segment_candidates(g: &SceneGeom, w: f64, h: f64, gap: f64) -> Vec<LabelCandidate> {
    let mut out = Vec::new();
    for (i, &s) in g.segs.iter().take(3).enumerate() {
        let (dx, dy) = (s.x2 - s.x1, s.y2 - s.y1);
        let len = dx.hypot(dy);
        if len < 1e-6 {
            continue;
        }
        let (ux, uy) = (dx / len, dy / len);
        let (nx, ny) = (-uy, ux);
        // Distance at which the whole label clears a line of this slope.
        let clear = |vx: f64, vy: f64| vx.abs() * w / 2.0 + vy.abs() * h / 2.0;
        let off = clear(nx, ny) + gap;
        if g.typ == "vector" {
            // Forces are named at the arrow head, as in a physics textbook.
            let tip = clear(ux, uy) + gap;
            out.push(LabelCandidate {
                x: s.x2 + ux * tip,
                y: s.y2 + uy * tip,
                anchor: "middle",
                pen: -1.0,
            });
            let side = w / 2.0 + gap;
            for (dx, dy) in [(side, 0.0), (-side, 0.0), (0.0, h + gap), (0.0, -h - gap)] {
                out.push(LabelCandidate {
                    x: s.x2 + dx,
                    y: s.y2 + dy,
                    anchor: "middle",
                    pen: -0.5,
                });
            }
        }
        let (mx, my) = ((s.x1 + s.x2) / 2.0, (s.y1 + s.y2) / 2.0);
        let pen = (i * 8) as f64;
        out.push(LabelCandidate {
            x: mx + nx * off,
            y: my + ny * off,
            anchor: "middle",
            pen,
        });
        out.push(LabelCandidate {
            x: mx - nx * off,
            y: my - ny * off,
            anchor: "middle",
            pen: pen + 1.0,
        });
        for t in [0.18, 0.82] {
            let (px, py) = (s.x1 + dx * t, s.y1 + dy * t);
            out.push(LabelCandidate {
                x: px + nx * (off + 3.0),
                y: py + ny * (off + 3.0),
                anchor: "middle",
                pen: pen + 2.0,
            });
            out.push(LabelCandidate {
                x: px - nx * (off + 3.0),
                y: py - ny * (off + 3.0),
                anchor: "middle",
                pen: pen + 3.0,
            });
        }
    }
    for mut c in label_positions(g.point[0], g.point[1], w, h, gap) {
        c.pen += 12.0;
        out.push(c);
    }
    out
}

pub(super) fn geometry_label_candidates(
    g: &SceneGeom,
    w: f64,
    h: f64,
    gap: f64,
) -> Vec<LabelCandidate> {
    if g.typ == "angle" {
        return label_positions(g.point[0], g.point[1], w, h, gap);
    }
    if !g.segs.is_empty() && g.boxes.is_empty() {
        return segment_candidates(g, w, h, gap);
    }
    if !g.boxes.is_empty() {
        return box_candidates(g.boxes[0], w, h, gap);
    }
    let mut out = label_positions(g.point[0], g.point[1], w, h, gap);
    if !g.small_dot {
        out.insert(
            0,
            LabelCandidate {
                x: g.point[0],
                y: g.point[1],
                anchor: "middle",
                pen: -1.0,
            },
        );
    }
    out
}

/// Widens `label_pos` compass offsets to clear the element's own bounding shape.
pub(super) fn override_extent(g: &SceneGeom, w: f64, h: f64) -> (f64, f64) {
    if let Some(b) = g.boxes.first() {
        return (w + (b.x1 - b.x0), h + (b.y1 - b.y0));
    }
    if !g.segs.is_empty() {
        let mut min_x = g.segs[0].x1;
        let mut min_y = g.segs[0].y1;
        let mut max_x = min_x;
        let mut max_y = min_y;
        for &s in &g.segs {
            for (px, py) in [(s.x1, s.y1), (s.x2, s.y2)] {
                min_x = min_x.min(px);
                max_x = max_x.max(px);
                min_y = min_y.min(py);
                max_y = max_y.max(py);
            }
        }
        return (w + (max_x - min_x), h + (max_y - min_y));
    }
    (w, h)
}

#[derive(Clone, Debug)]
pub(super) struct PlacedSceneLabel {
    pub(super) id: String,
    pub(super) owner: String,
    pub(super) box_: RectBox,
    pub(super) outside: bool,
}

pub(super) struct PhysicsLabelPlacer {
    bounds: RectBox,
    scale: f64,
    pub(super) geoms: Vec<SceneGeom>,
    obstacles: Vec<RectBox>,
    pub(super) labels: Vec<PlacedSceneLabel>,
}

fn clamp_label(mut c: LabelCandidate, w: f64, h: f64, b: RectBox) -> LabelCandidate {
    if c.y - h / 2.0 < b.y0 {
        c.y = b.y0 + h / 2.0;
    }
    if c.y + h / 2.0 > b.y1 {
        c.y = b.y1 - h / 2.0;
    }
    match c.anchor {
        "end" => {
            if c.x - w < b.x0 {
                c.x = b.x0 + w;
            }
            if c.x > b.x1 {
                c.x = b.x1;
            }
        }
        "middle" => {
            if c.x - w / 2.0 < b.x0 {
                c.x = b.x0 + w / 2.0;
            }
            if c.x + w / 2.0 > b.x1 {
                c.x = b.x1 - w / 2.0;
            }
        }
        _ => {
            if c.x + w > b.x1 {
                c.x = b.x1 - w;
            }
            if c.x < b.x0 {
                c.x = b.x0;
            }
        }
    }
    c
}

impl PhysicsLabelPlacer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        spec: &SceneSpec,
        sx: &dyn Fn(f64) -> f64,
        sy: &dyn Fn(f64) -> f64,
        scale: f64,
        svg_w: f64,
        svg_h: f64,
        title_h: f64,
        title: &str,
    ) -> Self {
        let mut obstacles = Vec::new();
        if !title.is_empty() {
            obstacles.push(RectBox {
                x0: svg_w / 2.0 - 160.0,
                y0: 6.0,
                x1: svg_w / 2.0 + 160.0,
                y1: 30.0,
            });
        }
        Self {
            bounds: RectBox {
                x0: 8.0,
                y0: title_h + 6.0,
                x1: svg_w - 8.0,
                y1: svg_h - 6.0,
            },
            scale,
            geoms: build_physics_geometry(spec, sx, sy, scale),
            obstacles,
            labels: Vec::new(),
        }
    }

    fn centered_box(
        x: f64,
        y: f64,
        plain: &str,
        font: f64,
        anchor: &'static str,
        h: f64,
    ) -> RectBox {
        let mut b = text_rect(x, y, plain, font, anchor);
        let bh = (b.y1 - b.y0).max(h);
        b.y0 = y - bh / 2.0;
        b.y1 = y + bh / 2.0;
        b
    }

    fn choose(
        &self,
        owner: &str,
        cands: &[LabelCandidate],
        plain: &str,
        font: f64,
        w: f64,
        h: f64,
    ) -> (f64, f64, &'static str, RectBox, bool) {
        let mut best_score = f64::INFINITY;
        let mut fallback = LabelCandidate {
            x: 0.0,
            y: 0.0,
            anchor: "middle",
            pen: 0.0,
        };
        let mut fallback_box = RectBox {
            x0: 0.0,
            y0: 0.0,
            x1: 0.0,
            y1: 0.0,
        };
        let mut fallback_out = false;
        let vector = self
            .geoms
            .iter()
            .find(|g| g.id == owner && g.typ == "vector");
        let mut near_other: Option<(LabelCandidate, RectBox)> = None;

        for &c in cands {
            let clamped = clamp_label(c, w, h, self.bounds);
            let placed = Self::centered_box(clamped.x, clamped.y, plain, font, clamped.anchor, h);
            let outside = placed.x0 < self.bounds.x0 - 1e-6
                || placed.x1 > self.bounds.x1 + 1e-6
                || placed.y0 < self.bounds.y0 - 1e-6
                || placed.y1 > self.bounds.y1 + 1e-6;
            let mut blocked = outside;
            if !blocked {
                for &o in &self.obstacles {
                    if placed.overlaps(o, 2.0) {
                        blocked = true;
                        break;
                    }
                }
            }
            if !blocked {
                for g in &self.geoms {
                    let line = matches!(g.typ.as_str(), "vector" | "line" | "spring" | "ray");
                    if g.id == owner && !line {
                        continue;
                    }
                    if g.hits(placed, 3.0) {
                        blocked = true;
                        break;
                    }
                }
            }
            if !blocked {
                // A free spot closer to another arrow would name the wrong force.
                let mistaken = vector.is_some_and(|own| {
                    let mine = own.distance(placed);
                    self.geoms.iter().any(|g| {
                        g.id != owner && g.typ == "vector" && g.distance(placed) < mine + 6.0
                    })
                });
                if !mistaken {
                    return (clamped.x, clamped.y, clamped.anchor, placed, outside);
                }
                near_other.get_or_insert((clamped, placed));
                continue;
            }
            let mut score = c.pen + ((clamped.x - c.x).abs() + (clamped.y - c.y).abs()) * 20.0;
            if outside {
                score += 20000.0;
            }
            if score < best_score {
                best_score = score;
                fallback = clamped;
                fallback_box = placed;
                fallback_out = outside;
            }
        }
        if let Some((spot, placed)) = near_other {
            return (spot.x, spot.y, spot.anchor, placed, false);
        }
        (
            fallback.x,
            fallback.y,
            fallback.anchor,
            fallback_box,
            fallback_out,
        )
    }

    /// Places one element label in spec order and records its occupied box.
    pub(super) fn place(
        &mut self,
        idx: usize,
        el: &SceneElement,
        txt: &str,
        font: f64,
        fixed: bool,
    ) -> (f64, f64, &'static str) {
        let plain = plain_math_fallback(txt);
        let probe = text_rect(0.0, 0.0, &plain, font, "start");
        let w = if probe.x1 > probe.x0 {
            probe.x1 - probe.x0
        } else {
            (plain.chars().count() as f64) * font * 0.56 + 6.0
        };
        let h = if probe.y1 > probe.y0 {
            probe.y1 - probe.y0
        } else {
            font * 1.15 + 2.0
        };
        let g = &self.geoms[idx];
        let mut cands = Vec::new();
        if fixed {
            cands.push(LabelCandidate {
                x: g.point[0],
                y: g.point[1],
                anchor: "middle",
                pen: 0.0,
            });
            if let Some(ov) = label_position_override(
                &el.label_pos,
                el.label_dx * self.scale,
                -el.label_dy * self.scale,
                g.point[0],
                g.point[1],
                w,
                h,
            ) {
                cands = vec![ov];
            }
        } else {
            let (ow, oh) = override_extent(g, w, h);
            if let Some(ov) = label_position_override(
                &el.label_pos,
                el.label_dx * self.scale,
                -el.label_dy * self.scale,
                g.point[0],
                g.point[1],
                ow,
                oh,
            ) {
                cands = vec![ov];
            }
        }
        if cands.is_empty() {
            cands = geometry_label_candidates(g, w, h, 9.0);
        }
        let owner = g.id.clone();
        let (x, y, anchor, box_, outside) = self.choose(&owner, &cands, &plain, font, w, h);
        let mut lid = if el.label_id.is_empty() {
            el.id.clone()
        } else {
            el.label_id.clone()
        };
        if lid.is_empty() {
            lid = format!("element-{idx}");
        }
        self.labels.push(PlacedSceneLabel {
            id: lid,
            owner,
            box_,
            outside,
        });
        self.obstacles.push(box_);
        (x, y, anchor)
    }

    pub(super) fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        for l in &self.labels {
            if l.outside
                || l.box_.x0 < self.bounds.x0 - 1e-6
                || l.box_.x1 > self.bounds.x1 + 1e-6
                || l.box_.y0 < self.bounds.y0 - 1e-6
                || l.box_.y1 > self.bounds.y1 + 1e-6
            {
                out.push(format!("scene: label of {:?} is outside canvas", l.id));
            }
            for g in &self.geoms {
                if g.id.is_empty() || g.id == l.owner {
                    continue;
                }
                if g.hits(l.box_, -1.0) {
                    out.push(format!(
                        "scene: label of {:?} overlaps {} {:?}",
                        l.id, g.typ, g.id
                    ));
                }
            }
        }
        for i in 0..self.labels.len() {
            for j in (i + 1)..self.labels.len() {
                let (a, b) = (self.labels[i].box_, self.labels[j].box_);
                if a.overlaps(b, -1.0) && a.intersection_area(b) > 12.0 {
                    out.push(format!(
                        "scene: label of {:?} overlaps label of {:?}",
                        self.labels[i].id, self.labels[j].id
                    ));
                }
            }
        }
        out.sort();
        out.dedup();
        out
    }

    pub(super) fn warning_svg(&self) -> String {
        let mut b = String::new();
        for w in self.warnings() {
            let _ = writeln!(b, r#"<g data-scene-warning="{}"/>"#, esc(&w));
        }
        b
    }
}

pub(super) struct CircuitLabelPlacer {
    placed: Vec<RectBox>,
    obstacles: Vec<RectBox>,
    bounds: RectBox,
}

impl CircuitLabelPlacer {
    pub(super) fn new(
        resolved: &[[f64; 2]],
        gx: &dyn Fn(f64) -> f64,
        gy: &dyn Fn(f64) -> f64,
        svg_w: f64,
        svg_h: f64,
        title_h: f64,
        title: &str,
    ) -> Self {
        let mut placed = Vec::new();
        if !title.is_empty() {
            placed.push(RectBox {
                x0: svg_w / 2.0 - 160.0,
                y0: 6.0,
                x1: svg_w / 2.0 + 160.0,
                y1: 30.0,
            });
        }
        let obstacles = resolved
            .iter()
            .map(|pt| {
                let (cx, cy) = (gx(pt[0]), gy(pt[1]));
                RectBox {
                    x0: cx - 2.0,
                    y0: cy - 2.0,
                    x1: cx + 2.0,
                    y1: cy + 2.0,
                }
            })
            .collect();
        Self {
            placed,
            obstacles,
            bounds: RectBox {
                x0: 8.0,
                y0: title_h + 6.0,
                x1: svg_w - 8.0,
                y1: svg_h - 6.0,
            },
        }
    }

    pub(super) fn place(
        &mut self,
        cands: &[LabelCandidate],
        txt: &str,
        font_size: f64,
    ) -> (f64, f64, &'static str) {
        let plain = plain_math_fallback(txt);
        let (chosen, chosen_box) = place_label_2d(
            cands,
            &plain,
            font_size,
            &self.placed,
            &self.obstacles,
            self.bounds,
            3.0,
        );
        self.placed.push(chosen_box);
        (chosen.x, chosen.y, chosen.anchor)
    }
}

/// Resolves localized label text and effective `data-label-id` for a scene item.
pub(super) fn resolve_scene_label(
    fig: &Fig,
    id: &str,
    label_id: &str,
    inline: &Text,
    lang: &str,
) -> (String, String) {
    let eff_lang = if lang.is_empty() { "en" } else { lang };
    if !label_id.is_empty() {
        return (
            resolve_label(fig, label_id, inline, eff_lang),
            label_id.to_owned(),
        );
    }
    if !id.is_empty()
        && let Some(t) = fig.labels.get(id)
        && !t.is_empty()
    {
        return (t.resolve(eff_lang, "en"), id.to_owned());
    }
    if !inline.is_empty() {
        return (inline.resolve(eff_lang, "en"), id.to_owned());
    }
    (String::new(), String::new())
}

pub(super) fn write_arrow_head(
    b: &mut String,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    size: f64,
    color: &str,
) {
    let (dx, dy) = (x2 - x1, y2 - y1);
    let len = dx.hypot(dy);
    if len < 1e-6 {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    let (nx, ny) = (-uy, ux);
    let (bx, by) = (x2 - ux * size, y2 - uy * size);
    let w = size * 0.45;
    let _ = write!(
        b,
        r#"<polygon points="{x2:.1},{y2:.1} {:.1},{:.1} {:.1},{:.1}" fill="{color}"/>"#,
        bx + nx * w,
        by + ny * w,
        bx - nx * w,
        by - ny * w
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visual::Options;
    use crate::visual::envelope::parse_fig;
    use crate::visual::quality::analyze_svg;
    use crate::visual::scene::render_scene;
    use std::path::Path;

    #[test]
    fn a_force_is_named_beside_its_arrow_never_on_it() {
        for (dx, dy) in [(0.0, 90.0), (90.0, 0.0), (45.0, -78.0), (-60.0, 20.0)] {
            let g = SceneGeom {
                id: "f".to_owned(),
                typ: "vector".to_owned(),
                boxes: Vec::new(),
                segs: vec![SceneSeg {
                    x1: 200.0,
                    y1: 200.0,
                    x2: 200.0 + dx,
                    y2: 200.0 + dy,
                }],
                point: [200.0 + dx / 2.0, 200.0 + dy / 2.0],
                small_dot: false,
            };
            // The arrow head, then either side of the middle.
            let spots = segment_candidates(&g, 120.0, 16.0, 9.0);
            for c in [&spots[0], &spots[5], &spots[6]] {
                assert!(!g.hits(box_rect(c.x - 60.0, c.y - 8.0, 120.0, 16.0), 3.0));
            }
        }
    }

    #[test]
    fn label_placement_avoids_line_and_dot() {
        let spec = SceneSpec {
            elements: vec![
                SceneElement {
                    id: "axis-x".to_owned(),
                    typ: "line".to_owned(),
                    from: [0.0, 2.0],
                    to: [10.0, 2.0],
                    ..Default::default()
                },
                SceneElement {
                    id: "pt-mass".to_owned(),
                    typ: "mass".to_owned(),
                    x: 5.0,
                    y: 2.0,
                    r: 0.12,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let sx = |x: f64| 60.0 + x * 50.0;
        let sy = |y: f64| 240.0 - y * 40.0;
        let mut placer = PhysicsLabelPlacer::new(&spec, &sx, &sy, 50.0, 640.0, 400.0, 0.0, "");
        placer.place(1, &spec.elements[1], "M (1200 kg)", 12.0, false);
        let box_ = placer.labels[0].box_;
        assert!(!placer.geoms[0].hits(box_, 0.0));
        assert!(!placer.geoms[1].hits(box_, 0.0));
        let dot = placer.geoms[1].point;
        assert!(
            !(box_.x0 <= dot[0] && box_.x1 >= dot[0] && box_.y0 <= dot[1] && box_.y1 >= dot[1]),
            "small dot must not get a centred label"
        );
    }

    #[test]
    fn forced_label_collision_warns_with_ids() {
        let src = r#"{
          "version": 1,
          "engine": "scene",
          "spec": {
            "mode": "physics",
            "width": 500,
            "height": 300,
            "bounds": [0, 0, 10, 6],
            "elements": [
              {"id": "axis-x", "type": "line", "from": [0, 2], "to": [10, 2], "tone": "muted"},
              {"id": "pt-mass", "type": "mass", "x": 5, "y": 2, "r": 0.12, "label_pos": "center", "label": {"en": "M (1200 kg)"}}
            ]
          }
        }"#;
        let fig = parse_fig(src.as_bytes()).unwrap();
        let svg = render_scene(Path::new("forced.fig.json"), &fig, &Options::default()).unwrap();
        let text = String::from_utf8(svg.clone()).unwrap();
        assert!(text.contains("data-scene-warning="));
        let metrics = analyze_svg(&svg, "scene", src);
        let want = r#"scene: label of "pt-mass" overlaps line "axis-x""#;
        assert!(
            metrics.warnings.iter().any(|w| w == want),
            "expected {want:?} in {:?}",
            metrics.warnings
        );
    }

    #[test]
    fn angle_label_uses_vertex() {
        let spec = SceneSpec {
            elements: vec![SceneElement {
                id: "theta".to_owned(),
                typ: "angle".to_owned(),
                vertex: [4.0, 3.0],
                r: 1.0,
                start_deg: 0.0,
                end_deg: 90.0,
                ..Default::default()
            }],
            ..Default::default()
        };
        let sx = |x: f64| x * 10.0;
        let sy = |y: f64| 100.0 - y * 10.0;
        let placer = PhysicsLabelPlacer::new(&spec, &sx, &sy, 10.0, 640.0, 400.0, 0.0, "");
        let got = placer.geoms[0].point;
        let mid = std::f64::consts::PI / 4.0;
        let want_x = sx(4.0) + (10.0 + 14.0) * mid.cos();
        let want_y = sy(3.0) - (10.0 + 14.0) * mid.sin();
        assert!((got[0] - want_x).abs() < 1e-6);
        assert!((got[1] - want_y).abs() < 1e-6);
    }

    #[test]
    fn fixed_label_honours_override() {
        let spec = SceneSpec {
            elements: vec![SceneElement {
                id: "cap".to_owned(),
                typ: "label".to_owned(),
                x: 5.0,
                y: 3.0,
                label_pos: "e".to_owned(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let sx = |x: f64| x * 10.0;
        let sy = |y: f64| 100.0 - y * 10.0;
        let mut placer = PhysicsLabelPlacer::new(&spec, &sx, &sy, 10.0, 640.0, 400.0, 0.0, "");
        let (x, _, _) = placer.place(0, &spec.elements[0], "Caption", 12.0, true);
        assert!(x > sx(5.0));
    }

    #[test]
    fn circuit_label_placer_avoids_occupied_positions() {
        let resolved = [[1.0, 1.0], [2.0, 1.0]];
        let gx = |x: f64| 76.0 + x * 64.0;
        let gy = |y: f64| 64.0 + y * 64.0;
        let mut placer = CircuitLabelPlacer::new(&resolved, &gx, &gy, 400.0, 240.0, 0.0, "");
        let cands = [
            LabelCandidate {
                x: 140.0,
                y: 104.0,
                anchor: "middle",
                pen: 0.0,
            },
            LabelCandidate {
                x: 140.0,
                y: 160.0,
                anchor: "middle",
                pen: 4.0,
            },
        ];
        let (x1, y1, _) = placer.place(&cands, "R1 = 10 kΩ", 11.5);
        let (x2, y2, _) = placer.place(&cands, "C1 = 100 nF", 11.5);
        assert!((x1 - x2).abs() > 1.0 || (y1 - y2).abs() > 1.0);
    }
}
