//! Line Kubai icon set: SF-Symbols-inspired icons on a 24×24 grid with
//! optical stroke scaling, four visual variants (`Outline`, `LineDuo`, `Fill`,
//! `SolidTint`), the pure-Rust continuous Style Engine (`0..=100` Round-to-Sharp
//! slider and 4-axis `LineShape`), and native spring/keyframe hover animations.

use std::{
    collections::HashMap,
    f64::consts::{PI, TAU},
    fmt::Write as _,
};
#[cfg(feature = "data")]
use std::sync::OnceLock;

use serde::Deserialize;

use crate::{
    BadgeColor, Rgb,
    color::{mix, to_hex},
    line_style::{
        geom::FitTransform,
        pipeline::{PreparedArea, PreparedCut, PreparedLayer, PreparedSnap, prepare_snap_cached},
        recipe::IconRecipe,
        round3, round4,
    },
    svg_path::{fmt_num, path_center, path_length, push_num, scale_path},
};

fn fmt_num4(v: f64) -> String {
    let r = round4(v);
    let mut s = format!("{r:.4}");
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    s
}
#[cfg(feature = "data")]
use crate::inflate;

pub use crate::line_style::{LineCap, LinePreset, LineShape, STYLE_ENGINE_VERSION};

#[cfg(feature = "data")]
#[rustfmt::skip]
#[path = "line_catalog.rs"]
mod catalog;

#[cfg(feature = "data")]
pub use catalog::{ALL_ICONS, Icon};

const SVG_OPEN: &str =
    "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" width=\"96\" height=\"96\" fill=\"none\">";
const SVG_CLOSE: &str = "</svg>";
const MASK_BOX: &str =
    "maskUnits=\"userSpaceOnUse\" x=\"-6\" y=\"-6\" width=\"36\" height=\"36\"><rect x=\"-6\" y=\"-6\" width=\"36\" height=\"36\" fill=\"#fff\"/>";

const SEG_MS: f64 = 150.0;
const HOME_SEC: f64 = 0.42;

/// Visual treatment for a Kubai Line icon.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Variant {
    /// Crisp single-colour strokes.
    #[default]
    Outline,
    /// Secondary inner details rendered in a lighter tone behind primary strokes.
    LineDuo,
    /// Closed shells filled solid with inner marks knocked out.
    Fill,
    /// Primary strokes over softly tinted fill regions.
    SolidTint,
}

impl Variant {
    /// Parses a string variant name (`"outline"`, `"line-duo"`, `"fill"`, `"solid-tint"`).
    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "outline" => Some(Self::Outline),
            "line-duo" | "lineduo" => Some(Self::LineDuo),
            "fill" => Some(Self::Fill),
            "solid-tint" | "solidtint" => Some(Self::SolidTint),
            _ => None,
        }
    }

    /// Upstream string identifier for this variant.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Outline => "outline",
            Self::LineDuo => "line-duo",
            Self::Fill => "fill",
            Self::SolidTint => "solid-tint",
        }
    }
}

/// Styling options for rendering a Kubai Line icon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IconStyle {
    /// Primary stroke/fill ink colour.
    pub color: Rgb,
    /// Surface background that `LineDuo` (42%) and `SolidTint` (20%) mix toward.
    pub background: Rgb,
    /// Stroke width on the 24×24 grid (any positive value; default `2.0`).
    pub stroke_width: f32,
    /// Visual variant (`Outline`, `LineDuo`, `Fill`, or `SolidTint`).
    pub variant: Variant,
    /// Corner badge ink override.
    pub badge: BadgeColor,
    /// Geometric shape along the Round-to-Sharp style axis or custom 4-axis shape.
    pub shape: LineShape,
}

impl Default for IconStyle {
    fn default() -> Self {
        Self {
            color: Rgb::new(0x1C, 0x19, 0x17),
            background: Rgb::new(0xFF, 0xFF, 0xFF),
            stroke_width: 2.0,
            variant: Variant::Outline,
            badge: BadgeColor::Default,
            shape: LineShape::ROUND,
        }
    }
}

#[derive(Deserialize)]
struct LineRecord {
    #[serde(default)]
    fx: Vec<LineFx>,
    #[serde(default, rename = "fxFill")]
    fx_fill: Option<Vec<LineFx>>,
    #[serde(default)]
    recipe: Option<IconRecipe>,
    #[serde(default)]
    snaps: Vec<LineSnap>,
    #[serde(skip)]
    hash: u64,
}

#[derive(Deserialize)]
struct LineSnap {
    s: f64,
    #[serde(default)]
    o: Vec<LineLayer>,
    #[serde(default)]
    f: Vec<LineLayer>,
    #[serde(default)]
    areas: Vec<LineArea>,
}

#[derive(Deserialize)]
struct LineLayer {
    d: String,
    k: String,
    key: String,
    #[serde(default)]
    part: Option<String>,
    #[serde(default)]
    lit: bool,
    #[serde(default)]
    tint: bool,
    #[serde(default)]
    ghost: bool,
    #[serde(default)]
    gap: bool,
    #[serde(default)]
    occ: bool,
    #[serde(default)]
    on: Option<String>,
    #[serde(default)]
    tf: Option<String>,
    #[serde(default)]
    sc: Option<f64>,
    #[serde(default)]
    butt: bool,
    #[serde(default, rename = "cutD")]
    cut_d: Option<String>,
    #[serde(default)]
    cut: Option<LineCut>,
    #[serde(default)]
    clip: Vec<[String; 3]>,
}

#[derive(Deserialize)]
struct LineCut {
    d: String,
    w: f64,
}

