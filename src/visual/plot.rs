//! Pure-Rust mathematical function and empirical curve plotter (`engine: "plot"`).

use super::envelope::{Fig, Text, resolve_label, term_for};
use super::layout::{LabelCandidate, RectBox, place_label_2d};
use super::theme::{
    ColorBG, ColorInk, ColorInk2, ColorMuted, ColorRule, ColorSurface, esc, math_attr,
    plain_math_fallback, semantic_attrs, svg_open, tone,
};
use super::{Options, VisualError};
use serde::Deserialize;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

const HALO_ATTR: &str = r##" paint-order="stroke" stroke="var(--diag-bg, #ffffff)" stroke-width="3.5" stroke-linejoin="round""##;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct PlotSpec {
    x: PlotAxis,
    y: PlotAxis,
    grid: bool,
    curves: Vec<PlotCurve>,
    regions: Vec<PlotRegion>,
    points: Vec<PlotPoint>,
    lines: Vec<PlotLine>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct PlotAxis {
    min: f64,
    max: f64,
    label: Text,
    ticks: Vec<f64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct PlotCurve {
    id: String,
    expr: String,
    samples: Vec<[f64; 2]>,
    domain: Option<[f64; 2]>,
    label: Text,
    tone: String,
    dashed: bool,
    term: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct PlotRegion {
    id: String,
    between: [String; 2],
    domain: Option<[f64; 2]>,
    tone: String,
    label: Text,
    term: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct PlotPoint {
    id: String,
    x: f64,
    y: f64,
    label: Text,
    drop_lines: bool,
    tone: String,
    term: String,
    align: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct PlotLine {
    id: String,
    from: [f64; 2],
    to: [f64; 2],
    arrow: String,
    dashed: bool,
    label: Text,
    tone: String,
    term: String,
}

// --- Safe pure-Rust recursive-descent math expression parser/evaluator ---

#[derive(Clone, Copy, Debug, PartialEq)]
enum TokKind {
    Eof,
    Num(f64),
    Ident,
    Plus,
    Minus,
    Mul,
    Div,
    Pow,
    LParen,
    RParen,
    Comma,
}

#[derive(Clone, Debug)]
struct Token {
    kind: TokKind,
    text: String,
    pos: usize,
}

#[derive(Clone, Copy, Debug)]
enum UnaryFn {
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sinh,
    Cosh,
    Tanh,
    Exp,
    Ln,
    Log10,
    Sqrt,
    Abs,
    Floor,
    Ceil,
    Step,
}

#[derive(Clone, Debug)]
enum Expr {
    Const(f64),
    VarX,
    Neg(Box<Expr>),
    Add(Box<Expr>, Box<Expr>),
    Sub(Box<Expr>, Box<Expr>),
    Mul(Box<Expr>, Box<Expr>),
    Div(Box<Expr>, Box<Expr>),
    Pow(Box<Expr>, Box<Expr>),
    Unary(UnaryFn, Box<Expr>),
    Min(Vec<Expr>),
    Max(Vec<Expr>),
    NormPdf(Box<Expr>, Box<Expr>, Box<Expr>),
}

impl Expr {
    fn eval(&self, x: f64) -> f64 {
        match self {
            Self::Const(v) => *v,
            Self::VarX => x,
            Self::Neg(a) => -a.eval(x),
            Self::Add(a, b) => a.eval(x) + b.eval(x),
            Self::Sub(a, b) => a.eval(x) - b.eval(x),
            Self::Mul(a, b) => a.eval(x) * b.eval(x),
            Self::Div(a, b) => a.eval(x) / b.eval(x),
            Self::Pow(a, b) => a.eval(x).powf(b.eval(x)),
            Self::Unary(op, a) => {
                let v = a.eval(x);
                match op {
                    UnaryFn::Sin => v.sin(),
                    UnaryFn::Cos => v.cos(),
                    UnaryFn::Tan => v.tan(),
                    UnaryFn::Asin => v.asin(),
                    UnaryFn::Acos => v.acos(),
                    UnaryFn::Atan => v.atan(),
                    UnaryFn::Sinh => v.sinh(),
                    UnaryFn::Cosh => v.cosh(),
                    UnaryFn::Tanh => v.tanh(),
                    UnaryFn::Exp => v.exp(),
                    UnaryFn::Ln => v.ln(),
                    UnaryFn::Log10 => v.log10(),
                    UnaryFn::Sqrt => v.sqrt(),
                    UnaryFn::Abs => v.abs(),
                    UnaryFn::Floor => v.floor(),
                    UnaryFn::Ceil => v.ceil(),
                    UnaryFn::Step => {
                        if v < 0.0 {
                            0.0
                        } else {
                            1.0
                        }
                    }
                }
            }
            Self::Min(args) => {
                let mut m = args[0].eval(x);
                for a in &args[1..] {
                    let v = a.eval(x);
                    if v < m {
                        m = v;
                    }
                }
                m
            }
            Self::Max(args) => {
                let mut m = args[0].eval(x);
                for a in &args[1..] {
                    let v = a.eval(x);
                    if v > m {
                        m = v;
                    }
                }
                m
            }
            Self::NormPdf(ax, amu, asig) => {
                let xv = ax.eval(x);
                let mu = amu.eval(x);
                let sig = asig.eval(x);
                if sig <= 0.0 {
                    return f64::NAN;
                }
                let inv_sqrt_2pi = 1.0 / (2.0 * std::f64::consts::PI).sqrt();
                let z = (xv - mu) / sig;
                (inv_sqrt_2pi / sig) * (-0.5 * z * z).exp()
            }
        }
    }
}

fn tokenize_expr(src: &str) -> Result<Vec<Token>, VisualError> {
    let mut toks = Vec::new();
    let bytes = src.as_bytes();
    let n = bytes.len();
    let mut i = 0;
    while i < n {
        let Some(ch) = src[i..].chars().next() else {
            break;
        };
        if ch.is_whitespace() {
            i += ch.len_utf8();
            continue;
        }
        let start = i;
        if bytes[i].is_ascii_digit()
            || (bytes[i] == b'.' && i + 1 < n && bytes[i + 1].is_ascii_digit())
        {
            while i < n && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i < n && bytes[i] == b'.' {
                i += 1;
                while i < n && bytes[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if i < n && (bytes[i] == b'e' || bytes[i] == b'E') {
                i += 1;
                if i < n && (bytes[i] == b'+' || bytes[i] == b'-') {
                    i += 1;
                }
                let exp_start = i;
                while i < n && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                if i == exp_start {
                    return Err(VisualError::Invalid(format!(
                        "invalid scientific notation at pos {start}"
                    )));
                }
            }
            let raw = &src[start..i];
            let val = raw.parse::<f64>().map_err(|_| {
                VisualError::Invalid(format!("invalid number {raw:?} at pos {start}"))
            })?;
            toks.push(Token {
                kind: TokKind::Num(val),
                text: raw.to_owned(),
                pos: start,
            });
        } else if ch.is_alphabetic() || ch == '_' {
            i += ch.len_utf8();
            while i < n {
                let Some(c2) = src[i..].chars().next() else {
                    break;
                };
                if c2.is_alphanumeric() || c2 == '_' {
                    i += c2.len_utf8();
                } else {
                    break;
                }
            }
            toks.push(Token {
                kind: TokKind::Ident,
                text: src[start..i].to_owned(),
                pos: start,
            });
        } else {
            let kind = match bytes[i] {
                b'+' => TokKind::Plus,
                b'-' => TokKind::Minus,
                b'*' => TokKind::Mul,
                b'/' => TokKind::Div,
                b'^' => TokKind::Pow,
                b'(' => TokKind::LParen,
                b')' => TokKind::RParen,
                b',' => TokKind::Comma,
                _ => {
                    return Err(VisualError::Invalid(format!(
                        "unexpected character {ch:?} at pos {start}"
                    )));
                }
            };
            toks.push(Token {
                kind,
                text: src[start..start + 1].to_owned(),
                pos: start,
            });
            i += 1;
        }
    }
    toks.push(Token {
        kind: TokKind::Eof,
        text: String::new(),
        pos: n,
    });
    Ok(toks)
}

struct ExprParser {
    toks: Vec<Token>,
    pos: usize,
}

impl ExprParser {
    fn peek(&self) -> &Token {
        &self.toks[self.pos]
    }

    fn next(&mut self) -> Token {
        let tok = self.toks[self.pos].clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        tok
    }

    fn parse_add_sub(&mut self) -> Result<Expr, VisualError> {
        let mut left = self.parse_mul_div()?;
        loop {
            match self.peek().kind {
                TokKind::Plus => {
                    self.next();
                    let right = self.parse_mul_div()?;
                    left = Expr::Add(Box::new(left), Box::new(right));
                }
                TokKind::Minus => {
                    self.next();
                    let right = self.parse_mul_div()?;
                    left = Expr::Sub(Box::new(left), Box::new(right));
                }
                _ => return Ok(left),
            }
        }
    }

    fn parse_mul_div(&mut self) -> Result<Expr, VisualError> {
        let mut left = self.parse_unary()?;
        loop {
            match self.peek().kind {
                TokKind::Mul => {
                    self.next();
                    let right = self.parse_unary()?;
                    left = Expr::Mul(Box::new(left), Box::new(right));
                }
                TokKind::Div => {
                    self.next();
                    let right = self.parse_unary()?;
                    left = Expr::Div(Box::new(left), Box::new(right));
                }
                _ => return Ok(left),
            }
        }
    }

    fn parse_unary(&mut self) -> Result<Expr, VisualError> {
        match self.peek().kind {
            TokKind::Plus => {
                self.next();
                self.parse_unary()
            }
            TokKind::Minus => {
                self.next();
                let sub = self.parse_unary()?;
                Ok(Expr::Neg(Box::new(sub)))
            }
            _ => self.parse_pow(),
        }
    }

    fn parse_pow(&mut self) -> Result<Expr, VisualError> {
        let base = self.parse_primary()?;
        if self.peek().kind == TokKind::Pow {
            self.next();
            // Right-associative: 2^3^2 == 2^(3^2), and 2^-3 works via parse_unary.
            let exp = self.parse_unary()?;
            return Ok(Expr::Pow(Box::new(base), Box::new(exp)));
        }
        Ok(base)
    }

    fn parse_primary(&mut self) -> Result<Expr, VisualError> {
        let t = self.peek().clone();
        match t.kind {
            TokKind::Num(v) => {
                self.next();
                Ok(Expr::Const(v))
            }
            TokKind::LParen => {
                self.next();
                let inner = self.parse_add_sub()?;
                if self.peek().kind != TokKind::RParen {
                    return Err(VisualError::Invalid(format!(
                        "expected ')' at pos {}",
                        self.peek().pos
                    )));
                }
                self.next();
                Ok(inner)
            }
            TokKind::Ident => {
                self.next();
                let name = t.text.to_ascii_lowercase();
                if self.peek().kind == TokKind::LParen {
                    return self.parse_call(&name, t.pos);
                }
                match name.as_str() {
                    "x" => Ok(Expr::VarX),
                    "pi" => Ok(Expr::Const(std::f64::consts::PI)),
                    "e" => Ok(Expr::Const(std::f64::consts::E)),
                    _ => Err(VisualError::Invalid(format!(
                        "unknown identifier {:?} at pos {}",
                        t.text, t.pos
                    ))),
                }
            }
            _ => Err(VisualError::Invalid(format!(
                "unexpected token {:?} at pos {}",
                t.text, t.pos
            ))),
        }
    }

    fn parse_call(&mut self, name: &str, pos: usize) -> Result<Expr, VisualError> {
        self.next(); // consume '('
        let mut args = Vec::new();
        if self.peek().kind != TokKind::RParen {
            loop {
                args.push(self.parse_add_sub()?);
                if self.peek().kind == TokKind::Comma {
                    self.next();
                    continue;
                }
                break;
            }
        }
        if self.peek().kind != TokKind::RParen {
            return Err(VisualError::Invalid(format!(
                "expected ')' after arguments to {name} at pos {}",
                self.peek().pos
            )));
        }
        self.next();

        let unary = |op: UnaryFn, mut args: Vec<Expr>| -> Result<Expr, VisualError> {
            if args.len() != 1 {
                return Err(VisualError::Invalid(format!(
                    "function {name} expects 1 argument, got {}",
                    args.len()
                )));
            }
            Ok(Expr::Unary(op, Box::new(args.remove(0))))
        };

        match name {
            "sin" => unary(UnaryFn::Sin, args),
            "cos" => unary(UnaryFn::Cos, args),
            "tan" => unary(UnaryFn::Tan, args),
            "asin" => unary(UnaryFn::Asin, args),
            "acos" => unary(UnaryFn::Acos, args),
            "atan" => unary(UnaryFn::Atan, args),
            "sinh" => unary(UnaryFn::Sinh, args),
            "cosh" => unary(UnaryFn::Cosh, args),
            "tanh" => unary(UnaryFn::Tanh, args),
            "exp" => unary(UnaryFn::Exp, args),
            "ln" => unary(UnaryFn::Ln, args),
            "log10" => unary(UnaryFn::Log10, args),
            "sqrt" => unary(UnaryFn::Sqrt, args),
            "abs" => unary(UnaryFn::Abs, args),
            "floor" => unary(UnaryFn::Floor, args),
            "ceil" => unary(UnaryFn::Ceil, args),
            "step" => unary(UnaryFn::Step, args),
            "min" => {
                if args.len() < 2 {
                    return Err(VisualError::Invalid(format!(
                        "function min expects at least 2 arguments, got {}",
                        args.len()
                    )));
                }
                Ok(Expr::Min(args))
            }
            "max" => {
                if args.len() < 2 {
                    return Err(VisualError::Invalid(format!(
                        "function max expects at least 2 arguments, got {}",
                        args.len()
                    )));
                }
                Ok(Expr::Max(args))
            }
            "normpdf" => {
                if args.len() != 3 {
                    return Err(VisualError::Invalid(format!(
                        "function normpdf expects 3 arguments (x, mu, sigma), got {}",
                        args.len()
                    )));
                }
                let sig = args.remove(2);
                let mu = args.remove(1);
                let xv = args.remove(0);
                Ok(Expr::NormPdf(Box::new(xv), Box::new(mu), Box::new(sig)))
            }
            _ => Err(VisualError::Invalid(format!(
                "unknown function {name:?} at pos {pos}"
            ))),
        }
    }
}

fn compile_expr(src: &str) -> Result<Expr, VisualError> {
    if src.trim().is_empty() {
        return Err(VisualError::Invalid("empty expression".to_owned()));
    }
    let toks = tokenize_expr(src)?;
    let mut parser = ExprParser { toks, pos: 0 };
    let node = parser.parse_add_sub()?;
    if parser.peek().kind != TokKind::Eof {
        return Err(VisualError::Invalid(format!(
            "unexpected token {:?} at pos {}",
            parser.peek().text,
            parser.peek().pos
        )));
    }
    Ok(node)
}

#[derive(Clone, Debug)]
enum CurveEval {
    Expr(Expr),
    Samples(Vec<[f64; 2]>),
    Const(f64),
}

impl CurveEval {
    fn eval(&self, x: f64) -> f64 {
        match self {
            Self::Expr(expr) => expr.eval(x),
            Self::Samples(samples) => eval_samples_at(samples, x),
            Self::Const(v) => *v,
        }
    }
}

fn eval_samples_at(samples: &[[f64; 2]], x: f64) -> f64 {
    if samples.is_empty() {
        return f64::NAN;
    }
    if x < samples[0][0] || x > samples[samples.len() - 1][0] {
        return f64::NAN;
    }
    for i in 0..samples.len() - 1 {
        let (x0, y0) = (samples[i][0], samples[i][1]);
        let (x1, y1) = (samples[i + 1][0], samples[i + 1][1]);
        if x >= x0 && x <= x1 {
            if x1 == x0 {
                return y0;
            }
            let t = (x - x0) / (x1 - x0);
            return y0 + t * (y1 - y0);
        }
    }
    samples[samples.len() - 1][1]
}

fn auto_ticks(min_v: f64, max_v: f64, target: usize) -> Vec<f64> {
    let span = max_v - min_v;
    if span <= 0.0 || target == 0 {
        return Vec::new();
    }
    let raw_step = span / (target as f64);
    let mag = 10.0_f64.powf(raw_step.log10().floor());
    let norm = raw_step / mag;
    let step = if norm <= 1.5 {
        mag
    } else if norm <= 3.0 {
        2.0 * mag
    } else if norm <= 7.0 {
        5.0 * mag
    } else {
        10.0 * mag
    };
    let start = (min_v / step - 1e-9).ceil() * step;
    let mut ticks = Vec::new();
    let mut v = start;
    while v <= max_v + step * 1e-9 {
        let snapped = if v.abs() < step * 1e-9 { 0.0 } else { v };
        ticks.push(snapped);
        if ticks.len() > 30 {
            break;
        }
        v += step;
    }
    ticks
}

fn trim_decimal(mut s: String) -> String {
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" { "0".to_owned() } else { s }
}

fn format_g4(v: f64) -> String {
    if !v.is_finite() {
        return v.to_string();
    }
    if v == 0.0 {
        return "0".to_owned();
    }
    let abs = v.abs();
    if (1e-4..1e4).contains(&abs) {
        let exp = abs.log10().floor() as i32;
        let dec = (3 - exp).max(0) as usize;
        trim_decimal(format!("{v:.dec$}"))
    } else {
        let exp = abs.log10().floor() as i32;
        let mant = v / 10.0_f64.powi(exp);
        let mant_s = trim_decimal(format!("{mant:.3}"));
        format!("{mant_s}e{exp:+03}")
    }
}

fn format_tick(v: f64) -> String {
    if v.abs() < 1e-9 {
        return "0".to_owned();
    }
    if (v - v.round()).abs() < 1e-6 {
        let r = v.round();
        if r == 0.0 {
            return "0".to_owned();
        }
        return format!("{r:.0}");
    }
    format_g4(v)
}

pub fn render_plot(_file_path: &Path, fig: &Fig, opts: &Options) -> Result<Vec<u8>, VisualError> {
    let spec: PlotSpec = serde_json::from_value(fig.spec.clone())
        .map_err(|e| VisualError::Invalid(format!("plot spec: {e}")))?;
    if spec.x.max <= spec.x.min {
        return Err(VisualError::Invalid(format!(
            "plot spec: x.max ({}) must be greater than x.min ({})",
            format_g4(spec.x.max),
            format_g4(spec.x.min)
        )));
    }
    if spec.y.max <= spec.y.min {
        return Err(VisualError::Invalid(format!(
            "plot spec: y.max ({}) must be greater than y.min ({})",
            format_g4(spec.y.max),
            format_g4(spec.y.min)
        )));
    }

    let lang = if opts.lang.is_empty() {
        "en"
    } else {
        opts.lang.as_str()
    };

    // Pre-compile all curve expressions and index evaluators by curve ID.
    let mut curve_eval: HashMap<String, CurveEval> = HashMap::new();
    let mut compiled_curves: Vec<CurveEval> = Vec::with_capacity(spec.curves.len());
    for c in &spec.curves {
        let eval = if !c.expr.is_empty() {
            let expr = compile_expr(&c.expr).map_err(|e| {
                VisualError::Invalid(format!("plot curve {:?} expr {:?}: {e}", c.id, c.expr))
            })?;
            CurveEval::Expr(expr)
        } else if !c.samples.is_empty() {
            CurveEval::Samples(c.samples.clone())
        } else {
            return Err(VisualError::Invalid(format!(
                "plot curve {:?} must specify either expr or samples",
                c.id
            )));
        };
        if !c.id.is_empty() {
            curve_eval.insert(c.id.clone(), eval.clone());
        }
        compiled_curves.push(eval);
    }

    let resolve_bound = |raw_ref: &str| -> Result<CurveEval, VisualError> {
        let r = raw_ref.trim();
        if r.eq_ignore_ascii_case("xaxis") || r == "0" {
            return Ok(CurveEval::Const(0.0));
        }
        if let Some(ev) = curve_eval.get(r) {
            return Ok(ev.clone());
        }
        if let Ok(v) = r.parse::<f64>()
            && v.is_finite()
        {
            return Ok(CurveEval::Const(v));
        }
        Err(VisualError::Invalid(format!(
            "unknown region bound {raw_ref:?}"
        )))
    };

    // Validate regions up front.
    struct ResolvedRegion<'a> {
        reg: &'a PlotRegion,
        f1: CurveEval,
        f2: CurveEval,
    }
    let mut regions = Vec::with_capacity(spec.regions.len());
    for r in &spec.regions {
        let f1 = resolve_bound(&r.between[0])
            .map_err(|e| VisualError::Invalid(format!("plot region {:?}: {e}", r.id)))?;
        let f2 = resolve_bound(&r.between[1])
            .map_err(|e| VisualError::Invalid(format!("plot region {:?}: {e}", r.id)))?;
        regions.push(ResolvedRegion { reg: r, f1, f2 });
    }

    let (title, title_h) = if !fig.title.is_empty() {
        let t = fig.title.resolve(lang, "en");
        if t.trim().is_empty() {
            (String::new(), 0.0)
        } else {
            (t, 36.0)
        }
    } else {
        (String::new(), 0.0)
    };

    let width = 680.0;
    let height = 420.0 + title_h;
    let (pad_l, pad_r, pad_t, pad_b) = (64.0, 96.0, title_h + 22.0, 54.0);
    let plot_w = width - pad_l - pad_r;
    let plot_h = height - pad_t - pad_b;

    let x_span = spec.x.max - spec.x.min;
    let y_span = spec.y.max - spec.y.min;
    let to_px = |x: f64| pad_l + ((x - spec.x.min) / x_span) * plot_w;
    let to_py = |y: f64| pad_t + plot_h - ((y - spec.y.min) / y_span) * plot_h;

    let x_ticks = if spec.x.ticks.is_empty() {
        auto_ticks(spec.x.min, spec.x.max, 6)
    } else {
        spec.x.ticks.clone()
    };
    let y_ticks = if spec.y.ticks.is_empty() {
        auto_ticks(spec.y.min, spec.y.max, 6)
    } else {
        spec.y.ticks.clone()
    };

    let mut b = svg_open(width, height, "plot", true);
    b.push_str("\n<defs>\n");
    let _ = writeln!(
        b,
        r#"  <clipPath id="plot-clip"><rect x="{pad_l:.1}" y="{pad_t:.1}" width="{plot_w:.1}" height="{plot_h:.1}"/></clipPath>"#
    );
    b.push_str(
        r#"  <marker id="plot-arrow" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse"><path d="M 0 1.5 L 8.5 5 L 0 8.5 z" fill="context-stroke" stroke="none"/></marker>"#,
    );
    b.push_str("\n</defs>\n");

    if !title.is_empty() {
        let _ = writeln!(
            b,
            r#"<text x="{:.1}" y="28" text-anchor="middle" font-size="16" font-weight="600" fill="{ColorInk}"{}>{}</text>"#,
            width / 2.0,
            math_attr(&title),
            esc(&plain_math_fallback(&title))
        );
    }

    // Plot area subtle background.
    let _ = writeln!(
        b,
        r#"<rect x="{pad_l:.1}" y="{pad_t:.1}" width="{plot_w:.1}" height="{plot_h:.1}" fill="{ColorSurface}" stroke="{ColorRule}" stroke-width="1"/>"#
    );

    // Grid lines.
    if spec.grid {
        b.push_str("<g>\n");
        for &tx in &x_ticks {
            if tx < spec.x.min || tx > spec.x.max {
                continue;
            }
            let px = to_px(tx);
            let _ = writeln!(
                b,
                r#"  <line x1="{px:.1}" y1="{pad_t:.1}" x2="{px:.1}" y2="{:.1}" stroke="{ColorRule}" stroke-width="1"/>"#,
                pad_t + plot_h
            );
        }
        for &ty in &y_ticks {
            if ty < spec.y.min || ty > spec.y.max {
                continue;
            }
            let py = to_py(ty);
            let _ = writeln!(
                b,
                r#"  <line x1="{pad_l:.1}" y1="{py:.1}" x2="{:.1}" y2="{py:.1}" stroke="{ColorRule}" stroke-width="1"/>"#,
                pad_l + plot_w
            );
        }
        b.push_str("</g>\n");
    }

    // Region names are drawn last: a guide line must not cross them out.
    let mut region_names = String::new();
    // Shaded regions (clipped to plot area).
    for (i, rr) in regions.iter().enumerate() {
        let r = rr.reg;
        let (d_min, d_max) = r.domain.map_or((spec.x.min, spec.x.max), |d| (d[0], d[1]));
        if d_max <= d_min {
            continue;
        }
        let steps = 120;
        let mut upper = Vec::with_capacity(steps + 1);
        let mut lower = Vec::with_capacity(steps + 1);
        let mut sum_x = 0.0;
        let mut sum_y = 0.0;
        let mut count = 0.0;
        for s in 0..=steps {
            let xv = if s == steps {
                d_max
            } else {
                d_min + (d_max - d_min) * (s as f64) / (steps as f64)
            };
            let y1 = rr.f1.eval(xv);
            let y2 = rr.f2.eval(xv);
            if !y1.is_finite() || !y2.is_finite() {
                continue;
            }
            let px = to_px(xv);
            upper.push([px, to_py(y1)]);
            lower.push([px, to_py(y2)]);
            sum_x += px;
            sum_y += to_py((y1 + y2) / 2.0);
            count += 1.0;
        }
        if upper.len() < 2 {
            continue;
        }
        let mut path_d = String::new();
        let _ = write!(path_d, "M {:.1} {:.1}", upper[0][0], upper[0][1]);
        for pt in &upper[1..] {
            let _ = write!(path_d, " L {:.1} {:.1}", pt[0], pt[1]);
        }
        for pt in lower.iter().rev() {
            let _ = write!(path_d, " L {:.1} {:.1}", pt[0], pt[1]);
        }
        path_d.push_str(" Z");

        let reg_id = if r.id.is_empty() {
            format!("region-{i}")
        } else {
            r.id.clone()
        };
        let tone_name = if r.tone.is_empty() { "focus" } else { &r.tone };
        let st = tone(tone_name);
        let term = term_for(fig, &reg_id, &r.term);

        let _ = writeln!(b, "<g{}>", semantic_attrs("", &reg_id, &term, ""));
        let _ = writeln!(
            b,
            r#"  <path d="{path_d}" fill="{}" fill-opacity="0.7" stroke="{}" stroke-opacity="0.4" stroke-width="1" clip-path="url(#plot-clip)"/>"#,
            st.fill, st.stroke
        );
        let lbl = resolve_label(fig, &reg_id, &r.label, lang);
        if !lbl.is_empty() && lbl != reg_id && count > 0.0 {
            let cx = sum_x / count;
            let cy = sum_y / count;
            let _ = writeln!(
                region_names,
                r#"<text x="{cx:.1}" y="{:.1}" text-anchor="middle" font-size="11.5" font-weight="600" fill="{}"{HALO_ATTR}{}>{}</text>"#,
                cy + 4.0,
                st.stroke,
                semantic_attrs(&reg_id, "", &term, &lbl),
                esc(&plain_math_fallback(&lbl))
            );
        }
        b.push_str("</g>\n");
    }

    // Axes (x=0 and y=0 if inside range, else bottom/left edges).
    let x_axis_y = if spec.y.min < 0.0 && spec.y.max > 0.0 {
        to_py(0.0)
    } else {
        pad_t + plot_h
    };
    let y_axis_x = if spec.x.min < 0.0 && spec.x.max > 0.0 {
        to_px(0.0)
    } else {
        pad_l
    };
    let _ = writeln!(
        b,
        r#"<line x1="{pad_l:.1}" y1="{x_axis_y:.1}" x2="{:.1}" y2="{x_axis_y:.1}" stroke="{ColorInk}" stroke-width="1.5"/>"#,
        pad_l + plot_w
    );
    let _ = writeln!(
        b,
        r#"<line x1="{y_axis_x:.1}" y1="{pad_t:.1}" x2="{y_axis_x:.1}" y2="{:.1}" stroke="{ColorInk}" stroke-width="1.5"/>"#,
        pad_t + plot_h
    );

    // X ticks & labels.
    for &tx in &x_ticks {
        if tx < spec.x.min - 1e-9 || tx > spec.x.max + 1e-9 {
            continue;
        }
        let px = to_px(tx);
        let _ = writeln!(
            b,
            r#"<line x1="{px:.1}" y1="{:.1}" x2="{px:.1}" y2="{:.1}" stroke="{ColorInk2}" stroke-width="1"/>"#,
            pad_t + plot_h,
            pad_t + plot_h + 5.0
        );
        let _ = writeln!(
            b,
            r#"<text x="{px:.1}" y="{:.1}" text-anchor="middle" font-size="11" fill="{ColorMuted}">{}</text>"#,
            pad_t + plot_h + 18.0,
            format_tick(tx)
        );
    }

    // Y ticks & labels.
    for &ty in &y_ticks {
        if ty < spec.y.min - 1e-9 || ty > spec.y.max + 1e-9 {
            continue;
        }
        let py = to_py(ty);
        let _ = writeln!(
            b,
            r#"<line x1="{:.1}" y1="{py:.1}" x2="{pad_l:.1}" y2="{py:.1}" stroke="{ColorInk2}" stroke-width="1"/>"#,
            pad_l - 5.0
        );
        let _ = writeln!(
            b,
            r#"<text x="{:.1}" y="{:.1}" text-anchor="end" font-size="11" fill="{ColorMuted}">{}</text>"#,
            pad_l - 9.0,
            py + 4.0,
            format_tick(ty)
        );
    }

    // Axis labels.
    if !spec.x.label.is_empty() {
        let xl = spec.x.label.resolve(lang, "en");
        let _ = writeln!(
            b,
            r#"<text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="12.5" font-weight="600" fill="{ColorInk}"{}>{}</text>"#,
            pad_l + plot_w / 2.0,
            height - 12.0,
            semantic_attrs("x-axis", "", "", &xl),
            esc(&plain_math_fallback(&xl))
        );
    }
    if !spec.y.label.is_empty() {
        let yl = spec.y.label.resolve(lang, "en");
        let _ = writeln!(
            b,
            r#"<text x="18" y="{:.1}" text-anchor="middle" font-size="12.5" font-weight="600" fill="{ColorInk}" transform="rotate(-90 18 {:.1})"{}>{}</text>"#,
            pad_t + plot_h / 2.0,
            pad_t + plot_h / 2.0,
            semantic_attrs("y-axis", "", "", &yl),
            esc(&plain_math_fallback(&yl))
        );
    }

    // Curves (sampled ~200 points, skipping NaN/Inf/discontinuities).
    const SAMPLE_COUNT: usize = 200;
    let y_clip_pad = y_span * 1.5;
    let jump_limit = y_span * 1.2;

    let mut occupied: Vec<RectBox> = Vec::new();
    let mut curve_samples: Vec<[f64; 2]> = Vec::new();

    for (i, c) in spec.curves.iter().enumerate() {
        let cid = if c.id.is_empty() {
            format!("curve-{i}")
        } else {
            c.id.clone()
        };
        let cat_name = format!("cat-{}", (i % 6) + 1);
        let tone_name = if c.tone.is_empty() {
            cat_name.as_str()
        } else {
            &c.tone
        };
        let st = tone(tone_name);
        let term = term_for(fig, &cid, &c.term);

        let pts: Vec<[f64; 2]> = if !c.samples.is_empty() && c.expr.is_empty() {
            c.samples.clone()
        } else {
            let (d_min, d_max) = c.domain.map_or((spec.x.min, spec.x.max), |d| (d[0], d[1]));
            let eval = &compiled_curves[i];
            let mut sampled = Vec::with_capacity(SAMPLE_COUNT + 1);
            for s in 0..=SAMPLE_COUNT {
                let xv = if s == SAMPLE_COUNT {
                    d_max
                } else {
                    d_min + (d_max - d_min) * (s as f64) / (SAMPLE_COUNT as f64)
                };
                sampled.push([xv, eval.eval(xv)]);
            }
            sampled
        };

        let mut path_d = String::new();
        let mut pen_down = false;
        let mut prev_y = 0.0;
        let mut last_in_x = 0.0;
        let mut last_in_y = 0.0;
        let mut has_last_in = false;

        for (idx, pt) in pts.iter().enumerate() {
            let (xv, yv) = (pt[0], pt[1]);
            if !yv.is_finite() || yv < spec.y.min - y_clip_pad || yv > spec.y.max + y_clip_pad {
                pen_down = false;
                continue;
            }
            if pen_down && (yv - prev_y).abs() > jump_limit {
                pen_down = false;
            }
            let px = to_px(xv);
            let py = to_py(yv);
            if !pen_down {
                let _ = write!(path_d, "M {px:.1} {py:.1} ");
                pen_down = true;
            } else {
                let _ = write!(path_d, "L {px:.1} {py:.1} ");
            }
            prev_y = yv;
            if xv >= spec.x.min && xv <= spec.x.max && yv >= spec.y.min && yv <= spec.y.max {
                last_in_x = px;
                last_in_y = py;
                has_last_in = true;
                if pts.len() <= 40 || idx % 4 == 0 {
                    curve_samples.push([px, py]);
                }
            }
        }

        let dash_attr = if c.dashed {
            r#" stroke-dasharray="6,4""#
        } else {
            ""
        };
        let _ = writeln!(b, "<g{}>", semantic_attrs("", &cid, &term, ""));
        if !path_d.is_empty() {
            let _ = writeln!(
                b,
                r#"  <path d="{}" fill="none" stroke="{}" stroke-width="2.2"{dash_attr} clip-path="url(#plot-clip)"/>"#,
                path_d.trim(),
                st.stroke
            );
        }
        let lbl = resolve_label(fig, &cid, &c.label, lang);
        if !lbl.is_empty() && lbl != cid && has_last_in {
            let plain = plain_math_fallback(&lbl);
            let lw = (plain.chars().count() as f64) * 11.5 * 0.57 + 6.0;
            let mut lx = (last_in_x + 6.0).min(pad_l + plot_w + 6.0);
            let mut anchor = "start";
            if lx + lw > width - 6.0 {
                lx = (last_in_x - 6.0).min(width - 8.0);
                anchor = "end";
            }
            let ly = (last_in_y + 4.0)
                .max(pad_t + 12.0)
                .min(pad_t + plot_h - 6.0);
            let bx0 = if anchor == "end" { lx - lw } else { lx };
            occupied.push(RectBox {
                x0: bx0,
                y0: ly - 11.0,
                x1: bx0 + lw,
                y1: ly + 3.0,
            });
            let _ = writeln!(
                b,
                r#"  <text x="{lx:.1}" y="{ly:.1}" text-anchor="{anchor}" font-size="11.5" font-weight="600" fill="{}"{HALO_ATTR}{}>{}</text>"#,
                st.stroke,
                semantic_attrs(&cid, "", &term, &lbl),
                esc(&plain)
            );
        }
        b.push_str("</g>\n");
    }

    // Annotated lines / vectors.
    for (i, ln) in spec.lines.iter().enumerate() {
        let lid = if ln.id.is_empty() {
            format!("line-{i}")
        } else {
            ln.id.clone()
        };
        let tone_name = if ln.tone.is_empty() {
            "muted"
        } else {
            &ln.tone
        };
        let st = tone(tone_name);
        let term = term_for(fig, &lid, &ln.term);

        let (x1, y1) = (to_px(ln.from[0]), to_py(ln.from[1]));
        let (x2, y2) = (to_px(ln.to[0]), to_py(ln.to[1]));
        let mut extra = String::new();
        if ln.dashed {
            extra.push_str(r#" stroke-dasharray="5,4""#);
        }
        match ln.arrow.trim().to_ascii_lowercase().as_str() {
            "end" => extra.push_str(r#" marker-end="url(#plot-arrow)""#),
            "both" => {
                extra.push_str(r#" marker-start="url(#plot-arrow)" marker-end="url(#plot-arrow)""#)
            }
            _ => {}
        }
        let _ = writeln!(b, "<g{}>", semantic_attrs("", &lid, &term, ""));
        let _ = writeln!(
            b,
            r#"  <line x1="{x1:.1}" y1="{y1:.1}" x2="{x2:.1}" y2="{y2:.1}" stroke="{}" stroke-width="1.8"{extra}/>"#,
            st.stroke
        );
        let lbl = resolve_label(fig, &lid, &ln.label, lang);
        if !lbl.is_empty() && lbl != lid {
            let (mx, my) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
            let plain = plain_math_fallback(&lbl);
            let lw = (plain.chars().count() as f64) * 11.0 * 0.57 + 6.0;
            let (lx, anchor) = if mx + 6.0 + lw > width - 6.0 {
                (mx - 6.0, "end")
            } else {
                (mx + 6.0, "start")
            };
            let bx0 = if anchor == "end" { lx - lw } else { lx };
            occupied.push(RectBox {
                x0: bx0,
                y0: my - 8.0,
                x1: bx0 + lw,
                y1: my + 6.0,
            });
            let _ = writeln!(
                b,
                r#"  <text x="{lx:.1}" y="{:.1}" text-anchor="{anchor}" font-size="11" font-weight="600" fill="{}"{HALO_ATTR}{}>{}</text>"#,
                my + 4.0,
                st.stroke,
                semantic_attrs(&lid, "", &term, &lbl),
                esc(&plain)
            );
        }
        b.push_str("</g>\n");
    }

    // Collect all point dots first so labels avoid covering neighboring points.
    let point_dots: Vec<[f64; 2]> = spec
        .points
        .iter()
        .map(|pt| [to_px(pt.x), to_py(pt.y)])
        .collect();
    let dot_obstacles: Vec<RectBox> = point_dots
        .iter()
        .map(|&[dx, dy]| RectBox {
            x0: dx - 1.5,
            y0: dy - 1.5,
            x1: dx + 1.5,
            y1: dy + 1.5,
        })
        .collect();
    let label_bounds = RectBox {
        x0: pad_l + 4.0,
        y0: pad_t + 4.0,
        x1: width - 8.0,
        y1: pad_t + plot_h - 4.0,
    };

    // Annotated points & optional drop lines with collision-aware label placement.
    for (i, pt) in spec.points.iter().enumerate() {
        let pid = if pt.id.is_empty() {
            format!("point-{i}")
        } else {
            pt.id.clone()
        };
        let tone_name = if pt.tone.is_empty() {
            "focus"
        } else {
            &pt.tone
        };
        let st = tone(tone_name);
        let term = term_for(fig, &pid, &pt.term);
        let [px, py] = point_dots[i];

        let _ = writeln!(b, "<g{}>", semantic_attrs("", &pid, &term, ""));
        if pt.drop_lines {
            let _ = writeln!(
                b,
                r#"  <line x1="{px:.1}" y1="{py:.1}" x2="{px:.1}" y2="{x_axis_y:.1}" stroke="{ColorMuted}" stroke-width="1" stroke-dasharray="4,3"/>"#
            );
            let _ = writeln!(
                b,
                r#"  <line x1="{px:.1}" y1="{py:.1}" x2="{y_axis_x:.1}" y2="{py:.1}" stroke="{ColorMuted}" stroke-width="1" stroke-dasharray="4,3"/>"#
            );
        }
        let _ = writeln!(
            b,
            r#"  <circle cx="{px:.1}" cy="{py:.1}" r="4.5" fill="{ColorBG}" stroke="{}" stroke-width="2"/>"#,
            st.stroke
        );

        let lbl = resolve_label(fig, &pid, &pt.label, lang);
        if !lbl.is_empty() && lbl != pid {
            let plain = plain_math_fallback(&lbl);
            // Offset candidate Y by -4.0 from SVG baseline to match centered text_rect boxes.
            let cands: Vec<LabelCandidate> = match pt.align.trim().to_ascii_lowercase().as_str() {
                "left" => vec![
                    LabelCandidate {
                        x: px - 9.0,
                        y: py,
                        anchor: "end",
                        pen: 0.0,
                    },
                    LabelCandidate {
                        x: px - 9.0,
                        y: py - 12.0,
                        anchor: "end",
                        pen: 4.0,
                    },
                    LabelCandidate {
                        x: px - 9.0,
                        y: py + 14.0,
                        anchor: "end",
                        pen: 6.0,
                    },
                ],
                "right" => vec![
                    LabelCandidate {
                        x: px + 9.0,
                        y: py,
                        anchor: "start",
                        pen: 0.0,
                    },
                    LabelCandidate {
                        x: px + 9.0,
                        y: py - 12.0,
                        anchor: "start",
                        pen: 4.0,
                    },
                    LabelCandidate {
                        x: px + 9.0,
                        y: py + 14.0,
                        anchor: "start",
                        pen: 6.0,
                    },
                ],
                "above" => vec![
                    LabelCandidate {
                        x: px,
                        y: py - 15.0,
                        anchor: "middle",
                        pen: 0.0,
                    },
                    LabelCandidate {
                        x: px + 8.0,
                        y: py - 14.0,
                        anchor: "start",
                        pen: 4.0,
                    },
                    LabelCandidate {
                        x: px - 8.0,
                        y: py - 14.0,
                        anchor: "end",
                        pen: 4.0,
                    },
                ],
                "below" => vec![
                    LabelCandidate {
                        x: px,
                        y: py + 14.0,
                        anchor: "middle",
                        pen: 0.0,
                    },
                    LabelCandidate {
                        x: px + 8.0,
                        y: py + 14.0,
                        anchor: "start",
                        pen: 4.0,
                    },
                    LabelCandidate {
                        x: px - 8.0,
                        y: py + 14.0,
                        anchor: "end",
                        pen: 4.0,
                    },
                ],
                _ => {
                    let raw = vec![
                        LabelCandidate {
                            x: px + 9.0,
                            y: py - 12.0,
                            anchor: "start",
                            pen: 0.0,
                        },
                        LabelCandidate {
                            x: px - 9.0,
                            y: py - 12.0,
                            anchor: "end",
                            pen: 3.0,
                        },
                        LabelCandidate {
                            x: px,
                            y: py - 16.0,
                            anchor: "middle",
                            pen: 4.0,
                        },
                        LabelCandidate {
                            x: px + 9.0,
                            y: py + 12.0,
                            anchor: "start",
                            pen: 6.0,
                        },
                        LabelCandidate {
                            x: px - 9.0,
                            y: py + 12.0,
                            anchor: "end",
                            pen: 8.0,
                        },
                        LabelCandidate {
                            x: px,
                            y: py + 15.0,
                            anchor: "middle",
                            pen: 10.0,
                        },
                        LabelCandidate {
                            x: px + 10.0,
                            y: py,
                            anchor: "start",
                            pen: 12.0,
                        },
                        LabelCandidate {
                            x: px - 10.0,
                            y: py,
                            anchor: "end",
                            pen: 12.0,
                        },
                        LabelCandidate {
                            x: px + 12.0,
                            y: py - 28.0,
                            anchor: "start",
                            pen: 22.0,
                        },
                        LabelCandidate {
                            x: px - 12.0,
                            y: py - 28.0,
                            anchor: "end",
                            pen: 24.0,
                        },
                        LabelCandidate {
                            x: px,
                            y: py - 32.0,
                            anchor: "middle",
                            pen: 26.0,
                        },
                        LabelCandidate {
                            x: px,
                            y: py + 28.0,
                            anchor: "middle",
                            pen: 30.0,
                        },
                    ];
                    // Prefer candidates that don't sit directly on sampled curves.
                    raw.into_iter()
                        .map(|mut c| {
                            let b = super::layout::text_rect(c.x, c.y, &lbl, 11.5, c.anchor);
                            for &[sx, sy] in &curve_samples {
                                if sx >= b.x0 && sx <= b.x1 && sy >= b.y0 && sy <= b.y1 {
                                    c.pen += 45.0;
                                }
                            }
                            c
                        })
                        .collect()
                }
            };

            let (best, best_box) = place_label_2d(
                &cands,
                &lbl,
                11.5,
                &occupied,
                &dot_obstacles,
                label_bounds,
                3.0,
            );
            occupied.push(best_box);

            let nearest_x = px.clamp(best_box.x0, best_box.x1);
            let nearest_y = py.clamp(best_box.y0, best_box.y1);
            if (nearest_x - px).hypot(nearest_y - py) > 15.0 {
                let _ = writeln!(
                    b,
                    r#"  <line x1="{px:.1}" y1="{py:.1}" x2="{nearest_x:.1}" y2="{nearest_y:.1}" stroke="{ColorMuted}" stroke-width="1" stroke-opacity="0.65"/>"#
                );
            }
            let _ = writeln!(
                b,
                r#"  <text x="{:.1}" y="{:.1}" text-anchor="{}" font-size="11.5" font-weight="600" fill="{ColorInk}"{HALO_ATTR}{}>{}</text>"#,
                best.x,
                best.y + 4.0,
                best.anchor,
                semantic_attrs(&pid, "", &term, &lbl),
                esc(&plain)
            );
        }
        b.push_str("</g>\n");
    }

    b.push_str(&region_names);
    b.push_str("</svg>\n");
    Ok(b.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::super::envelope::parse_fig;
    use super::super::quality::analyze_svg;
    use super::*;

    #[test]
    fn compile_expr_evaluates_math() {
        let cases = [
            ("2 + 3 * 4", 0.0, 14.0),
            ("(2 + 3) * 4", 0.0, 20.0),
            ("2^3^2", 0.0, 512.0),
            ("-x^2", 3.0, -9.0),
            ("1.5e-2 * 100", 0.0, 1.5),
            ("sin(pi/2) + cos(0)", 0.0, 2.0),
            ("ln(e^3)", 0.0, 3.0),
            ("log10(1000)", 0.0, 3.0),
            ("sqrt(16) + abs(-5)", 0.0, 9.0),
            ("floor(2.9) + ceil(2.1)", 0.0, 5.0),
            ("min(10, x, 3) + max(1, x, 4)", 2.0, 6.0),
            ("step(-0.5)", 0.0, 0.0),
            ("step(0)", 0.0, 1.0),
            ("step(2.5)", 0.0, 1.0),
            (
                "normpdf(0, 0, 1)",
                0.0,
                1.0 / (2.0 * std::f64::consts::PI).sqrt(),
            ),
            ("sinh(0) + cosh(0) + tanh(0)", 0.0, 1.0),
            ("asin(0) + acos(1) + atan(0)", 0.0, 0.0),
            ("exp(0)", 0.0, 1.0),
        ];
        for (expr, x, want) in cases {
            let compiled = compile_expr(expr).unwrap();
            let got = compiled.eval(x);
            assert!(
                (got - want).abs() <= 1e-9,
                "eval({expr}, {x}) = {got}, want {want}"
            );
        }
    }

    #[test]
    fn compile_expr_rejects_invalid_expressions() {
        for bad in [
            "",
            "2 + * 3",
            "(1 + 2",
            "1 + 2)",
            "foo + 1",
            "unknownFn(x)",
            "sin(1, 2)",
            "normpdf(x, 0)",
            "1e+",
            "2 @ 3",
        ] {
            assert!(compile_expr(bad).is_err(), "expected error for {bad:?}");
        }
    }

    #[test]
    fn plot_economics_tax_dwl_and_bilingual() {
        let src = r#"{
            "version": 1,
            "engine": "plot",
            "title": {"en": "Per-unit tax & DWL", "fr": "Taxe unitaire et perte sèche"},
            "spec": {
                "x": {"min": 0, "max": 10, "label": {"en": "Quantity $Q$", "fr": "Quantité $Q$"}, "ticks": [0, 4, 6, 10]},
                "y": {"min": 0, "max": 12, "label": {"en": "Price $P$", "fr": "Prix $P$"}, "ticks": [0, 4, 6, 8, 12]},
                "grid": true,
                "curves": [
                    {"id": "demand", "expr": "12 - x", "domain": [0, 10], "label": {"en": "Demand $D$", "fr": "Demande $D$"}, "tone": "cat-1"},
                    {"id": "supply", "expr": "x", "domain": [0, 10], "label": {"en": "Supply $S$", "fr": "Offre $S$"}, "tone": "cat-2"},
                    {"id": "supply_tax", "expr": "x + 4", "domain": [0, 8], "label": {"en": "$S + t$", "fr": "$S + t$"}, "tone": "warn", "dashed": true}
                ],
                "regions": [
                    {"id": "dwl", "between": ["demand", "supply"], "domain": [4, 6], "tone": "bad", "label": {"en": "DWL", "fr": "Perte sèche"}, "term": "deadweight-loss"}
                ],
                "points": [
                    {"id": "eq0", "x": 6, "y": 6, "label": {"en": "$E_0$", "fr": "$E_0$"}, "drop_lines": true},
                    {"id": "eq1", "x": 4, "y": 8, "label": {"en": "$E_1$", "fr": "$E_1$"}, "drop_lines": true, "tone": "focus"}
                ],
                "lines": [
                    {"id": "tax_wedge", "from": [4, 4], "to": [4, 8], "arrow": "both", "label": {"en": "Tax $t$", "fr": "Taxe $t$"}, "tone": "warn"}
                ]
            }
        }"#;
        let fig = parse_fig(src.as_bytes()).unwrap();

        let svg_en = String::from_utf8(
            render_plot(
                Path::new("tax.fig.json"),
                &fig,
                &Options {
                    lang: "en".to_owned(),
                    primary_language: "en".to_owned(),
                },
            )
            .unwrap(),
        )
        .unwrap();
        for want in [
            r#"data-carrel-engine="plot""#,
            r#"data-carrel-theme="adaptive""#,
            r#"<clipPath id="plot-clip">"#,
            r#"data-region="dwl""#,
            r#"data-label-id="dwl""#,
            r#"data-term="deadweight-loss""#,
            r#"data-math="Demand $D$""#,
            r#"marker-start="url(#plot-arrow)""#,
            r#"marker-end="url(#plot-arrow)""#,
            r#"stroke-dasharray="6,4""#,
        ] {
            assert!(svg_en.contains(want), "EN plot SVG missing {want}");
        }

        let svg_fr = String::from_utf8(
            render_plot(
                Path::new("tax.fig.json"),
                &fig,
                &Options {
                    lang: "fr".to_owned(),
                    primary_language: "fr".to_owned(),
                },
            )
            .unwrap(),
        )
        .unwrap();
        for want in [
            "Taxe unitaire et perte sèche",
            "Perte sèche",
            "Quantité Q",
            "Demande D",
        ] {
            assert!(svg_fr.contains(want), "FR plot SVG missing {want}");
        }
    }

    #[test]
    fn plot_discontinuity_and_samples() {
        let src = br#"{
            "version": 1,
            "engine": "plot",
            "spec": {
                "x": {"min": -4, "max": 4},
                "y": {"min": -5, "max": 5},
                "curves": [
                    {"id": "inv", "expr": "1 / x", "label": {"en": "1/x"}},
                    {"id": "emp", "samples": [[-3, -1], [0, 1], [3, 2]], "label": {"en": "Empirical"}}
                ],
                "regions": [
                    {"id": "tail", "between": ["emp", "xaxis"], "domain": [0, 3], "tone": "ok"}
                ]
            }
        }"#;
        let fig = parse_fig(src).unwrap();
        let svg = String::from_utf8(
            render_plot(Path::new("inv.fig.json"), &fig, &Options::default()).unwrap(),
        )
        .unwrap();
        assert!(!svg.contains("NaN"));
        assert!(!svg.contains("Inf"));
        assert!(svg.matches("M ").count() >= 3);
    }

    #[test]
    fn plot_validation_errors_and_no_right_edge_clipping() {
        for (src, want) in [
            (
                r#"{"version":1,"engine":"plot","spec":{"x":{"min":10,"max":5},"y":{"min":0,"max":10}}}"#,
                "x.max",
            ),
            (
                r#"{"version":1,"engine":"plot","spec":{"x":{"min":0,"max":10},"y":{"min":0,"max":10},"curves":[{"id":"c","expr":"badfn(x)"}]}}"#,
                "unknown function",
            ),
            (
                r#"{"version":1,"engine":"plot","spec":{"x":{"min":0,"max":10},"y":{"min":0,"max":10},"regions":[{"id":"r","between":["missing","0"]}]}}"#,
                "unknown region bound",
            ),
        ] {
            let fig = parse_fig(src.as_bytes()).unwrap();
            let err = render_plot(Path::new("bad.fig.json"), &fig, &Options::default())
                .unwrap_err()
                .to_string();
            assert!(err.contains(want), "expected {want} in {err}");
        }

        let profile_src = r#"{
            "version": 1,
            "engine": "plot",
            "title": {"en": "Elevation profile"},
            "spec": {
                "x": {"min": 1, "max": 14.5, "label": {"en": "Latitude"}},
                "y": {"min": 0, "max": 4500, "label": {"en": "Elevation (m)"}},
                "grid": true,
                "curves": [
                    {"id": "profile", "samples": [[2.2, 0], [3.9, 750], [7.3, 1100], [9.3, 210], [13.0, 280]], "tone": "cat-1"}
                ],
                "points": [
                    {"id": "pt-adamawa", "x": 7.3, "y": 1100, "label": {"en": "Adamawa (1,000-1,100 m)"}},
                    {"id": "pt-mandara", "x": 10.8, "y": 1200, "label": {"en": "Mandara Mts (>1,100 m)"}},
                    {"id": "pt-chad", "x": 13.0, "y": 280, "label": {"en": "Lake Chad (~280 m)"}}
                ]
            }
        }"#;
        let fig = parse_fig(profile_src.as_bytes()).unwrap();
        let svg_bytes =
            render_plot(Path::new("profile.fig.json"), &fig, &Options::default()).unwrap();
        let svg = String::from_utf8(svg_bytes.clone()).unwrap();
        assert!(svg.contains(r#"paint-order="stroke""#));
        let metrics = analyze_svg(&svg_bytes, "plot", profile_src);
        for w in metrics.warnings {
            assert!(
                !w.to_ascii_lowercase().contains("clipping"),
                "unexpected clipping warning: {w}"
            );
        }
    }
}
