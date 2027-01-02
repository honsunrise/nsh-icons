//! Compact AOT geometric recipe schema and evaluator for Kubai Line icons.
//!
//! Extracted from upstream `styles/line/icons.mjs` at build time (`cargo xtask kubai generate`)
//! and evaluated in pure Rust for any continuous `(stroke_width, corner, smooth, space, cap)`.

use serde::{Deserialize, Serialize};

use crate::svg_path::push_num;

use super::{
    ActiveStyle,
    geom::{RawArea, RawCut, RawLayer, scale_path_exact},
    smooth::{CornerMode, PolyPt, back_tri, open_box, poly, strip_head_m, to_ends},
    tidy::TidyOpts,
};

pub(crate) const CORNER_KNOTS: [f64; 8] = [0.0, 0.125, 0.25, 0.375, 0.5, 0.6, 0.8, 1.0];

/// Compact scalar parameter `v(s, space, corner)`.
///
/// - Plain JSON number: constant across all strokes and styles.
/// - Array of `N` numbers (`N = s_knots.len()`): piecewise linear in `s`.
/// - Array of `2 * N` numbers: `[at_space_1[0..N], delta_at_space_0[0..N]]`, linear in `space`.
/// - Array of `2 * CORNER_KNOTS.len() * N` numbers: `CORNER_KNOTS` × `2` space endpoints (`1.0`, `0.0`) × `N` stroke knots.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum ScalarExpr {
    Const(f64),
    Table(Vec<f64>),
}

impl Default for ScalarExpr {
    fn default() -> Self {
        Self::Const(0.0)
    }
}

fn interp_1d(knots: &[f64], vals: &[f64], x: f64) -> f64 {
    debug_assert_eq!(knots.len(), vals.len());
    if vals.is_empty() {
        return 0.0;
    }
    if vals.len() == 1 || x <= knots[0] {
        return vals[0];
    }
    let last = knots.len() - 1;
    if x >= knots[last] {
        return vals[last];
    }
    let mut hi = 1usize;
    while hi < last && x > knots[hi] {
        hi += 1;
    }
    let lo = hi - 1;
    let span = knots[hi] - knots[lo];
    if span.abs() < 1e-12 {
        return vals[lo];
    }
    let t = (x - knots[lo]) / span;
    vals[lo] + (vals[hi] - vals[lo]) * t
}

fn bracket_axis(knots: &[f64], x: f64) -> (usize, usize, f64) {
    if knots.len() <= 1 || x <= knots[0] {
        return (0, 0, 0.0);
    }
    let last = knots.len() - 1;
    if x >= knots[last] {
        return (last, last, 0.0);
    }
    let mut hi = 1usize;
    while hi < last && x > knots[hi] {
        hi += 1;
    }
    let lo = hi - 1;
    let span = knots[hi] - knots[lo];
    let t = if span.abs() < 1e-12 {
        0.0
    } else {
        ((x - knots[lo]) / span).clamp(0.0, 1.0)
    };
    (lo, hi, t)
}