#[derive(Deserialize)]
struct LineArea {
    key: String,
    d: String,
    #[serde(default)]
    tf: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct LineFx {
    pub t: String,
    #[serde(default)]
    pub on: Option<Vec<Vec<String>>>,
    #[serde(default)]
    pub o: Option<[f64; 2]>,
    #[serde(default, rename = "oBadge")]
    pub o_badge: bool,
    #[serde(default)]
    pub by: bool,
    #[serde(default)]
    pub ghost: bool,
    #[serde(default)]
    pub dir: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub axis: Option<String>,
    #[serde(default)]
    pub amp: Option<f64>,
    #[serde(default)]
    pub stagger: Option<f64>,
    #[serde(default)]
    pub ms: Option<f64>,
    #[serde(default)]
    pub deg: Option<f64>,
    #[serde(default)]
    pub hz: Option<f64>,
    #[serde(default)]
    pub z: Option<f64>,
    #[serde(default)]
    pub step: Option<f64>,
    #[serde(default)]
    pub delay: Option<f64>,
    #[serde(default, rename = "R")]
    pub radius: Option<f64>,
    #[serde(default)]
    pub dip: Option<f64>,
    #[serde(default)]
    pub turns: Option<f64>,
    #[serde(default)]
    pub x0: Option<f64>,
    #[serde(default)]
    pub x1: Option<f64>,
    #[serde(default)]
    pub y0: Option<f64>,
    #[serde(default)]
    pub y1: Option<f64>,
    #[serde(default)]
    pub hold: Option<f64>,
    #[serde(default)]
    pub at: Option<Vec<f64>>,
    #[serde(default)]
    pub edge: Option<[f64; 2]>,
    #[serde(default)]
    pub x: Option<Vec<f64>>,
    #[serde(default)]
    pub y: Option<Vec<f64>>,
    #[serde(default)]
    pub r: Option<Vec<f64>>,
    #[serde(default)]
    pub s: Option<Vec<f64>>,
    #[serde(default)]
    pub sx: Option<Vec<f64>>,
    #[serde(default)]
    pub sy: Option<Vec<f64>>,
    #[serde(default)]
    pub gx: Option<Vec<f64>>,
    #[serde(default)]
    pub gy: Option<Vec<f64>>,
    #[serde(default)]
    pub a: Option<Vec<f64>>,
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325_u64;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn parse_line_record(json_str: &str) -> Result<LineRecord, serde_json::Error> {
    let mut rec: LineRecord = serde_json::from_str(json_str)?;
    rec.hash = fnv1a_64(json_str.as_bytes());
    Ok(rec)
}

#[cfg(feature = "data")]
struct NdjsonIndex {
    raw: String,
    ranges: Vec<(u32, u32)>,
}

#[cfg(feature = "data")]
fn data_index() -> &'static NdjsonIndex {
    static INDEX: OnceLock<NdjsonIndex> = OnceLock::new();
    INDEX.get_or_init(|| {
        let raw = inflate(catalog::DATA);
        let mut ranges = Vec::with_capacity(ALL_ICONS.len());
        let mut start = 0usize;
        for (idx, byte) in raw.bytes().enumerate() {
            if byte == b'\n' {
                if idx > start {
                    ranges.push((start as u32, idx as u32));
                }
                start = idx + 1;
            }
        }
        if start < raw.len() {
            ranges.push((start as u32, raw.len() as u32));
        }
        debug_assert_eq!(ranges.len(), ALL_ICONS.len());
        NdjsonIndex { raw, ranges }
    })
}

#[cfg(feature = "data")]
fn load_record(icon: Icon) -> LineRecord {
    let index = data_index();
    let (start, end) = index.ranges[icon.index()];
    let slice = &index.raw[start as usize..end as usize];
    let mut rec: LineRecord =
        serde_json::from_str(slice).expect("embedded line icon record is valid JSON");
    rec.hash = (icon.index() as u64) ^ 0x9e3779b97f4a7c15;
    rec
}

fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

fn ease_out(u: f64) -> f64 {
    1.0 - (1.0 - clamp01(u)).powi(3)
}

fn in_out(u: f64) -> f64 {
    let u = clamp01(u);
    if u < 0.5 {
        4.0 * u * u * u
    } else {
        1.0 - (-2.0 * u + 2.0).powi(3) / 2.0
    }
}

fn impulse(t: f64, hz: f64, z: f64) -> f64 {
    if t <= 0.0 {
        return 0.0;
    }
    let w = TAU * hz;
    let wd = w * (1.0 - z * z).sqrt();
    let tp = (wd / (z * w)).atan() / wd;
    let peak = (-z * w * tp).exp() * (wd * tp).sin();
    ((-z * w * t).exp() * (wd * t).sin()) / peak
}

fn settle(t: f64, hz: f64, z: f64) -> f64 {
    if t <= 0.0 {
        return 1.0;
    }
    let w = TAU * hz;
    let wd = w * (1.0 - z * z).sqrt();
    (-z * w * t).exp() * ((wd * t).cos() + ((z * w) / wd) * (wd * t).sin())
}

fn sign(v: f64) -> i8 {
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct LinePose {
    pub x: f64,
    pub y: f64,
    pub r: f64,
    pub s: Option<f64>,
    pub sx: Option<f64>,
    pub sy: Option<f64>,
    pub a: Option<f64>,
    pub w: Option<f64>,
    pub gx: Option<f64>,
    pub gy: Option<f64>,
    pub clip: Option<f64>,
    pub clip_y: Option<f64>,
    pub o: Option<[f64; 2]>,
}

impl LinePose {
    pub fn merge(self, other: Self) -> Self {
        let mul = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (None, None) => None,
            (Some(v), None) | (None, Some(v)) => Some(v),
            (Some(x), Some(y)) => Some(x * y),
        };
        let min_opt = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (None, None) => None,
            (Some(v), None) | (None, Some(v)) => Some(v),
            (Some(x), Some(y)) => Some(x.min(y)),
        };
        Self {
            x: self.x + other.x,
            y: self.y + other.y,
            r: self.r + other.r,
            s: mul(self.s, other.s),
            sx: mul(self.sx, other.sx),
            sy: mul(self.sy, other.sy),
            a: mul(self.a, other.a),
            w: min_opt(self.w, other.w),
            gx: mul(self.gx, other.gx),
            gy: mul(self.gy, other.gy),
            clip: min_opt(self.clip, other.clip),
            clip_y: min_opt(self.clip_y, other.clip_y),
            o: other.o.or(self.o),
        }
    }

    pub fn same_rigid(&self, other: &Self) -> bool {
        (self.x - other.x).abs() < 1e-9
            && (self.y - other.y).abs() < 1e-9
            && (self.r - other.r).abs() < 1e-9
            && (self.s.unwrap_or(1.0) - other.s.unwrap_or(1.0)).abs() < 1e-9
            && (self.sx.unwrap_or(1.0) - other.sx.unwrap_or(1.0)).abs() < 1e-9
            && (self.sy.unwrap_or(1.0) - other.sy.unwrap_or(1.0)).abs() < 1e-9
            && self.o == other.o
    }

    pub fn transform_point(&self, p: [f64; 2], fit: Option<FitTransform>) -> [f64; 2] {
        let posed_at = |[px, py]: [f64; 2]| -> [f64; 2] {
            let [ox, oy] = self.o.unwrap_or([12.0, 12.0]);
            let s = self.s.unwrap_or(1.0);
            let u = (px - ox) * self.gx.unwrap_or(1.0) * s * self.sx.unwrap_or(1.0);
            let v = (py - oy) * self.gy.unwrap_or(1.0) * s * self.sy.unwrap_or(1.0);
            let rad = (self.r * PI) / 180.0;
            let (sn, cs) = rad.sin_cos();
            [
                u * cs - v * sn + ox + self.x,
                u * sn + v * cs + oy + self.y,
            ]
        };
        match fit {
            None => posed_at(p),
            Some(f) => {
                let [x, y] = posed_at([(p[0] - f.dx) / f.k, (p[1] - f.dy) / f.k]);
                [x * f.k + f.dx, y * f.k + f.dy]
            }
        }
    }

    fn has_transform(&self) -> bool {
        self.x.abs() > 1e-6
            || self.y.abs() > 1e-6
            || self.r.abs() > 1e-6
            || (self.s.unwrap_or(1.0) - 1.0).abs() > 1e-6
            || (self.sx.unwrap_or(1.0) - 1.0).abs() > 1e-6
            || (self.sy.unwrap_or(1.0) - 1.0).abs() > 1e-6
    }

    fn format_transform(&self, fit: Option<FitTransform>) -> String {
        let [k, dx, dy] = fit.map_or([1.0, 0.0, 0.0], |f| [f.k, f.dx, f.dy]);
        let [o0, o1] = self.o.unwrap_or([12.0, 12.0]);
        let (ox, oy) = if fit.is_some() {
            (round3(o0 * k + dx), round3(o1 * k + dy))
        } else {
            (o0, o1)
        };
        let s = self.s.unwrap_or(1.0);
        let sx = s * self.sx.unwrap_or(1.0);
        let sy = s * self.sy.unwrap_or(1.0);
        let mut out = String::with_capacity(64);
        out.push_str("translate(");
        push_num(&mut out, self.x * k + ox);
        out.push(' ');
        push_num(&mut out, self.y * k + oy);
        out.push_str(") rotate(");
        push_num(&mut out, self.r);
        out.push_str(") scale(");
        push_num(&mut out, sx);
        out.push(' ');
        push_num(&mut out, sy);
        out.push_str(") translate(");
        push_num(&mut out, -ox);
        out.push(' ');
        push_num(&mut out, -oy);
        out.push(')');
        out
    }
}

/// Direct port of `kit.mjs::motionPoses(fx, 24)` for `litClips`.
pub(crate) fn motion_poses_for_clips(fx: &[LineFx]) -> Vec<HashMap<&str, LinePose>> {
    let parts: Vec<(&LineFx, Vec<Vec<&str>>, f64)> = fx
        .iter()
        .filter(|spec| spec.on.is_some())
        .map(|spec| {
            let gs = fx_groups(spec);
            let len = fx_len(spec, gs.len());
            (spec, gs, len)
        })
        .collect();
    if parts.is_empty() {
        return Vec::new();
    }
    let span = parts.iter().map(|(_, _, l)| *l).fold(0.0_f64, f64::max);
    let n = 24usize;
    (0..n)
        .map(|k| {
            let t = (span * (k + 1) as f64) / (n + 1) as f64;
            let mut pose = HashMap::<&str, LinePose>::new();
            for (spec, gs, _) in &parts {
                for (i, grp) in gs.iter().enumerate() {
                    let mut q = fx_pose(spec, t, i, gs.len());
                    q.o = spec.o;
                    for &name in grp {
                        pose.entry(name)
                            .and_modify(|existing| *existing = existing.merge(q))
                            .or_insert(q);
                    }
                }
            }
            pose
        })
        .collect()
}

