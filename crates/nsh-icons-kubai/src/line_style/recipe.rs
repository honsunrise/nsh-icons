//! Compact AOT geometric recipe schema and evaluator for Kubai Line icons.
//!
//! Extracted from upstream `styles/line/icons.mjs` at build time (`cargo xtask kubai generate`)
//! and evaluated in pure Rust for any continuous `(stroke_width, corner, smooth, space, cap)`.

use serde::{Deserialize, Serialize};

use crate::svg_path::push_num;

use super::{
    ActiveStyle,
    geom::{RawArea, RawCut, RawLayer, scale_path_exact},
    smooth::{
        CornerMode, PolyPt, back_tri, open_box, poly, strip_head_m, to_ends,
    },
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
    pub fn eval(
        &self,
        s_knots: &[f64],
        s: f64,
        corner: f64,
        smooth: f64,
        space: f64,
    ) -> String {
        let ns = s_knots.len();
        let nc = self.ck.len();
        let nsm = self.smk.len();
        let nsp = self.spk.len();
        if ns == 0 || nc == 0 || nsm == 0 || nsp == 0 || self.cells.is_empty() {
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
            let smooth = ((st.smooth.run - 1.0) / 0.8).clamp(0.0, 1.0);
            let space = ((st.space.gap[0] - 0.25) / 0.25).clamp(0.0, 1.0);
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
            let at = lr.at.as_ref().map(|[ax, ay]| {
                [
                    ax.eval(sk, s, space, corner),
                    ay.eval(sk, s, space, corner),
                ]
            });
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
            });
        }

        if self.notched && variant_is_fill {
            out = super::pipeline::apply_notched_fill(out, s, style);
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
}