impl ScalarExpr {
    pub fn eval(&self, s_knots: &[f64], s: f64, space: f64, corner: f64) -> f64 {
        match self {
            Self::Const(v) => *v,
            Self::Table(t) => {
                let n = s_knots.len();
                if n == 0 || t.is_empty() {
                    return 0.0;
                }
                if t.len() == n {
                    return interp_1d(s_knots, t, s);
                }
                if t.len() == 2 * n {
                    let v1 = interp_1d(s_knots, &t[..n], s);
                    let dv = interp_1d(s_knots, &t[n..2 * n], s);
                    return v1 + (1.0 - space) * dv;
                }
                if t.len() == CORNER_KNOTS.len() * 2 * n {
                    let (c0, c1, tc) = bracket_axis(&CORNER_KNOTS, corner);
                    let eval_c = |ci: usize| {
                        let base = ci * 2 * n;
                        let v1 = interp_1d(s_knots, &t[base..base + n], s);
                        let v0 = interp_1d(s_knots, &t[base + n..base + 2 * n], s);
                        v1 * space + v0 * (1.0 - space)
                    };
                    if c0 == c1 {
                        return eval_c(c0);
                    }
                    let a = eval_c(c0);
                    let b = eval_c(c1);
                    return a + (b - a) * tc;
                }
                t[0]
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct PolyVertexExpr {
    pub x: ScalarExpr,
    pub y: ScalarExpr,
    #[serde(default, skip_serializing_if = "is_zero_scalar")]
    pub c: ScalarExpr,
    /// `0` = auto, `1` = corner (`round()`), `2` = form (`form()`).
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub m: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fw: Option<ScalarExpr>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub arc: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bl: bool,
}

fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn is_zero_scalar(s: &ScalarExpr) -> bool {
    matches!(s, ScalarExpr::Const(v) if v.abs() < 1e-12)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct PolyPieceExpr {
    pub pts: Vec<PolyVertexExpr>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub open: bool,
    pub h: ScalarExpr,
    #[serde(default, skip_serializing_if = "is_false")]
    pub tm: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub tz: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ob: Option<u8>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bt: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub te: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sc: Option<[ScalarExpr; 3]>,
}

impl PolyPieceExpr {
    pub fn eval(
        &self,
        s_knots: &[f64],
        s: f64,
        space: f64,
        corner: f64,
        style: Option<&ActiveStyle>,
    ) -> String {
        let half0 = self.h.eval(s_knots, s, space, corner);
        let build_pts = |c_eval: f64| -> Vec<PolyPt> {
            self.pts
                .iter()
                .map(|v| PolyPt {
                    x: v.x.eval(s_knots, s, space, c_eval),
                    y: v.y.eval(s_knots, s, space, c_eval),
                    c: v.c.eval(s_knots, s, space, c_eval),
                    mode: match v.m {
                        1 => CornerMode::Corner,
                        2 => CornerMode::Form,
                        _ => CornerMode::Auto,
                    },
                    follow: v.fw.as_ref().map(|f| f.eval(s_knots, s, space, c_eval)),
                    arc: v.arc,
                    blunt: v.bl,
                    square: false,
                })
                .collect()
        };
        let pts = build_pts(corner);
        let mut d = poly(&pts, self.open, half0, style);

        if let Some(side) = self.ob {
            d = open_box(&d, side);
            if self.te && style.is_some() {
                let ref_pts = build_pts(1.0);
                let ref_d = open_box(&poly(&ref_pts, self.open, half0, None), side);
                d = to_ends(&d, &ref_d);
            }
        } else if self.bt {
            d = back_tri(&d);
            if self.te && style.is_some() {
                let ref_pts = build_pts(1.0);
                let ref_d = back_tri(&poly(&ref_pts, self.open, half0, None));
                d = to_ends(&d, &ref_d);
            }
        }

        if let Some([sk, sdx, sdy]) = &self.sc {
            let k = sk.eval(s_knots, s, space, corner);
            let dx = sdx.eval(s_knots, s, space, corner);
            let dy = sdy.eval(s_knots, s, space, corner);
            d = scale_path_exact(&d, k, dx, dy);
        }
        if self.tz && d.ends_with('Z') {
            d.pop();
        }
        if self.tm {
            d = strip_head_m(&d).to_string();
        }
        d
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct FallbackCell {
    pub k: u8,
    pub v: Vec<f64>,
}

/// 4D multilinear knot grid `(s, corner, smooth, space)` for rare JS string-mutated layers.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct FallbackGridExpr {
    pub ck: Vec<f64>,
    pub smk: Vec<f64>,
    pub spk: Vec<f64>,
    pub skels: Vec<String>,
    pub cells: Vec<FallbackCell>,
}

impl FallbackGridExpr {
    pub fn eval(&self, s_knots: &[f64], s: f64, corner: f64, smooth: f64, space: f64) -> String {
        let ns = s_knots.len();
        let nc = self.ck.len();
        let nsm = self.smk.len();
        let nsp = self.spk.len();
        let Some(required_cells) = ns
            .checked_mul(nc)
            .and_then(|v| v.checked_mul(nsm))
            .and_then(|v| v.checked_mul(nsp))
            .filter(|&v| v > 0)
        else {
            return String::new();
        };
        if self.cells.len() < required_cells {
            return String::new();
        }
        let (s0, s1, ts) = bracket_axis(s_knots, s);
        let (c0, c1, tc) = bracket_axis(&self.ck, corner);
        let (m0, m1, tm) = bracket_axis(&self.smk, smooth);
        let (p0, p1, tp) = bracket_axis(&self.spk, space);

        let idx_of = |si: usize, ci: usize, mi: usize, pi: usize| -> usize {
            (((si * nc + ci) * nsm + mi) * nsp) + pi
        };
        let near_s = if ts < 0.5 { s0 } else { s1 };
        let near_c = if tc < 0.5 { c0 } else { c1 };
        let near_m = if tm < 0.5 { m0 } else { m1 };
        let near_p = if tp < 0.5 { p0 } else { p1 };
        let primary = &self.cells[idx_of(near_s, near_c, near_m, near_p)];
        let target_skel = primary.k;
        let num_len = primary.v.len();

        let mut accum = vec![0.0_f64; num_len];
        let mut weight_sum = 0.0_f64;

        for &(si, ws) in &[(s0, 1.0 - ts), (s1, ts)] {
            if ws <= 0.0 {
                continue;
            }
            for &(ci, wc) in &[(c0, 1.0 - tc), (c1, tc)] {
                if wc <= 0.0 {
                    continue;
                }
                for &(mi, wm) in &[(m0, 1.0 - tm), (m1, tm)] {
                    if wm <= 0.0 {
                        continue;
                    }
                    for &(pi, wp) in &[(p0, 1.0 - tp), (p1, tp)] {
                        if wp <= 0.0 {
                            continue;
                        }
                        let w = ws * wc * wm * wp;
                        let cell = &self.cells[idx_of(si, ci, mi, pi)];
                        if cell.k == target_skel && cell.v.len() == num_len {
                            weight_sum += w;
                            for (dst, &val) in accum.iter_mut().zip(cell.v.iter()) {
                                *dst += w * val;
                            }
                        }
                    }
                }
            }
        }

        let vals: &[f64] = if weight_sum > 1e-9 {
            for dst in &mut accum {
                *dst /= weight_sum;
            }
            &accum
        } else {
            &primary.v
        };

        let Some(skel) = self.skels.get(target_skel as usize) else {
            return String::new();
        };
        format_template(skel, vals)
    }
}

fn push_num6(out: &mut String, v: f64) {
    let r = (v * 1_000_000.0).round() / 1_000_000.0;
    let clean = if r.abs() < 1e-9 { 0.0 } else { r };
    let start = out.len();
    let _ = std::fmt::Write::write_fmt(out, format_args!("{clean:.6}"));
    if out[start..].contains('.') {
        while out.ends_with('0') {
            out.pop();
        }
        if out.ends_with('.') {
            out.pop();
        }
    }
}

fn format_template(skel: &str, nums: &[f64]) -> String {
    // Upstream JS formats all path numbers to 3 decimals via `n()`, with one exception:
    // `circ(x, y, r)` writes `M{n(x-r)} {n(y)}A{r} {r} 0 1 1 {n(x+r)} {n(y)}A{r} {r} 0 1 1 {n(x-r)} {n(y)}Z`
    // with unrounded `r` so the two 180° semicircles keep their exact centre `(x, y)`.
    let is_unrounded_circ = skel == "M$ $A$ $ $ $ $ $ $A$ $ $ $ $ $ $Z"
        && nums.len() == 16
        && (nums[2] - nums[3]).abs() < 1e-6
        && (nums[9] - nums[10]).abs() < 1e-6;

    let mut out = String::with_capacity(skel.len() + nums.len() * 6);
    let mut idx = 0usize;
    for ch in skel.chars() {
        if ch == '$' {
            if let Some(&v) = nums.get(idx) {
                if is_unrounded_circ && matches!(idx, 2 | 3 | 9 | 10) {
                    push_num6(&mut out, v);
                } else {
                    push_num(&mut out, v);
                }
            }
            idx += 1;
        } else {
            out.push(ch);
        }
    }
    out
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "k")]
pub(crate) enum PathPiece {
    #[serde(rename = "p")]
    Poly(PolyPieceExpr),
    #[serde(rename = "s")]
    Svg { t: String, v: Vec<ScalarExpr> },
    #[serde(rename = "g")]
    Grid(FallbackGridExpr),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum PathExpr {
    Const(String),
    Pieces(Vec<PathPiece>),
}

impl PathExpr {
    pub fn eval(
        &self,
        s_knots: &[f64],
        s: f64,
        corner: f64,
        smooth: f64,
        space: f64,
        style: Option<&ActiveStyle>,
    ) -> String {
        match self {
            Self::Const(lit) => lit.clone(),
            Self::Pieces(pieces) => {
                let mut out = String::new();
                for piece in pieces {
                    match piece {
                        PathPiece::Poly(p) => {
                            out.push_str(&p.eval(s_knots, s, space, corner, style));
                        }
                        PathPiece::Svg { t, v } => {
                            let vals: Vec<f64> = v
                                .iter()
                                .map(|e| e.eval(s_knots, s, space, corner))
                                .collect();
                            out.push_str(&format_template(t, &vals));
                        }
                        PathPiece::Grid(g) => {
                            out.push_str(&g.eval(s_knots, s, corner, smooth, space));
                        }
                    }
                }
                out
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CutRecipe {
    pub d: PathExpr,
    pub w: ScalarExpr,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct LayerRecipe {
    pub d: PathExpr,
    pub k: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub n: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tf: Option<PathExpr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sc: Option<ScalarExpr>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub butt: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub gap: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub occ: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub ghost: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free: Option<[bool; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<PathExpr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whole: Option<PathExpr>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "cutD")]
    pub cut_d: Option<PathExpr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<CutRecipe>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<[ScalarExpr; 2]>,
    /// Optional stroke range `[s_min, s_max]` (`s <= s_max` when `s_min <= 0`, else `s > s_min && s <= s_max`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sr: Option<[f64; 2]>,
    /// Optional per-regime stroke knots overriding `IconRecipe.sk`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sk: Option<Vec<f64>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct AreaRecipe {
    pub n: String,
    pub d: PathExpr,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct DrawRecipe {
    pub layers: Vec<LayerRecipe>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<AreaRecipe>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct TidySpec {
    pub hook: f64,
    pub scrap: f64,
}

impl TidySpec {
    pub fn to_opts(&self, styled: bool) -> TidyOpts {
        TidyOpts {
            hook: self.hook,
            scrap: self.scrap,
            styled,
        }
    }
}

/// Precomputed `spacing.mjs::movesOf(icon)` at `AT = 2.0` (100% independent of `style`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct IconMoves {
    /// Union-find group root index for each visible outline layer at `AT = 2.0`.
    pub roots: Vec<usize>,
    /// Target `[dx, dy]` displacement at `near = 1.0` for each top-level group (`host == None`).
    pub tops: Vec<[f64; 2]>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct AiFillSpec {
    #[serde(default, skip_serializing_if = "is_false")]
    pub run_all: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub run: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_ends: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct IconRecipe {
    pub sk: Vec<f64>,
    pub o_round: DrawRecipe,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub o_flat: Option<DrawRecipe>,
    pub f_round: DrawRecipe,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub f_flat: Option<DrawRecipe>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub level: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trim: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_tidy: Option<TidySpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_tidy: Option<TidySpec>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub notched: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_fill: Option<AiFillSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moves: Option<IconMoves>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub fit_w: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub fit_p: bool,
}

pub(crate) fn style_axes(style: Option<&ActiveStyle>) -> (f64, f64, f64, bool) {
    match style {
        None => (1.0, 1.0, 1.0, false),
        Some(st) => {
            let corner = match st.corner {
                Some(c) if c.max == 0.0 => c.min.clamp(0.0, 1.0),
                Some(c) => c.scale.clamp(0.0, 1.0),
                None => 1.0,
            };
            let smooth = st.smooth.axis.clamp(0.0, 1.0);
            let space = st.space.axis.clamp(0.0, 1.0);
            (corner, smooth, space, st.cap_flat || st.join_miter)
        }
    }
}

impl IconRecipe {
    fn select_draw(&self, variant_is_fill: bool, is_flat: bool) -> &DrawRecipe {
        if variant_is_fill {
            if is_flat {
                self.f_flat.as_ref().unwrap_or(&self.f_round)
            } else {
                &self.f_round
            }
        } else if is_flat {
            self.o_flat.as_ref().unwrap_or(&self.o_round)
        } else {
            &self.o_round
        }
    }

    /// Evaluates `icon.draw(geo(s), { variant })` (including deferred icon-level `notched` and `own_tidy`).
    pub fn draw_raw(
        &self,
        s: f64,
        variant_is_fill: bool,
        style: Option<&ActiveStyle>,
    ) -> Vec<RawLayer> {
        let (corner, smooth, space, is_flat) = style_axes(style);
        let recipe = self.select_draw(variant_is_fill, is_flat);
        let mut out = Vec::with_capacity(recipe.layers.len());

        for lr in &recipe.layers {
            if let Some([s_min, s_max]) = lr.sr {
                let in_range = if s_min <= 0.0 {
                    s <= s_max
                } else {
                    s > s_min && s <= s_max
                };
                if !in_range {
                    continue;
                }
            }
            let sk = lr.sk.as_deref().unwrap_or(&self.sk);
            let d = lr.d.eval(sk, s, corner, smooth, space, style);
            let edge = lr
                .edge
                .as_ref()
                .map(|e| e.eval(sk, s, corner, smooth, space, style))
                .filter(|s| !s.is_empty());
            let whole = lr
                .whole
                .as_ref()
                .map(|e| e.eval(sk, s, corner, smooth, space, style))
                .filter(|s| !s.is_empty());
            let cut_d = lr
                .cut_d
                .as_ref()
                .map(|e| e.eval(sk, s, corner, smooth, space, style))
                .filter(|s| !s.is_empty());
            let cut = lr.cut.as_ref().and_then(|c| {
                let cd = c.d.eval(sk, s, corner, smooth, space, style);
                (!cd.is_empty()).then(|| RawCut {
                    d: cd,
                    w: c.w.eval(sk, s, space, corner),
                })
            });
            if d.is_empty() && cut_d.is_none() && cut.is_none() {
                continue;
            }
            let tf = lr
                .tf
                .as_ref()
                .map(|e| e.eval(sk, s, corner, smooth, space, style))
                .filter(|s| !s.is_empty());
            let sc = lr.sc.as_ref().map(|e| e.eval(sk, s, space, corner));
            let at = lr
                .at
                .as_ref()
                .map(|[ax, ay]| [ax.eval(sk, s, space, corner), ay.eval(sk, s, space, corner)]);
            out.push(RawLayer {
                d,
                k: lr.k.clone(),
                n: lr.n.clone(),
                role: lr.role.clone(),
                part: lr.part.clone(),
                only: lr.only.clone(),
                on: lr.on.clone(),
                tf,
                sc,
                cap_butt: lr.butt,
                gap: lr.gap,
                occ: lr.occ,
                ghost: lr.ghost,
                level: false,
                trim: false,
                through: false,
                ends: lr.ends.clone(),
                free_override: lr.free,
                edge,
                whole,
                cut_d,
                cut,
                at,
                fit_by: None,
                exact_d: false,
            });
        }

        if self.notched && variant_is_fill {
            out = super::pipeline::apply_notched_fill(out, s, style);
        }
        if let Some(ai_fill) = &self.ai_fill
            && variant_is_fill
        {
            out = super::pipeline::apply_ai_fill(out, s, style, ai_fill);
        }
        if let Some(own) = &self.own_tidy
            && !variant_is_fill
        {
            out = super::tidy::tidy_layers(out, s, false, style, own.to_opts(false));
        }
        out
    }

    pub fn draw_areas(&self, s: f64, style: Option<&ActiveStyle>) -> Vec<RawArea> {
        let (corner, smooth, space, is_flat) = style_axes(style);
        let recipe = self.select_draw(false, is_flat);
        recipe
            .areas
            .iter()
            .map(|a| RawArea {
                n: a.n.clone(),
                d: a.d.eval(&self.sk, s, corner, smooth, space, style),
                tf: None,
            })
            .collect()
    }

    /// Streams distinct normalized `LineShape` probe points from valid `FallbackGridExpr`s across
    /// the recipe's layers and areas, short-circuiting immediately when `pred` returns `true`.
    ///
    /// Visits every explicit `(ck, smk, spk)` knot declared in each individual grid (bounded
    /// linearly by `g.cells.len()`), plus the continuous and discrete midpoint representatives
    /// of multi-grid Voronoi cell intersections (after collapsing identical adjacent slices)
    /// when the reduced cross-grid cell product is `<= 256`.
    pub fn any_grid_probe_shape(
        &self,
        seen: &mut std::collections::HashSet<u64>,
        mut pred: impl FnMut(super::LineShape) -> bool,
    ) -> bool {
        const SEEN_CAP: usize = 4096;
        const MAX_MULTI_GRID_VORONOI_CELLS: usize = 256;

        let push_clamped_candidates =
            |v: f64, vals: &mut Vec<f32>, bits: &mut std::collections::HashSet<u32>| {
                let mut push = |cand: f32| {
                    let norm = super::LineShape::new(cand, 0.0, 0.0, super::LineCap::Round).corner;
                    if bits.insert(norm.to_bits()) {
                        vals.push(norm);
                    }
                };
                if !v.is_finite() {
                    push(1.0);
                    return;
                }
                let clamped = v.clamp(0.0, 1.0);
                push(clamped as f32);
                let scaled = clamped * 1000.0;
                if (scaled - scaled.round()).abs() > 1e-9 {
                    push((scaled.floor() / 1000.0) as f32);
                    push((scaled.ceil() / 1000.0) as f32);
                }
            };
        let dedup_axis = |axis: &[f64]| -> Vec<f32> {
            let mut vals = Vec::<f32>::new();
            let mut bits = std::collections::HashSet::<u32>::new();
            for &v in axis {
                push_clamped_candidates(v, &mut vals, &mut bits);
            }
            vals
        };
        let slice_differs = |g: &FallbackGridExpr, ns: usize, axis_id: u8, idx: usize| -> bool {
            let nc = g.ck.len();
            let nsm = g.smk.len();
            let nsp = g.spk.len();
            let idx_of = |si: usize, ci: usize, mi: usize, pi: usize| -> usize {
                (((si * nc + ci) * nsm + mi) * nsp) + pi
            };
            let cell_eq = |a: usize, b: usize| -> bool {
                g.cells[a].k == g.cells[b].k && g.cells[a].v == g.cells[b].v
            };
            match axis_id {
                0 => {
                    for si in 0..ns {
                        for mi in 0..nsm {
                            for pi in 0..nsp {
                                if !cell_eq(idx_of(si, idx, mi, pi), idx_of(si, idx + 1, mi, pi)) {
                                    return true;
                                }
                            }
                        }
                    }
                    false
                }
                1 => {
                    for si in 0..ns {
                        for ci in 0..nc {
                            for pi in 0..nsp {
                                if !cell_eq(idx_of(si, ci, idx, pi), idx_of(si, ci, idx + 1, pi)) {
                                    return true;
                                }
                            }
                        }
                    }
                    false
                }
                _ => {
                    for si in 0..ns {
                        for ci in 0..nc {
                            for mi in 0..nsm {
                                if !cell_eq(idx_of(si, ci, mi, idx), idx_of(si, ci, mi, idx + 1)) {
                                    return true;
                                }
                            }
                        }
                    }
                    false
                }
            }
        };
        let voronoi_axis_reps =
            |grids: &[(&FallbackGridExpr, usize)], axis_id: u8| -> (usize, Vec<f32>) {
                let f_of = |m: usize| -> f32 { (super::round3(m as f64 / 1000.0)) as f32 };
                let x_of = |m: usize| -> f64 { super::round3((f_of(m) as f64).clamp(0.0, 1.0)) };
                let mut split_after = [false; 1000];
                let mut min_cut = [f64::INFINITY; 1000];
                let mut max_cut = [f64::NEG_INFINITY; 1000];
                let mut split_count = 0usize;
                for &(g, ns) in grids {
                    let axis = match axis_id {
                        0 => g.ck.as_slice(),
                        1 => g.smk.as_slice(),
                        _ => g.spk.as_slice(),
                    };
                    if axis.len() <= 1 {
                        continue;
                    }
                    let mut class = vec![0u32; axis.len()];
                    for idx in 0..(axis.len() - 1) {
                        class[idx + 1] = class[idx] + u32::from(slice_differs(g, ns, axis_id, idx));
                    }
                    if class[axis.len() - 1] == 0 {
                        continue;
                    }
                    let near_at = |m: usize| -> usize {
                        let (i0, i1, t) = bracket_axis(axis, x_of(m));
                        if t < 0.5 { i0 } else { i1 }
                    };
                    if axis.iter().all(|v| v.is_finite()) {
                        let c0 = class[near_at(0)];
                        let c1000 = class[near_at(1000)];
                        if c0 != c1000 {
                            let mut stack = Vec::<(usize, u32, usize, u32)>::with_capacity(16);
                            stack.push((0, c0, 1000, c1000));
                            while let Some((lo, clo, hi, chi)) = stack.pop() {
                                if clo == chi {
                                    continue;
                                }
                                if lo + 1 == hi {
                                    if !split_after[lo] {
                                        split_after[lo] = true;
                                        split_count += 1;
                                        if 1 + split_count > MAX_MULTI_GRID_VORONOI_CELLS {
                                            return (MAX_MULTI_GRID_VORONOI_CELLS + 1, Vec::new());
                                        }
                                    }
                                    continue;
                                }
                                let mid = (lo + hi) / 2;
                                let cmid = class[near_at(mid)];
                                if cmid != chi {
                                    stack.push((mid, cmid, hi, chi));
                                }
                                if clo != cmid {
                                    stack.push((lo, clo, mid, cmid));
                                }
                            }
                        }
                        if axis.windows(2).all(|w| w[0] <= w[1]) {
                            for idx in 0..(axis.len() - 1) {
                                if class[idx] == class[idx + 1] {
                                    continue;
                                }
                                let c = if (axis[idx + 1] - axis[idx]).abs() < 1e-12 {
                                    axis[idx + 1]
                                } else {
                                    (axis[idx] + axis[idx + 1]) * 0.5
                                }
                                .clamp(0.0, 1.0);
                                let m_cand = ((c * 1000.0).floor() as isize).clamp(0, 999) as usize;
                                for m in m_cand.saturating_sub(2)..=(m_cand + 2).min(999) {
                                    if near_at(m) <= idx && near_at(m + 1) > idx {
                                        min_cut[m] = min_cut[m].min(c);
                                        max_cut[m] = max_cut[m].max(c);
                                        break;
                                    }
                                }
                            }
                        }
                    } else {
                        let mut prev = class[near_at(0)];
                        for m in 0..1000 {
                            let next = class[near_at(m + 1)];
                            if next != prev {
                                if !split_after[m] {
                                    split_after[m] = true;
                                    split_count += 1;
                                    if 1 + split_count > MAX_MULTI_GRID_VORONOI_CELLS {
                                        return (MAX_MULTI_GRID_VORONOI_CELLS + 1, Vec::new());
                                    }
                                }
                                prev = next;
                            }
                        }
                    }
                }
                let cell_count = 1 + split_count;
                let mut vals = Vec::<f32>::with_capacity(cell_count);
                let mut seen_m = [false; 1001];
                let mut emit_run = |m_lo: usize, m_hi: usize| {
                    let cont_a = if m_lo == 0 {
                        0.0
                    } else if max_cut[m_lo - 1].is_finite() {
                        max_cut[m_lo - 1]
                    } else {
                        (x_of(m_lo - 1) + x_of(m_lo)) * 0.5
                    };
                    let cont_b = if m_hi == 1000 {
                        1.0
                    } else if min_cut[m_hi].is_finite() {
                        min_cut[m_hi]
                    } else {
                        (x_of(m_hi) + x_of(m_hi + 1)) * 0.5
                    };
                    let mid = ((cont_a + cont_b) * 0.5).clamp(x_of(m_lo), x_of(m_hi));
                    let scaled = mid * 1000.0;
                    let mut push_m = |m_idx: isize| {
                        let m = m_idx.clamp(m_lo as isize, m_hi as isize) as usize;
                        if !seen_m[m] {
                            seen_m[m] = true;
                            vals.push(f_of(m));
                        }
                    };
                    push_m(scaled.round() as isize);
                    if (scaled - scaled.round()).abs() > 1e-9 {
                        push_m(scaled.floor() as isize);
                        push_m(scaled.ceil() as isize);
                    }
                    push_m(((m_lo + m_hi) / 2) as isize);
                    push_m(((m_lo + m_hi + 1) / 2) as isize);
                };
                let mut run_start = 0usize;
                for (m, &is_split) in split_after.iter().enumerate() {
                    if is_split {
                        emit_run(run_start, m);
                        run_start = m + 1;
                    }
                }
                emit_run(run_start, 1000);
                (cell_count, vals)
            };

        let mut test_product = |cks: &[f32],
                                smks: &[f32],
                                spks: &[f32],
                                caps: &[super::LineCap],
                                pred: &mut dyn FnMut(super::LineShape) -> bool|
         -> bool {
            for &cap in caps {
                for &c in cks {
                    for &sm in smks {
                        for &sp in spks {
                            let sh = super::LineShape::new(c, sm, sp, cap);
                            let bits = sh.cache_bits();
                            let is_new = if seen.len() < SEEN_CAP {
                                seen.insert(bits)
                            } else {
                                !seen.contains(&bits)
                            };
                            if is_new && pred(sh) {
                                return true;
                            }
                        }
                    }
                }
            }
            false
        };

        let mut check_draw = |layers: &[LayerRecipe],
                              areas: &[AreaRecipe],
                              caps: &[super::LineCap],
                              pred: &mut dyn FnMut(super::LineShape) -> bool|
         -> bool {
            let mut grids = Vec::<(&FallbackGridExpr, usize)>::new();
            for lr in layers {
                let ns = lr.sk.as_ref().map_or(self.sk.len(), Vec::len);
                if ns == 0 {
                    continue;
                }
                for expr in std::iter::once(&lr.d)
                    .chain(lr.edge.as_ref())
                    .chain(lr.whole.as_ref())
                    .chain(lr.cut_d.as_ref())
                    .chain(lr.cut.as_ref().map(|c| &c.d))
                    .chain(lr.tf.as_ref())
                {
                    let PathExpr::Pieces(pieces) = expr else {
                        continue;
                    };
                    for piece in pieces {
                        let PathPiece::Grid(g) = piece else {
                            continue;
                        };
                        let Some(req) = ns
                            .checked_mul(g.ck.len())
                            .and_then(|v| v.checked_mul(g.smk.len()))
                            .and_then(|v| v.checked_mul(g.spk.len()))
                            .filter(|&v| v > 0)
                        else {
                            continue;
                        };
                        if g.cells.len() >= req {
                            grids.push((g, ns));
                        }
                    }
                }
            }
            if !self.sk.is_empty() {
                let ns = self.sk.len();
                for area in areas {
                    let PathExpr::Pieces(pieces) = &area.d else {
                        continue;
                    };
                    for piece in pieces {
                        let PathPiece::Grid(g) = piece else {
                            continue;
                        };
                        let Some(req) = ns
                            .checked_mul(g.ck.len())
                            .and_then(|v| v.checked_mul(g.smk.len()))
                            .and_then(|v| v.checked_mul(g.spk.len()))
                            .filter(|&v| v > 0)
                        else {
                            continue;
                        };
                        if g.cells.len() >= req {
                            grids.push((g, ns));
                        }
                    }
                }
            }
            for &(g, _) in &grids {
                let cks = dedup_axis(&g.ck);
                let smks = dedup_axis(&g.smk);
                let spks = dedup_axis(&g.spk);
                if test_product(&cks, &smks, &spks, caps, pred) {
                    return true;
                }
            }
            if grids.len() >= 2 {
                let (cells_c, rep_c) = voronoi_axis_reps(&grids, 0);
                let (cells_sm, rep_sm) = voronoi_axis_reps(&grids, 1);
                let (cells_sp, rep_sp) = voronoi_axis_reps(&grids, 2);
                if cells_c.saturating_mul(cells_sm).saturating_mul(cells_sp)
                    <= MAX_MULTI_GRID_VORONOI_CELLS
                    && test_product(&rep_c, &rep_sm, &rep_sp, caps, pred)
                {
                    return true;
                }
            }
            false
        };

        let both_caps = &[super::LineCap::Round, super::LineCap::Flat];
        if check_draw(
            &self.o_round.layers,
            &self.o_round.areas,
            both_caps,
            &mut pred,
        ) {
            return true;
        }
        if let Some(flat) = &self.o_flat
            && check_draw(
                &flat.layers,
                &flat.areas,
                &[super::LineCap::Flat],
                &mut pred,
            )
        {
            return true;
        }
        if check_draw(&self.f_round.layers, &[], both_caps, &mut pred) {
            return true;
        }
        if let Some(flat) = &self.f_flat
            && check_draw(&flat.layers, &[], &[super::LineCap::Flat], &mut pred)
        {
            return true;
        }
        false
    }

    pub(crate) fn approx_heap_bytes(&self) -> usize {
        fn scalar_bytes(s: &ScalarExpr) -> usize {
            match s {
                ScalarExpr::Const(_) => 0,
                ScalarExpr::Table(v) => v.capacity().saturating_mul(std::mem::size_of::<f64>()),
            }
        }
        fn poly_bytes(p: &PolyPieceExpr) -> usize {
            let mut b = p
                .pts
                .capacity()
                .saturating_mul(std::mem::size_of::<PolyVertexExpr>())
                .saturating_add(scalar_bytes(&p.h));
            for pt in &p.pts {
                b = b
                    .saturating_add(scalar_bytes(&pt.x))
                    .saturating_add(scalar_bytes(&pt.y))
                    .saturating_add(scalar_bytes(&pt.c))
                    .saturating_add(pt.fw.as_ref().map_or(0, scalar_bytes));
            }
            if let Some([s0, s1, s2]) = &p.sc {
                b = b
                    .saturating_add(scalar_bytes(s0))
                    .saturating_add(scalar_bytes(s1))
                    .saturating_add(scalar_bytes(s2));
            }
            b
        }
        fn grid_bytes(g: &FallbackGridExpr) -> usize {
            let mut b =
                g.ck.capacity()
                    .saturating_add(g.smk.capacity())
                    .saturating_add(g.spk.capacity())
                    .saturating_mul(std::mem::size_of::<f64>())
                    .saturating_add(
                        g.skels
                            .capacity()
                            .saturating_mul(std::mem::size_of::<String>()),
                    )
                    .saturating_add(
                        g.cells
                            .capacity()
                            .saturating_mul(std::mem::size_of::<FallbackCell>()),
                    );
            for s in &g.skels {
                b = b.saturating_add(s.capacity());
            }
            for c in &g.cells {
                b = b.saturating_add(c.v.capacity().saturating_mul(std::mem::size_of::<f64>()));
            }
            b
        }
        fn path_bytes(e: &PathExpr) -> usize {
            match e {
                PathExpr::Const(s) => s.capacity(),
                PathExpr::Pieces(ps) => {
                    let mut b = ps
                        .capacity()
                        .saturating_mul(std::mem::size_of::<PathPiece>());
                    for p in ps {
                        match p {
                            PathPiece::Poly(poly) => b = b.saturating_add(poly_bytes(poly)),
                            PathPiece::Svg { t, v } => {
                                b = b.saturating_add(t.capacity()).saturating_add(
                                    v.capacity()
                                        .saturating_mul(std::mem::size_of::<ScalarExpr>()),
                                );
                                for s in v {
                                    b = b.saturating_add(scalar_bytes(s));
                                }
                            }
                            PathPiece::Grid(g) => b = b.saturating_add(grid_bytes(g)),
                        }
                    }
                    b
                }
            }
        }
        fn draw_bytes(d: &DrawRecipe) -> usize {
            let mut b = d
                .layers
                .capacity()
                .saturating_mul(std::mem::size_of::<LayerRecipe>())
                .saturating_add(
                    d.areas
                        .capacity()
                        .saturating_mul(std::mem::size_of::<AreaRecipe>()),
                );
            for l in &d.layers {
                b = b
                    .saturating_add(path_bytes(&l.d))
                    .saturating_add(l.k.capacity())
                    .saturating_add(l.n.as_ref().map_or(0, String::capacity))
                    .saturating_add(l.role.as_ref().map_or(0, String::capacity))
                    .saturating_add(l.part.as_ref().map_or(0, String::capacity))
                    .saturating_add(l.only.as_ref().map_or(0, String::capacity))
                    .saturating_add(l.on.as_ref().map_or(0, String::capacity))
                    .saturating_add(l.ends.as_ref().map_or(0, String::capacity))
                    .saturating_add(l.tf.as_ref().map_or(0, path_bytes))
                    .saturating_add(l.sc.as_ref().map_or(0, scalar_bytes))
                    .saturating_add(l.edge.as_ref().map_or(0, path_bytes))
                    .saturating_add(l.whole.as_ref().map_or(0, path_bytes))
                    .saturating_add(l.cut_d.as_ref().map_or(0, path_bytes))
                    .saturating_add(
                        l.cut
                            .as_ref()
                            .map_or(0, |c| path_bytes(&c.d).saturating_add(scalar_bytes(&c.w))),
                    )
                    .saturating_add(
                        l.at.as_ref()
                            .map_or(0, |[a, b]| scalar_bytes(a).saturating_add(scalar_bytes(b))),
                    )
                    .saturating_add(l.sk.as_ref().map_or(0, |v| {
                        v.capacity().saturating_mul(std::mem::size_of::<f64>())
                    }));
            }
            for a in &d.areas {
                b = b
                    .saturating_add(a.n.capacity())
                    .saturating_add(path_bytes(&a.d));
            }
            b
        }
        fn str_vec_bytes(v: &[String], cap: usize) -> usize {
            let mut b = cap.saturating_mul(std::mem::size_of::<String>());
            for s in v {
                b = b.saturating_add(s.capacity());
            }
            b
        }

        let mut b = self
            .sk
            .capacity()
            .saturating_mul(std::mem::size_of::<f64>())
            .saturating_add(draw_bytes(&self.o_round))
            .saturating_add(self.o_flat.as_ref().map_or(0, draw_bytes))
            .saturating_add(draw_bytes(&self.f_round))
            .saturating_add(self.f_flat.as_ref().map_or(0, draw_bytes))
            .saturating_add(
                self.light
                    .as_ref()
                    .map_or(0, |v| str_vec_bytes(v, v.capacity())),
            )
            .saturating_add(
                self.tint
                    .as_ref()
                    .map_or(0, |v| str_vec_bytes(v, v.capacity())),
            )
            .saturating_add(str_vec_bytes(&self.level, self.level.capacity()))
            .saturating_add(str_vec_bytes(&self.trim, self.trim.capacity()))
            .saturating_add(self.ends.as_ref().map_or(0, String::capacity))
            .saturating_add(
                self.parts
                    .capacity()
                    .saturating_mul(std::mem::size_of::<Vec<String>>()),
            );
        for grp in &self.parts {
            b = b.saturating_add(str_vec_bytes(grp, grp.capacity()));
        }
        if let Some(m) = &self.moves {
            b = b
                .saturating_add(
                    m.roots
                        .capacity()
                        .saturating_mul(std::mem::size_of::<usize>()),
                )
                .saturating_add(
                    m.tops
                        .capacity()
                        .saturating_mul(std::mem::size_of::<[f64; 2]>()),
                );
        }
        b
    }
}