fn fx_groups(spec: &LineFx) -> Vec<Vec<&str>> {
    let Some(on) = &spec.on else {
        return vec![vec!["all"]];
    };
    let grouped = spec.by
        || matches!(
            spec.t.as_str(),
            "draw" | "variable" | "turn" | "leaf" | "scan"
        );
    if grouped {
        on.iter()
            .map(|g| g.iter().map(String::as_str).collect())
            .collect()
    } else {
        vec![on.iter().flat_map(|g| g.iter().map(String::as_str)).collect()]
    }
}

fn fx_len(spec: &LineFx, n: usize) -> f64 {
    let n_sub = n.saturating_sub(1) as f64;
    match spec.t.as_str() {
        "bounce" => {
            720.0
                + if spec.by {
                    n_sub * spec.stagger.unwrap_or(90.0)
                } else {
                    0.0
                }
        }
        "beat" => 760.0,
        "wiggle" => 1000.0 + spec.delay.unwrap_or(0.0),
        "shake" => spec.ms.unwrap_or(520.0),
        "rotate" => {
            if spec.deg.unwrap_or(360.0).abs() >= 180.0 {
                1050.0
            } else {
                820.0
            }
        }
        "flip" => 820.0 * spec.turns.unwrap_or(1.0),
        "orbit" => 700.0 * spec.turns.unwrap_or(1.0),
        "draw" => 380.0 + n_sub * spec.stagger.unwrap_or(150.0) + 40.0,
        "variable" => 120.0 + n as f64 * spec.step.unwrap_or(160.0) + 460.0,
        "from" => {
            760.0
                + spec.delay.unwrap_or(0.0)
                + if spec.by {
                    n_sub * spec.stagger.unwrap_or(80.0)
                } else {
                    0.0
                }
        }
        "keys" => {
            if let Some(ms) = spec.ms {
                ms + HOME_SEC * 1000.0
            } else {
                let k = [
                    &spec.x, &spec.y, &spec.r, &spec.s, &spec.sx, &spec.sy, &spec.gx, &spec.gy,
                    &spec.a,
                ]
                .into_iter()
                .flatten()
                .map(Vec::len)
                .max()
                .unwrap_or(1)
                .max(1);
                190.0 + (k - 1) as f64 * SEG_MS + HOME_SEC * 1000.0 + if spec.by { 70.0 } else { 0.0 }
            }
        }
        "turn" => spec.ms.unwrap_or(1100.0),
        "leaf" => spec.ms.unwrap_or(560.0) + n_sub * spec.stagger.unwrap_or(200.0),
        "scan" => 2.0 * spec.ms.unwrap_or(460.0) + spec.hold.unwrap_or(200.0) + 120.0,
        _ => 720.0,
    }
}

fn eval_keys_axis(vs: &[f64], rest: f64, home: f64, t: f64, go: f64, is_alpha: bool) -> f64 {
    if t <= 0.0 {
        return home;
    }
    let last = *vs.last().unwrap_or(&rest);
    if t < go {
        let mut pts = Vec::with_capacity(vs.len() + 1);
        pts.push(home);
        pts.extend_from_slice(vs);
        let seg = go / vs.len() as f64;
        let mut a = ((t / seg).floor() as usize).min(vs.len() - 1);
        let mut b = a + 1;
        let d = sign(pts[a + 1] - pts[a]);
        if d != 0 {
            while a > 0 && sign(pts[a] - pts[a - 1]) == d {
                a -= 1;
            }
            while b < vs.len() && sign(pts[b + 1] - pts[b]) == d {
                b += 1;
            }
        }
        let u = (t - a as f64 * seg) / ((b - a) as f64 * seg);
        let eased = if a == 0 { ease_out(u) } else { in_out(u) };
        pts[a] + (pts[b] - pts[a]) * eased
    } else if is_alpha {
        last + (home - last) * ease_out((t - go) / (HOME_SEC * 600.0))
    } else {
        rest + (last - rest) * settle((t - go) / 1000.0, 2.2, 0.55)
    }
}

fn fx_pose(spec: &LineFx, t: f64, i: usize, n: usize) -> LinePose {
    match spec.t.as_str() {
        "bounce" => {
            let u = (t
                - if spec.by {
                    i as f64 * spec.stagger.unwrap_or(90.0)
                } else {
                    0.0
                })
                / 1000.0;
            let amp = spec.amp.unwrap_or(1.6);
            let lift = impulse(u - 0.07, 1.9, 0.45);
            let pre = if u > 0.0 && u < 0.07 {
                (PI * u / 0.07).sin()
            } else {
                0.0
            };
            let land = impulse(u - 0.07, 3.8, 0.5);
            LinePose {
                y: if spec.dir.as_deref() == Some("down") {
                    amp * lift
                } else {
                    -amp * lift.max(-0.35)
                },
                sy: Some(1.0 - 0.07 * pre + 0.03 * land.max(-0.6)),
                sx: Some(1.0 + 0.04 * pre),
                ..Default::default()
            }
        }
        "beat" => {
            let b = |c: f64| {
                let u = (t - c) / 200.0;
                if u > 0.0 && u < 1.0 {
                    (PI * u).sin().powi(2)
                } else {
                    0.0
                }
            };
            let tail = impulse((t - 420.0) / 1000.0, 3.0, 0.5);
            let amp = spec.amp.unwrap_or(0.12);
            LinePose {
                s: Some(1.0 + amp * b(0.0) + amp * 0.7 * b(240.0) + 0.015 * tail.max(0.0)),
                ..Default::default()
            }
        }
        "wiggle" => {
            let u = (t - spec.delay.unwrap_or(0.0)) / 1000.0;
            if u <= 0.0 {
                return LinePose::default();
            }
            let hz = spec.hz.unwrap_or(3.0);
            let env = (-u * 3.6).exp() * clamp01(u / 0.05);
            LinePose {
                r: spec.deg.unwrap_or(10.0) * env * (TAU * hz * u).sin(),
                ..Default::default()
            }
        }
        "shake" => {
            let len = spec.ms.unwrap_or(520.0);
            let u = t / len;
            let amp = spec.x.as_deref().and_then(|v| v.first().copied()).unwrap_or(0.7);
            LinePose {
                x: amp * (TAU * 7.0 * u).sin() * (PI * clamp01(u)).sin(),
                ..Default::default()
            }
        }
        "rotate" => {
            let u = t / 1000.0;
            let deg = spec.deg.unwrap_or(360.0);
            let big = deg.abs() >= 180.0;
            let len = if big { 1050.0 } else { 820.0 };
            let mut out = LinePose {
                r: deg
                    * (1.0 - settle(u, if big { 1.25 } else { 1.9 }, if big { 0.62 } else { 0.5 })),
                ..Default::default()
            };
            if let Some(dip) = spec.dip {
                out.s = Some(1.0 - dip * clamp01(t / 50.0) * clamp01((len - t) / 260.0));
            }
            out
        }
        "flip" => {
            let turns = spec.turns.unwrap_or(1.0);
            let len = 820.0 * turns;
            LinePose {
                sx: Some((TAU * turns * in_out(t / len)).cos()),
                ..Default::default()
            }
        }
        "orbit" => {
            let turns = spec.turns.unwrap_or(1.0);
            let len = 700.0 * turns;
            let q = TAU * turns * in_out(t / len);
            let radius = spec.radius.unwrap_or(0.9);
            LinePose {
                x: radius * q.sin(),
                y: radius * (q.cos() - 1.0) * 0.9,
                ..Default::default()
            }
        }
        "draw" => {
            let u = (t - i as f64 * spec.stagger.unwrap_or(150.0)) / 380.0;
            LinePose {
                w: Some(ease_out(u)),
                ..Default::default()
            }
        }
        "variable" => {
            let step = spec.step.unwrap_or(160.0);
            let period = 120.0 + n as f64 * step + 460.0;
            let q = t.rem_euclid(period);
            let dim = 0.25;
            let fade = |v: f64| clamp01(v / 120.0);
            if q < 120.0 {
                return LinePose {
                    a: Some(1.0 - (1.0 - dim) * fade(q)),
                    ..Default::default()
                };
            }
            let on = q - 120.0 - i as f64 * step;
            let a = if spec.mode.as_deref() != Some("iterative") {
                if on < 0.0 {
                    dim
                } else {
                    dim + (1.0 - dim) * fade(on)
                }
            } else {
                let lit = if on < 0.0 {
                    0.0
                } else if on < step * 1.5 {
                    fade(on)
                } else {
                    1.0 - fade(on - step * 1.5)
                };
                let end = period - 140.0;
                dim + (1.0 - dim) * lit.max(if q > end { fade(q - end) } else { 0.0 })
            };
            LinePose {
                a: Some(a),
                ..Default::default()
            }
        }
        "from" => {
            let u = (t
                - spec.delay.unwrap_or(0.0)
                - if spec.by {
                    i as f64 * spec.stagger.unwrap_or(80.0)
                } else {
                    0.0
                })
                / 1000.0;
            let k = settle(u.max(0.0), spec.hz.unwrap_or(2.2), spec.z.unwrap_or(0.55));
            let first = |v: &Option<Vec<f64>>| v.as_deref().and_then(|s| s.first().copied());
            let mut out = LinePose::default();
            if let Some(v) = first(&spec.x) {
                out.x = v * k;
            }
            if let Some(v) = first(&spec.y) {
                out.y = v * k;
            }
            if let Some(v) = first(&spec.r) {
                out.r = v * k;
            }
            if let Some(v) = first(&spec.s) {
                out.s = Some(1.0 + (v - 1.0) * k);
            }
            if let Some(v) = first(&spec.sx) {
                out.sx = Some(1.0 + (v - 1.0) * k);
            }
            if let Some(v) = first(&spec.sy) {
                out.sy = Some(1.0 + (v - 1.0) * k);
            }
            if let Some(v) = first(&spec.gx) {
                out.gx = Some(1.0 + (v - 1.0) * k);
            }
            if let Some(v) = first(&spec.gy) {
                out.gy = Some(1.0 + (v - 1.0) * k);
            }
            if let Some(v) = first(&spec.a) {
                out.a = Some(v + (1.0 - v) * ease_out(u / 0.18));
            }
            out
        }
        "keys" => {
            let k = [
                &spec.x, &spec.y, &spec.r, &spec.s, &spec.sx, &spec.sy, &spec.gx, &spec.gy, &spec.a,
            ]
            .into_iter()
            .flatten()
            .map(Vec::len)
            .max()
            .unwrap_or(1)
            .max(1);
            let t = t
                - if spec.by {
                    i as f64 * spec.stagger.unwrap_or(70.0)
                } else {
                    0.0
                };
            let go = spec.ms.unwrap_or(190.0 + (k - 1) as f64 * SEG_MS);
            let mut out = LinePose::default();
            if let Some(vs) = &spec.x {
                out.x = eval_keys_axis(vs, 0.0, 0.0, t, go, false);
            }
            if let Some(vs) = &spec.y {
                out.y = eval_keys_axis(vs, 0.0, 0.0, t, go, false);
            }
            if let Some(vs) = &spec.r {
                out.r = eval_keys_axis(vs, 0.0, 0.0, t, go, false);
            }
            if let Some(vs) = &spec.s {
                out.s = Some(eval_keys_axis(vs, 1.0, 1.0, t, go, false));
            }
            if let Some(vs) = &spec.sx {
                out.sx = Some(eval_keys_axis(vs, 1.0, 1.0, t, go, false));
            }
            if let Some(vs) = &spec.sy {
                out.sy = Some(eval_keys_axis(vs, 1.0, 1.0, t, go, false));
            }
            if let Some(vs) = &spec.gx {
                out.gx = Some(eval_keys_axis(vs, 1.0, 1.0, t, go, false));
            }
            if let Some(vs) = &spec.gy {
                out.gy = Some(eval_keys_axis(vs, 1.0, 1.0, t, go, false));
            }
            if let Some(vs) = &spec.a {
                let home = if spec.ghost { 0.0 } else { 1.0 };
                out.a = Some(eval_keys_axis(vs, 1.0, home, t, go, true));
            }
            out
        }
        "turn" => {
            let len = spec.ms.unwrap_or(1100.0);
            let rad = PI / 180.0;
            let at = spec
                .at
                .as_deref()
                .and_then(|v| v.get(i).copied())
                .unwrap_or(45.0);
            let step = spec.step.unwrap_or(60.0);
            let q = at + step * (t.rem_euclid(len) / len);
            let [e0, e1] = spec.edge.unwrap_or([70.0, 90.0]);
            let off = ((q + 540.0).rem_euclid(360.0) - 180.0).abs();
            let sin_at = (at * rad).sin();
            let gx = if sin_at.abs() > 1e-6 {
                (q * rad).sin() / sin_at
            } else {
                1.0
            };
            LinePose {
                gx: Some(gx),
                a: Some(1.0 - clamp01((off - e0) / (e1 - e0))),
                ..Default::default()
            }
        }
        "leaf" => {
            let len = spec.ms.unwrap_or(560.0);
            let u = (t - i as f64 * spec.stagger.unwrap_or(200.0)) / len;
            if u <= 0.0 || u >= 1.0 {
                return LinePose {
                    a: Some(0.0),
                    ..Default::default()
                };
            }
            let c = (PI * in_out(u)).cos();
            let mut out = LinePose {
                a: Some(1.0),
                ..Default::default()
            };
            if spec.axis.as_deref() == Some("y") {
                out.gy = Some(c);
            } else {
                out.gx = Some(c);
            }
            out
        }
        "scan" => {
            let s = spec.ms.unwrap_or(460.0);
            let hold = spec.hold.unwrap_or(200.0);
            let fade = 90.0;
            let y_axis = spec.axis.as_deref() == Some("y");
            let p0 = if y_axis { spec.y0 } else { spec.x0 }.unwrap_or(3.0);
            let p1 = if y_axis { spec.y1 } else { spec.x1 }.unwrap_or(21.0);
            let back = t >= s + hold;
            let u = if back { (t - s - hold) / s } else { t / s };
            let pos = if t < s {
                p1 + (p0 - p1) * in_out(u)
            } else if back {
                p0 + (p1 - p0) * in_out(u)
            } else {
                p0
            };
            if i > 0 {
                return if y_axis {
                    LinePose {
                        clip_y: Some(pos),
                        ..Default::default()
                    }
                } else {
                    LinePose {
                        clip: Some(pos),
                        ..Default::default()
                    }
                };
            }
            let a = if back {
                clamp01((t - s - hold) / fade) * (1.0 - clamp01((t - 2.0 * s - hold) / 120.0))
            } else {
                clamp01(t / 60.0) * (1.0 - clamp01((t - s + fade) / fade))
            };
            if y_axis {
                LinePose {
                    y: pos - 12.0,
                    a: Some(a),
                    ..Default::default()
                }
            } else {
                LinePose {
                    x: pos - 12.0,
                    a: Some(a),
                    ..Default::default()
                }
            }
        }
        _ => LinePose::default(),
    }
}

fn line_geo_stroke(s: f64) -> f64 {
    const KEPT: [f64; 3] = [2.0, 1.5, 2.5];
    let mut best = KEPT[0];
    for &cand in &KEPT[1..] {
        if (cand - s).abs() < (best - s).abs() {
            best = cand;
        }
    }
    best
}

fn legacy_to_prepared(record: &LineRecord, s: f64, variant: Variant) -> PreparedSnap {
    let mut best = &record.snaps[0];
    for snap in &record.snaps[1..] {
        if (snap.s - s).abs() < (best.s - s).abs() {
            best = snap;
        }
    }
    let fill = variant == Variant::Fill;
    let src_layers = if fill { &best.f } else { &best.o };
    let gap = round3(0.5 * s + 0.75);
    let parts: Vec<String> = src_layers
        .iter()
        .enumerate()
        .map(|(i, l)| l.part.clone().unwrap_or_else(|| format!("#{i}")))
        .collect();
    let layers: Vec<PreparedLayer> = src_layers
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let mut d_band_cache = Vec::new();
            if (l.gap || l.occ) && l.cut_d.is_none() && l.cut.is_none() {
                for back_i in 0..i {
                    if parts[back_i] != parts[i] {
                        d_band_cache.push((back_i, l.d.clone(), 2.0 * gap));
                    }
                }
            }
            PreparedLayer {
                raw_d: l.d.clone(),
                d0: l.d.clone(),
                d: l.d.clone(),
                d_band_cache,
                k: l.k.clone(),
                key: l.key.clone(),
                part: parts[i].clone(),
                lit: l.lit,
                tint: l.tint,
                tint_d: l.d.clone(),
                ghost: l.ghost,
                gap: l.gap,
                occ: l.occ,
                through: false,
                trim: false,
                butt: l.butt,
                on: l.on.clone(),
                tf: l.tf.clone(),
                sc: l.sc,
                cut_d: l.cut_d.clone(),
                cut: l.cut.as_ref().map(|c| PreparedCut {
                    d: c.d.clone(),
                    w: c.w,
                }),
                fit_by: None,
                level_clips: Vec::new(),
                band_level_clips: HashMap::new(),
                clip: l.clip.clone(),
            }
        })
        .collect();
    let areas: Vec<PreparedArea> = best
        .areas
        .iter()
        .map(|a| PreparedArea {
            key: a.key.clone(),
            d: a.d.clone(),
            tf: a.tf.clone(),
            fit_by: None,
        })
        .collect();
    PreparedSnap {
        s_eff: s,
        join_miter: false,
        miter_limit: 2.0,
        cap_flat: false,
        band_cap_str: "round",
        whole_fit: None,
        layers,
        areas,
    }
}

fn active_fx<'a>(record: &'a LineRecord, fill: bool) -> &'a [LineFx] {
    if fill {
        record.fx_fill.as_deref().unwrap_or(&record.fx)
    } else {
        &record.fx
    }
}

fn compute_span(record: &LineRecord, fill: bool) -> f64 {
    active_fx(record, fill)
        .iter()
        .map(|spec| fx_len(spec, fx_groups(spec).len()))
        .fold(0.0_f64, f64::max)
}

fn compute_poses<'a>(
    record: &'a LineRecord,
    layers: &[PreparedLayer],
    fill: bool,
    t_ms: f64,
) -> HashMap<&'a str, LinePose> {
    let mut poses = HashMap::<&'a str, LinePose>::new();
    for spec in active_fx(record, fill) {
        let groups = fx_groups(spec);
        let origin = if spec.o_badge {
            let target_key = groups.first().and_then(|g| g.first()).copied().unwrap_or("");
            let matching_paths: Vec<&str> = layers
                .iter()
                .filter(|l| l.key == target_key)
                .map(|l| l.d.as_str())
                .collect();
            let c = path_center(matching_paths);
            let fit = layers
                .iter()
                .find(|l| l.key == target_key)
                .and_then(|l| l.fit_by);
            match fit {
                Some(f) if f.k.abs() > 1e-9 => Some([(c[0] - f.dx) / f.k, (c[1] - f.dy) / f.k]),
                _ => Some(c),
            }
        } else {
            spec.o
        };
        let n = groups.len();
        for (i, group) in groups.into_iter().enumerate() {
            let mut q = fx_pose(spec, t_ms, i, n);
            if let Some(w) = q.w
                && fill
            {
                q = LinePose {
                    a: Some(w),
                    s: Some(0.7 + 0.3 * w),
                    ..Default::default()
                };
            }
            q.o = origin;
            for name in group {
                poses
                    .entry(name)
                    .and_modify(|existing| *existing = existing.merge(q))
                    .or_insert(q);
            }
        }
    }
    poses
}

struct LineRenderCtx<'a> {
    snap: &'a PreparedSnap,
    by_name: HashMap<&'a str, usize>,
    poses: HashMap<&'a str, LinePose>,
    all_pose: Option<LinePose>,
    fill: bool,
    animated: bool,
    defs: Vec<String>,
    clip_counter: usize,
    level_clip_counter: usize,
}

impl<'a> LineRenderCtx<'a> {
    fn bend_for(&self, key: &str) -> Option<(f64, f64, [f64; 2])> {
        for candidate in [self.poses.get(key).copied(), self.all_pose] {
            if let Some(p) = candidate {
                let gx = p.gx.unwrap_or(1.0);
                let gy = p.gy.unwrap_or(1.0);
                if (gx - 1.0).abs() > 1e-6 || (gy - 1.0).abs() > 1e-6 {
                    return Some((gx, gy, p.o.unwrap_or([12.0, 12.0])));
                }
            }
        }
        None
    }

    fn maybe_bend(
        &self,
        key: &str,
        d: &str,
        fit_by: Option<FitTransform>,
        has_own_tf: bool,
    ) -> String {
        if let Some((gx, gy, [ox, oy])) = self.bend_for(key) {
            let [at_x, at_y] = match fit_by.filter(|_| !has_own_tf) {
                Some(f) => [ox * f.k + f.dx, oy * f.k + f.dy],
                None => [ox, oy],
            };
            scale_path(d, gx, gy, at_x, at_y)
        } else {
            d.to_string()
        }
    }

    fn make_scan_clip(&mut self, clip_x: Option<f64>, clip_y: Option<f64>) -> String {
        let id = format!("k-scan-{}", self.clip_counter);
        self.clip_counter += 1;
        let w = clip_x.map(|x| (x + 6.0).max(0.0)).unwrap_or(36.0);
        let h = clip_y.map(|y| (y + 6.0).max(0.0)).unwrap_or(36.0);
        self.defs.push(format!(
            "<clipPath id=\"{id}\" clipPathUnits=\"userSpaceOnUse\"><rect x=\"-6\" y=\"-6\" width=\"{}\" height=\"{}\"/></clipPath>",
            fmt_num(w),
            fmt_num(h)
        ));
        id
    }

    fn emit_level_clips(&mut self, key: &str, clips: &[String], fit_by: Option<FitTransform>, has_own_tf: bool) -> String {
        let mut attr = String::new();
        for clip_d in clips {
            let id = format!("k-e{}", self.level_clip_counter);
            self.level_clip_counter += 1;
            let bent_d = self.maybe_bend(key, clip_d, fit_by, has_own_tf);
            self.defs.push(format!(
                "<clipPath id=\"{id}\"{attr}><path d=\"{bent_d}\" clip-rule=\"evenodd\"/></clipPath>"
            ));
            attr = format!(" clip-path=\"url(#{id})\"");
        }
        attr
    }

    fn push_join_attrs(&self, out: &mut String, trim: bool) {
        if self.snap.join_miter {
            out.push_str(" stroke-linejoin=\"miter\" stroke-miterlimit=\"");
            if trim {
                out.push_str("12");
            } else {
                push_num(out, self.snap.miter_limit);
            }
            out.push('"');
        } else {
            out.push_str(" stroke-linejoin=\"round\"");
        }
    }

    fn wrap_layer(
        &mut self,
        key: &str,
        ghost: bool,
        fit_by: Option<FitTransform>,
        inner: String,
    ) -> String {
        let pose = self.poses.get(key).copied();
        let opacity = if let Some(p) = pose {
            if let Some(a) = p.a {
                Some(clamp01(a))
            } else if ghost {
                Some(0.0)
            } else {
                None
            }
        } else if ghost {
            Some(0.0)
        } else {
            None
        };
        if opacity == Some(0.0) && !self.animated {
            return String::new();
        }
        let tf = pose
            .filter(LinePose::has_transform)
            .map(|p| p.format_transform(fit_by));
        let clip_id = pose
            .filter(|p| p.clip.is_some() || p.clip_y.is_some())
            .map(|p| self.make_scan_clip(p.clip, p.clip_y));

        if tf.is_none() && opacity.is_none() && clip_id.is_none() {
            return inner;
        }
        let mut out = String::from("<g");
        if let Some(tf) = tf {
            let _ = write!(out, " transform=\"{tf}\"");
        }
        if let Some(op) = opacity {
            let _ = write!(out, " opacity=\"{}\"", fmt_num(op));
        }
        if let Some(cid) = clip_id {
            let _ = write!(out, " clip-path=\"url(#{cid})\"");
        }
        out.push('>');
        out.push_str(&inner);
        out.push_str("</g>");
        out
    }

    fn depth(&self, j: usize, target_i: usize) -> Option<usize> {
        if !self.fill {
            return None;
        }
        let mut d = 0usize;
        let mut cur = &self.snap.layers[j];
        while let Some(on) = cur.on.as_deref() {
            if d >= 8 {
                break;
            }
            d += 1;
            let Some(&next_idx) = self.by_name.get(on) else {
                break;
            };
            if next_idx == target_i {
                return Some(d);
            }
            cur = &self.snap.layers[next_idx];
        }
        None
    }

    fn solid_form(&self, l: &PreparedLayer) -> bool {
        l.k == "solid" || (l.k == "shell" && self.fill)
    }

    fn shape(
        &mut self,
        l: &PreparedLayer,
        c: &str,
        extra: f64,
        band_d_override: Option<&str>,
        band_clips_override: Option<&[String]>,
        filled: bool,
        draw_w: Option<f64>,
    ) -> String {
        let has_tf = l.tf.is_some();
        let src_d = if filled {
            if l.k == "solid" && extra == 0.0 {
                l.raw_d.as_str()
            } else {
                l.d0.as_str()
            }
        } else {
            band_d_override.unwrap_or(l.d.as_str())
        };
        let d = self.maybe_bend(&l.key, src_d, l.fit_by, has_tf);
        let sw = round3((self.snap.s_eff + extra) / l.sc.unwrap_or(1.0));
        let cap = if self.snap.cap_flat && !l.butt {
            "butt"
        } else if extra != 0.0 {
            self.snap.band_cap_str
        } else if l.butt {
            "butt"
        } else if self.snap.cap_flat {
            "flat"
        } else {
            "round"
        };

        let level_attr = if !l.butt && !filled {
            let clips = band_clips_override.unwrap_or(&l.level_clips);
            if clips.is_empty() {
                String::new()
            } else {
                self.emit_level_clips(&l.key, clips, l.fit_by, has_tf)
            }
        } else {
            String::new()
        };

        let mut out = String::with_capacity(d.len() + 128);
        out.push_str("<path d=\"");
        out.push_str(&d);
        if !filled {
            out.push_str("\" fill=\"none\" stroke=\"");
            out.push_str(c);
            out.push_str("\" stroke-width=\"");
            push_num(&mut out, sw);
            out.push_str("\" stroke-linecap=\"");
            out.push_str(cap);
            out.push('"');
            self.push_join_attrs(&mut out, l.trim);
            if let Some(w) = draw_w {
                let len = path_length(&d).max(1e-3);
                let dash = (clamp01(w) * len).max(0.0);
                out.push_str(" stroke-dasharray=\"");
                push_num(&mut out, dash);
                out.push(' ');
                push_num(&mut out, len * 2.0);
                out.push('"');
                if w < 0.01 {
                    out.push_str(" stroke-opacity=\"0\"");
                }
            }
        } else if l.k == "solid" && extra == 0.0 {
            out.push_str("\" fill=\"");
            out.push_str(c);
            out.push('"');
        } else {
            let w = if l.k == "solid" {
                round3(extra / l.sc.unwrap_or(1.0))
            } else {
                sw
            };
            out.push_str("\" fill=\"");
            out.push_str(c);
            out.push_str("\" stroke=\"");
            out.push_str(c);
            out.push_str("\" stroke-width=\"");
            push_num(&mut out, w);
            out.push('"');
            self.push_join_attrs(&mut out, false);
        }
        if let Some(tf) = &l.tf {
            out.push_str(" transform=\"");
            out.push_str(tf);
            out.push('"');
        }
        out.push_str(&level_attr);
        out.push_str("/>");
        out
    }

    fn bands(&mut self, i: usize, band_ink: &str) -> Vec<String> {
        let l_part = self.snap.layers[i].part.as_str();
        let mut out = Vec::new();
        for j in (i + 1)..self.snap.layers.len() {
            let m = &self.snap.layers[j];
            if m.part == l_part || self.depth(j, i).is_some() || (m.ghost && !self.animated) {
                continue;
            }
            let draw_w = if !self.fill {
                self.poses.get(m.key.as_str()).and_then(|p| p.w)
            } else {
                None
            };
            let key = m.key.as_str();
            let ghost = m.ghost;
            let fit_by = m.fit_by;
            let has_tf = m.tf.is_some();
            if let Some(cut_d) = &m.cut_d {
                let d = self.maybe_bend(key, cut_d, fit_by, has_tf);
                let tf_attr = m
                    .tf
                    .as_deref()
                    .map(|t| format!(" transform=\"{t}\""))
                    .unwrap_or_default();
                let s_el = format!("<path d=\"{d}\" fill=\"{band_ink}\"{tf_attr}/>");
                out.push(self.wrap_layer(key, ghost, fit_by, s_el));
            } else if let Some(cut) = &m.cut {
                let d = self.maybe_bend(key, &cut.d, fit_by, has_tf);
                let mut s_el = format!(
                    "<path d=\"{d}\" fill=\"none\" stroke=\"{band_ink}\" stroke-width=\"{}\" stroke-linecap=\"{}\"",
                    fmt_num(round3(cut.w)),
                    self.snap.band_cap_str
                );
                if let Some(w) = draw_w {
                    let len = path_length(&d).max(1e-3);
                    let _ = write!(
                        s_el,
                        " stroke-dasharray=\"{} {}\"",
                        fmt_num(clamp01(w) * len),
                        fmt_num(len * 2.0)
                    );
                    if w < 0.01 {
                        s_el.push_str(" stroke-opacity=\"0\"");
                    }
                }
                s_el.push_str("/>");
                out.push(self.wrap_layer(key, ghost, fit_by, s_el));
            } else if m.gap || m.occ {
                let filled = if m.occ { true } else { self.solid_form(m) };
                let cached = m
                    .d_band_cache
                    .iter()
                    .find(|&&(bi, _, _)| bi == i);
                let extra = cached
                    .map(|&(_, _, ex)| ex)
                    .unwrap_or_else(|| 2.0 * round3(0.5 * self.snap.s_eff + 0.75));
                let band_d = cached.map(|(_, bd, _)| bd.as_str());
                let band_clips = m.band_level_clips.get(&i).map(Vec::as_slice);
                let s_el = self.shape(m, band_ink, extra, band_d, band_clips, filled, draw_w);
                out.push(self.wrap_layer(key, ghost, fit_by, s_el));
            }
        }
        out
    }
}

fn prepare_for_record(record: &LineRecord, s: f64, variant: Variant, shape: LineShape) -> PreparedSnap {
    if let Some(recipe) = &record.recipe {
        let s_geo = line_geo_stroke(s);
        prepare_snap_cached(record.hash, recipe, &record.fx, s, s_geo, variant, shape)
    } else {
        legacy_to_prepared(record, s, variant)
    }
}

fn render_svg(
    tone: Option<&str>,
    record: &LineRecord,
    style: IconStyle,
    t_ms: Option<f64>,
) -> String {
    let s = if style.stroke_width.is_finite() && style.stroke_width > 0.0 {
        round3(style.stroke_width as f64)
    } else {
        2.0
    };
    let snap = prepare_for_record(record, s, style.variant, style.shape);
    let fill = style.variant == Variant::Fill;
    let duo = style.variant == Variant::SolidTint;
    let two = style.variant == Variant::LineDuo;
    let layers = &snap.layers;

    let dark_hex = to_hex(style.color);
    let light_hex = to_hex(mix(style.color, 0.42, style.background));
    let area_hex = to_hex(mix(style.color, 0.20, style.background));
    let badge_override = match style.badge {
        BadgeColor::Default => None,
        BadgeColor::Semantic => tone.and_then(|t| Rgb::from_hex(t).ok()).map(to_hex),
        BadgeColor::Custom(rgb) => Some(to_hex(rgb)),
    };

    let ink = |l: &PreparedLayer| -> &str {
        let base = if two && l.lit { &light_hex } else { &dark_hex };
        if l.key == "badge" {
            badge_override.as_deref().unwrap_or(base)
        } else {
            base
        }
    };

    let poses = match t_ms {
        Some(t) => compute_poses(record, layers, fill, t),
        None => HashMap::new(),
    };
    let all_pose = poses.get("all").copied();
    let by_name: HashMap<&str, usize> = layers
        .iter()
        .enumerate()
        .filter(|(_, l)| !l.key.bytes().all(|b| b.is_ascii_digit()))
        .map(|(i, l)| (l.key.as_str(), i))
        .collect();
    let by_key: HashMap<&str, usize> = layers
        .iter()
        .enumerate()
        .map(|(i, l)| (l.key.as_str(), i))
        .collect();

    let mut ctx = LineRenderCtx {
        snap: &snap,
        by_name,
        poses,
        all_pose,
        fill,
        animated: t_ms.is_some(),
        defs: Vec::new(),
        clip_counter: 0,
        level_clip_counter: 0,
    };

    let mut out_els = Vec::<String>::new();
    let mut under_els = Vec::<String>::new();
    let mut back_els = Vec::<String>::new();

    for (i, l) in layers.iter().enumerate() {
        let c = ink(l);
        let host = if fill {
            l.on.as_deref()
                .and_then(|on| ctx.by_name.get(on))
                .map(|&idx| &layers[idx])
        } else {
            None
        };
        let skip = (host.is_some_and(|h| ink(h) == c)) || (fill && l.through);
        if skip {
            continue;
        }

        let mut cuts = Vec::<String>::new();
        for (j, m) in layers.iter().enumerate() {
            if j <= i || (m.ghost && !ctx.animated) {
                continue;
            }
            if let Some(d) = ctx.depth(j, i) {
                let cut_ink = if d % 2 == 1 { "#000" } else { "#fff" };
                let s_el = ctx.shape(m, cut_ink, 0.0, None, None, ctx.solid_form(m), None);
                cuts.push(ctx.wrap_layer(&m.key, m.ghost, m.fit_by, s_el));
            }
        }
        cuts.extend(ctx.bands(i, "#000"));

        if duo && l.tint && !(l.ghost && !ctx.animated) {
            let mut holes = Vec::<String>::new();
            for (j, m) in layers.iter().enumerate() {
                if j > i && m.on.as_deref() == Some(l.key.as_str()) && m.k != "line" {
                    let s_el = ctx.shape(m, "#000", 0.0, None, None, true, None);
                    holes.push(ctx.wrap_layer(&m.key, m.ghost, m.fit_by, s_el));
                }
            }
            let d = ctx.maybe_bend(&l.key, &l.tint_d, l.fit_by, l.tf.is_some());
            let tf_attr = l
                .tf
                .as_deref()
                .map(|t| format!(" transform=\"{t}\""))
                .unwrap_or_default();
            let mut tint = ctx.wrap_layer(
                &l.key,
                l.ghost,
                l.fit_by,
                format!("<path d=\"{d}\" fill=\"{area_hex}\"{tf_attr}/>"),
            );
            if !tint.is_empty() && (!cuts.is_empty() || !holes.is_empty()) {
                ctx.defs.push(format!(
                    "<mask id=\"k-t{i}\" {MASK_BOX}{}{}</mask>",
                    cuts.join(""),
                    holes.join("")
                ));
                tint = format!("<g mask=\"url(#k-t{i})\">{tint}</g>");
            }
            if !tint.is_empty() {
                under_els.push(tint);
            }
        }

        let draw_w = if !fill {
            ctx.poses.get(l.key.as_str()).and_then(|p| p.w)
        } else {
            None
        };
        let shape_el = ctx.shape(l, c, 0.0, None, None, ctx.solid_form(l), draw_w);
        let mut piece = ctx.wrap_layer(&l.key, l.ghost, l.fit_by, shape_el);
        if piece.is_empty() {
            continue;
        }
        if !cuts.is_empty() {
            ctx.defs.push(format!(
                "<mask id=\"k-m{i}\" {MASK_BOX}{}</mask>",
                cuts.join("")
            ));
            piece = format!("<g mask=\"url(#k-m{i})\">{piece}</g>");
        }
        if two && l.lit && !l.clip.is_empty() {
            for (j, [ckey, ckind, cd]) in l.clip.iter().enumerate() {
                if let Some(&m_idx) = by_key.get(ckey.as_str()) {
                    let m = &layers[m_idx];
                    let has_tf = m.tf.is_some();
                    let tf_attr = m
                        .tf
                        .as_deref()
                        .map(|t| format!(" transform=\"{t}\""))
                        .unwrap_or_default();
                    let m_bands = ctx.bands(m_idx, "#fff").join("");
                    let mask_body = if ckind == "strip" {
                        let sd = ctx.maybe_bend(&m.key, cd, m.fit_by, has_tf);
                        let strip = ctx.wrap_layer(
                            &m.key,
                            m.ghost,
                            m.fit_by,
                            format!("<path d=\"{sd}\" fill=\"#000\"{tf_attr}/>"),
                        );
                        format!("{strip}{m_bands}")
                    } else {
                        let md = ctx.maybe_bend(&m.key, &m.raw_d, m.fit_by, has_tf);
                        let keep_d = match ckind.as_str() {
                            "in" => md.clone(),
                            "out" => format!("M-12 -12H36V36H-12Z{md}"),
                            _ => ctx.maybe_bend(&m.key, cd, m.fit_by, has_tf),
                        };
                        let sw = round3((2.0 * snap.s_eff + 0.5) / m.sc.unwrap_or(1.0));
                        let mut stroke_path = format!(
                            "<path d=\"{md}\" fill=\"none\" stroke=\"#000\" stroke-width=\"{}\" stroke-linecap=\"{}\"",
                            fmt_num(sw),
                            snap.band_cap_str
                        );
                        ctx.push_join_attrs(&mut stroke_path, false);
                        stroke_path.push_str(&tf_attr);
                        stroke_path.push_str("/>");
                        let stroke_el = ctx.wrap_layer(&m.key, m.ghost, m.fit_by, stroke_path);
                        let keep_el = ctx.wrap_layer(
                            &m.key,
                            m.ghost,
                            m.fit_by,
                            format!(
                                "<path d=\"{keep_d}\" fill=\"#fff\" fill-rule=\"evenodd\"{tf_attr}/>"
                            ),
                        );
                        format!("{stroke_el}{keep_el}{m_bands}")
                    };
                    ctx.defs
                        .push(format!("<mask id=\"k-c{i}-{j}\" {MASK_BOX}{mask_body}</mask>"));
                    piece = format!("<g mask=\"url(#k-c{i}-{j})\">{piece}</g>");
                }
            }
        }
        if two && l.lit {
            back_els.push(piece);
        } else {
            out_els.push(piece);
        }
    }

    if duo {
        for area in &snap.areas {
            let d = ctx.maybe_bend(&area.key, &area.d, area.fit_by, area.tf.is_some());
            let tf_attr = area
                .tf
                .as_deref()
                .map(|t| format!(" transform=\"{t}\""))
                .unwrap_or_default();
            let el = ctx.wrap_layer(
                &area.key,
                false,
                area.fit_by,
                format!("<path d=\"{d}\" fill=\"{area_hex}\"{tf_attr}/>"),
            );
            if !el.is_empty() {
                under_els.push(el);
            }
        }
    }

    let inner = format!("{}{}{}", under_els.join(""), back_els.join(""), out_els.join(""));
    let mut root = ctx.wrap_layer("all", false, None, inner);
    if let Some(f) = snap.whole_fit {
        root = format!(
            "<g transform=\"translate({} {}) scale({})\">{root}</g>",
            fmt_num(f.dx),
            fmt_num(f.dy),
            fmt_num4(f.k)
        );
    }

    let mut doc = String::with_capacity(SVG_OPEN.len() + root.len() + SVG_CLOSE.len() + 64);
    doc.push_str(SVG_OPEN);
    if !ctx.defs.is_empty() {
        doc.push_str("<defs>");
        for d in ctx.defs {
            doc.push_str(&d);
        }
        doc.push_str("</defs>");
    }
    doc.push_str(&root);
    doc.push_str(SVG_CLOSE);
    doc
}

/// Total duration of one hover animation cycle in milliseconds for a JSON-encoded Line record.
pub fn record_duration_ms(record_json: &str, variant: Variant) -> f64 {
    let record = parse_line_record(record_json).expect("valid line record JSON");
    compute_span(&record, variant == Variant::Fill).max(1.0)
}

fn legacy_layers_use_mask(layers: &[LineLayer], variant: Variant) -> bool {
    let fill = variant == Variant::Fill;
    let duo = variant == Variant::SolidTint;
    let two = variant == Variant::LineDuo;

    let by_key: HashMap<&str, usize> = layers
        .iter()
        .enumerate()
        .map(|(i, l)| (l.key.as_str(), i))
        .collect();

    for (i, l) in layers.iter().enumerate() {
        let l_part = l.part.as_deref();
        for m in &layers[i + 1..] {
            if fill && m.on.is_some() {
                return true;
            }
            let same_part = m.part.is_some() && m.part.as_deref() == l_part;
            if !same_part && (m.cut_d.is_some() || m.cut.is_some() || m.gap || m.occ) {
                return true;
            }
            if duo && l.tint && m.on.as_deref() == Some(l.key.as_str()) && m.k != "line" {
                return true;
            }
        }
        if two
            && l.lit
            && l.clip
                .iter()
                .any(|[ckey, _, _]| by_key.contains_key(ckey.as_str()))
        {
            return true;
        }
    }
    false
}

fn prepared_snap_uses_mask(snap: &PreparedSnap, variant: Variant) -> bool {
    let fill = variant == Variant::Fill;
    let duo = variant == Variant::SolidTint;
    let two = variant == Variant::LineDuo;

    let by_key: HashMap<&str, usize> = snap
        .layers
        .iter()
        .enumerate()
        .map(|(i, l)| (l.key.as_str(), i))
        .collect();

    for (i, l) in snap.layers.iter().enumerate() {
        for m in &snap.layers[i + 1..] {
            if fill && m.on.is_some() {
                return true;
            }
            if m.part != l.part && (m.cut_d.is_some() || m.cut.is_some() || m.gap || m.occ) {
                return true;
            }
            if duo && l.tint && m.on.as_deref() == Some(l.key.as_str()) && m.k != "line" {
                return true;
            }
        }
        if two
            && l.lit
            && l.clip
                .iter()
                .any(|[ckey, _, _]| by_key.contains_key(ckey.as_str()))
        {
            return true;
        }
    }
    false
}

fn record_uses_mask_impl(record: &LineRecord, variant: Option<Variant>) -> bool {
    if record.recipe.is_some() {
        let check_v = |v: Variant| {
            let snap = prepare_for_record(record, 2.0, v, LineShape::ROUND);
            prepared_snap_uses_mask(&snap, v)
        };
        return match variant {
            Some(v) => check_v(v),
            None => [
                Variant::Outline,
                Variant::LineDuo,
                Variant::Fill,
                Variant::SolidTint,
            ]
            .into_iter()
            .any(check_v),
        };
    }
    match variant {
        Some(Variant::Fill) => record
            .snaps
            .iter()
            .any(|s| legacy_layers_use_mask(&s.f, Variant::Fill)),
        Some(v) => record
            .snaps
            .iter()
            .any(|s| legacy_layers_use_mask(&s.o, v)),
        None => record.snaps.iter().any(|s| {
            legacy_layers_use_mask(&s.f, Variant::Fill)
                || legacy_layers_use_mask(&s.o, Variant::Outline)
                || legacy_layers_use_mask(&s.o, Variant::LineDuo)
                || legacy_layers_use_mask(&s.o, Variant::SolidTint)
        }),
    }
}

/// Returns `true` when the raw line record JSON can emit an SVG `<mask>` for the
/// given visual `variant` in either its resting pose or its animated frames.
pub fn record_uses_mask_for_variant(record_json: &str, variant: Variant) -> bool {
    let Ok(record) = parse_line_record(record_json) else {
        return false;
    };
    record_uses_mask_impl(&record, Some(variant))
}

/// Returns `true` when the raw line record JSON can emit an SVG `<mask>` in any
/// variant (resting pose or animated frames).
pub fn record_uses_mask(record_json: &str) -> bool {
    let Ok(record) = parse_line_record(record_json) else {
        return false;
    };
    record_uses_mask_impl(&record, None)
}

/// Renders a single JSON-encoded Line record as a static SVG document.
pub fn render_record_json(record_json: &str, style: IconStyle, tone: Option<&str>) -> String {
    let record = parse_line_record(record_json).expect("valid line record JSON");
    render_svg(tone, &record, style, None)
}

/// Renders 61 sampled animation frames from a single JSON-encoded Line record.
pub fn frames_record_json(
    record_json: &str,
    style: IconStyle,
    tone: Option<&str>,
    loops: bool,
) -> Vec<String> {
    let record = parse_line_record(record_json).expect("valid line record JSON");
    let fill = style.variant == Variant::Fill;
    let span = compute_span(&record, fill).max(1.0);
    (0..=60)
        .map(|i| {
            if i == 0 || (!loops && i == 60) {
                render_svg(tone, &record, style, None)
            } else {
                render_svg(tone, &record, style, Some(span * (i as f64 / 60.0)))
            }
        })
        .collect()
}

#[cfg(feature = "data")]
impl Icon {
    /// Returns `true` when this icon can emit an SVG `<mask>` for `variant`.
    pub fn uses_mask_for_variant(self, variant: Variant) -> bool {
        let record = load_record(self);
        record_uses_mask_impl(&record, Some(variant))
    }

    /// Returns `true` when this icon can emit an SVG `<mask>` in any variant.
    pub fn uses_mask(self) -> bool {
        let record = load_record(self);
        record_uses_mask_impl(&record, None)
    }

    /// Total duration of one hover animation cycle in milliseconds for `variant`.
    pub fn duration_ms(self, variant: Variant) -> f64 {
        let record = load_record(self);
        compute_span(&record, variant == Variant::Fill).max(1.0)
    }

    /// Renders this icon as a complete, standalone static SVG document (24×24 viewBox).
    pub fn svg(self, style: IconStyle) -> String {
        let record = load_record(self);
        render_svg(self.tone(), &record, style, None)
    }

    /// Renders this icon at `t_ms` milliseconds into its hover animation.
    pub fn svg_at(self, style: IconStyle, t_ms: f64) -> String {
        let record = load_record(self);
        let fill = style.variant == Variant::Fill;
        let span = compute_span(&record, fill);
        if t_ms <= 0.0 || (!self.loops() && t_ms >= span) {
            render_svg(self.tone(), &record, style, None)
        } else {
            render_svg(self.tone(), &record, style, Some(t_ms))
        }
    }

    /// Renders a sampled animation over one full cycle (`0..=60`).
    #[cfg(feature = "animation")]
    pub fn frames(self, style: IconStyle) -> Vec<String> {
        let record = load_record(self);
        let fill = style.variant == Variant::Fill;
        let span = compute_span(&record, fill).max(1.0);
        let loops = self.loops();
        (0..=60)
            .map(|i| {
                if i == 0 || (!loops && i == 60) {
                    render_svg(self.tone(), &record, style, None)
                } else {
                    render_svg(self.tone(), &record, style, Some(span * (i as f64 / 60.0)))
                }
            })
            .collect()
    }
}

#[cfg(all(feature = "nsh", feature = "data"))]
pub use crate::nsh::{
    KubaiLineIcon, KubaiLineIconProps, line_icon as icon, line_icon_with as icon_with,
};

#[cfg(all(feature = "nsh", feature = "data", feature = "animation"))]
pub use crate::nsh::{line_animated_icon as animated_icon, line_hover_icon as hover_icon};
