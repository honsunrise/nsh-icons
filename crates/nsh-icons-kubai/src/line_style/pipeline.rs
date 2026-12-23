//! Full Kubai Line Style Engine pipeline (`spacing.mjs` + `kit.mjs` `layersRaw`,
//! `fitOf`, `partFits`, `freeEnds`, `coverCorners`, `holdEnds`, `flatEnds`,
//! `cutPoints`, `levelClips`, `bandOn`, and `litClips`).

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    f64::consts::{PI, TAU},
    fmt::Write as _,
};

use crate::{
    line::{LineFx, Variant, motion_poses_for_clips},
    svg_path::{fmt_num, push_num},
};

use super::{
    ActiveStyle, LineShape, band_cap, clear_of, counter_of, gap_of, js_round, round3, round4,
    style_at,
    geom::{
        AccelPolys, FitTransform, RawArea, RawCut, RawLayer, SvgCmd, away_from, circ_path,
        distance, ends_with_z, fit_ends, flatten, heights_meet, ink_box_of, ink_middle, inside,
        less_disc, level_ends_of_layer, mass_of, parse_path, placed, sample_of, scale_path_exact,
        segments_of_strict, split_subpaths, trim_corners_of_layer, trim_for_badge,
    },
    recipe::IconRecipe,
    tidy::{HOOK, SCRAP, TidyOpts, tidy_layers},
};

const SPACING_CORNER: f64 = 0.8;
const SPACING_FAR: f64 = 3.0;
const SPACING_LEAST: f64 = 1.0;
const SPACING_EPS: f64 = 0.06;

const FIT_SLACK: f64 = 0.02;
const FIT_OVER: f64 = 0.035;
const FIT_HEAVIEST: f64 = 4.5;
const FIT_MOVE: f64 = 0.5;

const JOINT_APART: f64 = 0.6;
const OVERHANG_BY: f64 = 0.5;
const OVERHANG_ACROSS: f64 = 0.9;
const END_CLOSE: f64 = 0.4;
const NICK: f64 = 0.03;
const ACROSS_CUT: f64 = 0.02;
const SHORT_SEG: f64 = 0.2;
const CUSP_DEG: f64 = 12.0;

#[derive(Clone, Debug)]
pub(crate) struct PreparedCut {
    pub d: String,
    pub w: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct PreparedLayer {
    pub raw_d: String,
    pub d0: String,
    pub d: String,
    pub d_band_cache: Vec<(usize, String, f64)>,
    pub k: String,
    pub key: String,
    pub part: String,
    pub lit: bool,
    pub tint: bool,
    pub tint_d: String,
    pub ghost: bool,
    pub gap: bool,
    pub occ: bool,
    pub through: bool,
    pub trim: bool,
    pub butt: bool,
    pub on: Option<String>,
    pub tf: Option<String>,
    pub sc: Option<f64>,
    pub cut_d: Option<String>,
    pub cut: Option<PreparedCut>,
    pub fit_by: Option<FitTransform>,
    pub level_clips: Vec<String>,
    pub band_level_clips: HashMap<usize, Vec<String>>,
    pub clip: Vec<[String; 3]>,
}

#[derive(Clone, Debug)]
pub(crate) struct PreparedArea {
    pub key: String,
    pub d: String,
    pub tf: Option<String>,
    pub fit_by: Option<FitTransform>,
}

#[derive(Clone, Debug)]
pub(crate) struct PreparedSnap {
    pub s_eff: f64,
    pub join_miter: bool,
    pub miter_limit: f64,
    pub cap_flat: bool,
    pub band_cap_str: &'static str,
    pub whole_fit: Option<FitTransform>,
    pub layers: Vec<PreparedLayer>,
    pub areas: Vec<PreparedArea>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct SnapCacheKey {
    record_hash: u64,
    s_milli: u32,
    geo_milli: u32,
    variant: u8,
    shape_bits: u64,
}

const SNAP_CACHE_CAP: usize = 256;

thread_local! {
    static SNAP_CACHE: RefCell<(HashMap<SnapCacheKey, (PreparedSnap, u64)>, u64)> =
        RefCell::new((HashMap::new(), 0));
}

pub(crate) fn prepare_snap_cached(
    record_hash: u64,
    recipe: &IconRecipe,
    fx: &[LineFx],
    s_stroke: f64,
    s_geo: f64,
    variant: Variant,
    shape: LineShape,
) -> PreparedSnap {
    let key = SnapCacheKey {
        record_hash,
        s_milli: (s_stroke * 1000.0).round() as u32,
        geo_milli: (s_geo * 1000.0).round() as u32,
        variant: variant as u8,
        shape_bits: shape.cache_bits(),
    };
    if let Some(hit) = SNAP_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        guard.1 = guard.1.wrapping_add(1);
        let tick = guard.1;
        guard.0.get_mut(&key).map(|entry| {
            entry.1 = tick;
            entry.0.clone()
        })
    }) {
        return hit;
    }

    let snap = prepare_snap(recipe, fx, s_stroke, s_geo, variant, shape);
    SNAP_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        if guard.0.len() >= SNAP_CACHE_CAP {
            let mut entries: Vec<(u64, SnapCacheKey)> =
                guard.0.iter().map(|(k, (_, ts))| (*ts, *k)).collect();
            entries.select_nth_unstable_by_key(64, |(ts, _)| *ts);
            for &(_, k) in &entries[..64] {
                guard.0.remove(&k);
            }
        }
        guard.1 = guard.1.wrapping_add(1);
        let tick = guard.1;
        guard.0.insert(key, (snap.clone(), tick));
    });
    snap
}

fn push_pt(out: &mut String, x: f64, y: f64) {
    push_num(out, x);
    out.push(' ');
    push_num(out, y);
}

fn parse_disc_radius(cut_d: &str) -> Option<f64> {
    let a_pos = cut_d.find('A')?;
    let rest = cut_d[a_pos + 1..].trim_start();
    let end = rest
        .find(|c: char| c.is_whitespace() || c == ',')
        .unwrap_or(rest.len());
    rest[..end].parse::<f64>().ok()
}

pub(crate) fn apply_notched_fill(
    layers: Vec<RawLayer>,
    s: f64,
    style: Option<&ActiveStyle>,
) -> Vec<RawLayer> {
    let layers = open_notch(layers, s, style);
    let Some(badge_idx) = layers.iter().position(|l| l.n.as_deref() == Some("badge")) else {
        return layers;
    };
    let (Some([x, y]), Some(r)) = (
        layers[badge_idx].at,
        layers[badge_idx].cut_d.as_deref().and_then(parse_disc_radius),
    ) else {
        return layers;
    };
    let h = s * 0.5;
    let styled = style.is_some();
    layers
        .into_iter()
        .enumerate()
        .map(|(idx, mut l)| {
            if idx != badge_idx && l.k == "shell" && l.on.is_none() {
                l.d = less_disc(&l.d, x, y, r + h, false, styled);
            }
            l
        })
        .collect()
}

fn miter_tips_of(layers: &[RawLayer], s: f64, style: Option<&ActiveStyle>) -> Vec<[f64; 2]> {
    let mut tips = Vec::new();
    if style.is_some_and(|st| st.join_miter) {
        let non_solid: Vec<RawLayer> = layers
            .iter()
            .filter(|l| l.k != "solid")
            .cloned()
            .collect();
        ink_box_of(&non_solid, s, style, Some(&mut tips));
    }
    for t in &mut tips {
        t[0] = round3(t[0]);
        t[1] = round3(t[1]);
    }
    tips
}

/// Direct port of `kit.mjs::openNotch`.
pub(crate) fn open_notch(
    layers: Vec<RawLayer>,
    s: f64,
    style: Option<&ActiveStyle>,
) -> Vec<RawLayer> {
    let near = style.map(|st| st.space.near).unwrap_or(0.0);
    if near == 0.0 {
        return layers;
    }
    let marks: Vec<RawLayer> = layers
        .iter()
        .filter(|l| l.part.as_deref() == Some("badge") && l.tf.is_none() && !l.d.is_empty())
        .cloned()
        .collect();
    if marks.is_empty() {
        return layers;
    }
    let tips = miter_tips_of(&marks, s, style);
    layers
        .into_iter()
        .map(|mut l| {
            if l.part.as_deref() != Some("badge") || l.tf.is_some() {
                return l;
            }
            let Some(cut_d) = l.cut_d.as_deref() else {
                return l;
            };
            let cmds = parse_path(cut_d);
            if cmds.len() != 4
                || cmds[0].c != b'M'
                || cmds[1].c != b'A'
                || cmds[2].c != b'A'
                || cmds[3].c != b'Z'
            {
                return l;
            }
            let x0 = cmds[0].a[0];
            let y = cmds[0].a[1];
            let r = cmds[1].a[0];
            let x = round3(x0 + r);
            let is_circ = r > 0.0
                && (cmds[1].a[1] - r).abs() < 2e-3
                && (cmds[1].a[5] - (x + r)).abs() < 3e-3
                && (cmds[1].a[6] - y).abs() < 2e-3
                && (cmds[2].a[0] - r).abs() < 2e-3
                && (cmds[2].a[5] - x0).abs() < 3e-3
                && (cmds[2].a[6] - y).abs() < 2e-3;
            if !is_circ {
                return l;
            }
            let far = |p: [f64; 2]| (p[0] - x).hypot(p[1] - y);
            let mut reach = 0.0_f64;
            for m in &marks {
                let pad = if m.k == "solid" { 0.0 } else { s * 0.5 };
                for poly in flatten(&m.d) {
                    for p in poly {
                        reach = reach.max(far(p) + pad);
                    }
                }
            }
            for &tp in &tips {
                reach = reach.max(far(tp));
            }
            if reach + SPACING_CORNER > r {
                l.cut_d = Some(circ_path(
                    x,
                    y,
                    round3(r + near * (reach + SPACING_CORNER - r)),
                ));
            }
            l
        })
        .collect()
}

fn compose_fit(outer: FitTransform, inner: Option<FitTransform>) -> FitTransform {
    match inner {
        None => outer,
        Some(i) => FitTransform {
            k: outer.k * i.k,
            dx: outer.dx + outer.k * i.dx,
            dy: outer.dy + outer.k * i.dy,
        },
    }
}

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

pub(crate) fn scale_raw_layer(mut l: RawLayer, f: FitTransform) -> RawLayer {
    l.fit_by = Some(compose_fit(f, l.fit_by));
    if let Some(tf) = l.tf {
        l.tf = Some(format!(
            "translate({} {}) scale({}) {tf}",
            fmt_num(f.dx),
            fmt_num(f.dy),
            fmt_num4(f.k)
        ));
        l.sc = Some(l.sc.unwrap_or(1.0) * f.k);
    } else {
        if !l.d.is_empty() {
            l.d = scale_path_exact(&l.d, f.k, f.dx, f.dy);
        }
        if let Some(w) = l.whole {
            l.whole = Some(scale_path_exact(&w, f.k, f.dx, f.dy));
        }
        if let Some(cd) = l.cut_d {
            l.cut_d = Some(scale_path_exact(&cd, f.k, f.dx, f.dy));
        }
        if let Some(cut) = l.cut {
            l.cut = Some(RawCut {
                d: scale_path_exact(&cut.d, f.k, f.dx, f.dy),
                w: cut.w * f.k,
            });
        }
        if let Some([ax, ay]) = l.at {
            l.at = Some([ax * f.k + f.dx, ay * f.k + f.dy]);
        }
    }
    l
}

// ---- spacing.mjs::spaced -----------------------------------------------------------------------

struct SpaceSample {
    polys: Vec<Vec<[f64; 2]>>,
    accel: AccelPolys,
    pts: Vec<[f64; 2]>,
    r: f64,
    box4: [f64; 4],
    name: Option<String>,
}

struct Contact {
    g: f64,
    n: [f64; 2],
}

struct SpaceEdge {
    top_a: usize,
    top_b: usize,
    contacts: Vec<Contact>,
}

struct SpaceGroup {
    ms: Vec<SpaceSample>,
    tips: Vec<SpaceSample>,
    box4: [f64; 4],
    host: Option<usize>,
}

struct SpaceParts {
    groups: Vec<SpaceGroup>,
    tops: Vec<usize>,
    edges: Vec<SpaceEdge>,
    marks: Vec<RawLayer>,
}

fn sampled_half_unit(polys: &[Vec<[f64; 2]>]) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    for p in polys {
        for (i, &a) in p.iter().enumerate() {
            let Some(&b) = p.get(i + 1) else {
                out.push(a);
                continue;
            };
            let k = ((b[0] - a[0]).hypot(b[1] - a[1]) / 0.5).ceil().max(1.0) as usize;
            for j in 0..k {
                let f = j as f64 / k as f64;
                out.push([a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]);
            }
        }
    }
    out
}

fn apart_by(a: [f64; 4], b: [f64; 4]) -> f64 {
    (a[0] - b[2])
        .max(b[0] - a[2])
        .max(a[1] - b[3])
        .max(b[1] - a[3])
}

fn gap_between_samples(a: &[&SpaceSample], b: &[&SpaceSample]) -> (f64, Vec<Contact>) {
    let mut seen: [Option<Contact>; 8] = std::array::from_fn(|_| None);
    let mut g_min = f64::INFINITY;
    let mut sweep = |p_set: &[&SpaceSample], q_set: &[&SpaceSample], sign: f64| {
        for sp in p_set {
            for &pt in &sp.pts {
                for sq in q_set {
                    if sq.polys.is_empty() {
                        continue;
                    }
                    if sq.accel.distance(pt) - sp.r - sq.r > g_min + 0.5 {
                        continue;
                    }
                    for s_poly in &sq.polys {
                        for i in 1..s_poly.len() {
                            let [x0, y0] = s_poly[i - 1];
                            let ux = s_poly[i][0] - x0;
                            let uy = s_poly[i][1] - y0;
                            let l2 = ux * ux + uy * uy;
                            let t = if l2 != 0.0 {
                                (((pt[0] - x0) * ux + (pt[1] - y0) * uy) / l2).clamp(0.0, 1.0)
                            } else {
                                0.0
                            };
                            let vx = sign * (x0 + t * ux - pt[0]);
                            let vy = sign * (y0 + t * uy - pt[1]);
                            let d = vx.hypot(vy);
                            let w = d - sp.r - sq.r;
                            if w > g_min + 0.5 {
                                continue;
                            }
                            let sector =
                                (js_round(vy.atan2(vx) / (PI * 0.25)) as isize).rem_euclid(8)
                                    as usize;
                            g_min = g_min.min(w);
                            if seen[sector].as_ref().is_none_or(|prev| w < prev.g) {
                                seen[sector] = Some(Contact {
                                    g: w,
                                    n: if d > 1e-6 {
                                        [vx / d, vy / d]
                                    } else {
                                        [0.0, 0.0]
                                    },
                                });
                            }
                        }
                    }
                }
            }
        }
    };
    sweep(a, b, 1.0);
    sweep(b, a, -1.0);
    let contacts = seen
        .into_iter()
        .flatten()
        .filter(|c| c.g <= g_min + 0.5)
        .collect();
    (g_min, contacts)
}

fn parts_of_known(
    recipe: &IconRecipe,
    s: f64,
    known_roots: &[usize],
    style: Option<&ActiveStyle>,
) -> Option<SpaceParts> {
    let h = s * 0.5;
    let all: Vec<RawLayer> = recipe
        .draw_raw(s, false, style)
        .into_iter()
        .filter(|l| {
            (l.only.is_none() || l.only.as_deref() == Some("outline"))
                && !l.ghost
                && !l.d.is_empty()
        })
        .collect();
    let vis: Vec<&RawLayer> = all
        .iter()
        .filter(|l| {
            l.part.as_deref() != Some("badge")
                && l.part.as_deref() != Some("slash")
                && l.tf.is_none()
        })
        .collect();

    let mut m_list = Vec::<(SpaceSample, Vec<[f64; 2]>)>::new();
    for &l in &vis {
        let polys = flatten(&l.d);
        if polys.is_empty() {
            continue;
        }
        let pts = sampled_half_unit(&polys);
        let accel = AccelPolys::new(&polys);
        let r = if l.k == "solid" { 0.0 } else { h };
        let box4 = ink_box_of(std::slice::from_ref(l), s, None, None);

        let mut tip_pts = Vec::<[f64; 2]>::new();
        if l.k != "solid" {
            if style.is_some_and(|st| st.join_miter) {
                ink_box_of(std::slice::from_ref(l), s, style, Some(&mut tip_pts));
            }
            if style.is_some_and(|st| st.cap_flat) && l.k == "line" && !l.cap_butt {
                for sub in split_subpaths(&l.d) {
                    if ends_with_z(sub) {
                        continue;
                    }
                    let fp = flatten(sub);
                    if let Some(p0) = fp.first()
                        && p0.len() > 1
                        && let Some(away) = away_from(sub)
                    {
                        for (end_pt, u) in [(p0[0], away[0]), (*p0.last().unwrap(), away[1])] {
                            for c in [-h, h] {
                                tip_pts.push([
                                    end_pt[0] + u[0] * h - u[1] * c,
                                    end_pt[1] + u[1] * h + u[0] * c,
                                ]);
                            }
                        }
                    }
                }
            }
        }
        m_list.push((
            SpaceSample {
                polys,
                accel,
                pts,
                r,
                box4,
                name: l.n.clone(),
            },
            tip_pts,
        ));
    }
    let find_top = |mut i: usize, r: &[usize]| {
        while r[i] != i {
            i = r[i];
        }
        i
    };
    let root: Vec<usize> = if m_list.len() == known_roots.len() {
        (0..m_list.len()).map(|i| find_top(i, known_roots)).collect()
    } else {
        let mut r: Vec<usize> = (0..m_list.len()).collect();
        for names in &recipe.parts {
            let ix: Vec<usize> = m_list
                .iter()
                .enumerate()
                .filter_map(|(i, (m, _))| {
                    m.name
                        .as_ref()
                        .is_some_and(|n| names.contains(n))
                        .then_some(i)
                })
                .collect();
            for &j in ix.iter().skip(1) {
                let ra = find_top(ix[0], &r);
                let rb = find_top(j, &r);
                r[rb] = ra;
            }
        }
        for i in 0..m_list.len() {
            for j in (i + 1)..m_list.len() {
                let ra = find_top(i, &r);
                let rb = find_top(j, &r);
                if ra == rb || apart_by(m_list[i].0.box4, m_list[j].0.box4) > SPACING_FAR {
                    continue;
                }
                let a_ref = [&m_list[i].0];
                let b_ref = [&m_list[j].0];
                let (g, _) = gap_between_samples(&a_ref, &b_ref);
                if g < 1.2 {
                    r[rb] = ra;
                }
            }
        }
        (0..m_list.len()).map(|i| find_top(i, &r)).collect()
    };

    let mut group_order = Vec::<usize>::new();
    let mut group_map = HashMap::<usize, Vec<(SpaceSample, Vec<[f64; 2]>)>>::new();
    for (idx, item) in m_list.into_iter().enumerate() {
        let r = root[idx];
        if !group_map.contains_key(&r) {
            group_order.push(r);
        }
        group_map.entry(r).or_default().push(item);
    }

    let mut groups: Vec<SpaceGroup> = group_order
        .into_iter()
        .map(|r| {
            let items = group_map.remove(&r).unwrap();
            let mut box4 = [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ];
            let mut ms = Vec::with_capacity(items.len());
            let mut tips = Vec::with_capacity(items.len());
            for (m, tp) in items {
                box4[0] = box4[0].min(m.box4[0]);
                box4[1] = box4[1].min(m.box4[1]);
                box4[2] = box4[2].max(m.box4[2]);
                box4[3] = box4[3].max(m.box4[3]);
                ms.push(m);
                tips.push(SpaceSample {
                    polys: Vec::new(),
                    accel: AccelPolys::default(),
                    pts: tp,
                    r: SPACING_CORNER - SPACING_LEAST,
                    box4: [0.0; 4],
                    name: None,
                });
            }
            SpaceGroup {
                ms,
                tips,
                box4,
                host: None,
            }
        })
        .collect();

    let is_inside_box = |a: [f64; 4], b: [f64; 4]| {
        b[0] <= a[0] + 0.05
            && b[1] <= a[1] + 0.05
            && b[2] >= a[2] - 0.05
            && b[3] >= a[3] - 0.05
    };
    for i in 0..groups.len() {
        let mut best_host: Option<(usize, f64)> = None;
        for j in 0..groups.len() {
            if i != j && is_inside_box(groups[i].box4, groups[j].box4) {
                let area =
                    (groups[j].box4[2] - groups[j].box4[0]) * (groups[j].box4[3] - groups[j].box4[1]);
                if best_host.is_none_or(|(_, ba)| area < ba) {
                    best_host = Some((j, area));
                }
            }
        }
        groups[i].host = best_host.map(|(j, _)| j);
    }

    let tops: Vec<usize> = (0..groups.len())
        .filter(|&i| groups[i].host.is_none())
        .collect();
    let mut edges = Vec::<SpaceEdge>::new();
    for ti in 0..tops.len() {
        for tj in (ti + 1)..tops.len() {
            let gi = &groups[tops[ti]];
            let gj = &groups[tops[tj]];
            if apart_by(gi.box4, gj.box4) < SPACING_FAR {
                let a_refs: Vec<&SpaceSample> = gi.ms.iter().chain(gi.tips.iter()).collect();
                let b_refs: Vec<&SpaceSample> = gj.ms.iter().chain(gj.tips.iter()).collect();
                let (g, contacts) = gap_between_samples(&a_refs, &b_refs);
                if g < SPACING_FAR + SPACING_EPS {
                    edges.push(SpaceEdge {
                        top_a: ti,
                        top_b: tj,
                        contacts,
                    });
                }
            }
        }
    }

    let marks = all
        .into_iter()
        .filter(|l| l.part.as_deref() == Some("badge") && l.tf.is_none())
        .collect();

    Some(SpaceParts {
        groups,
        tops,
        edges,
        marks,
    })
}

struct SpacedShift {
    by_name: HashMap<String, [f64; 2]>,
    group_vecs: Vec<(Vec<SpaceSample>, [f64; 2])>,
    mark_vec: Option<[f64; 2]>,
}

impl SpacedShift {
    fn nearest_group_vec(&self, d: &str) -> Option<[f64; 2]> {
        let polys = flatten(d);
        if polys.is_empty() {
            return None;
        }
        let pts = sampled_half_unit(&polys);
        let q = SpaceSample {
            accel: AccelPolys::new(&polys),
            polys,
            pts,
            r: 0.0,
            box4: [0.0; 4],
            name: None,
        };
        let q_ref = [&q];
        let mut best: Option<(f64, [f64; 2])> = None;
        for (ms, v) in &self.group_vecs {
            let m_refs: Vec<&SpaceSample> = ms.iter().collect();
            let (g, _) = gap_between_samples(&q_ref, &m_refs);
            if best.is_none_or(|(bg, _)| g < bg) {
                best = Some((g, *v));
            }
        }
        best.map(|(_, v)| v)
    }

    fn apply_layers(&self, layers: Vec<RawLayer>) -> Vec<RawLayer> {
        let snapshot = layers.clone();
        layers
            .into_iter()
            .map(|l| {
                if l.part.as_deref() == Some("slash") {
                    return l;
                }
                let mut vec_opt = if l.part.as_deref() == Some("badge") {
                    self.mark_vec
                } else {
                    l.n.as_deref().and_then(|n| self.by_name.get(n).copied())
                };
                let mut cur_on = l.on.as_deref();
                let mut depth = 0usize;
                while vec_opt.is_none() && cur_on.is_some() && depth < 8 {
                    let on_name = cur_on.unwrap();
                    vec_opt = self.by_name.get(on_name).copied();
                    cur_on = snapshot
                        .iter()
                        .find(|q| q.n.as_deref() == Some(on_name))
                        .and_then(|q| q.on.as_deref());
                    depth += 1;
                }
                if vec_opt.is_none() && !l.d.is_empty() && l.tf.is_none() {
                    vec_opt = self.nearest_group_vec(&l.d);
                }
                if let Some([dx, dy]) = vec_opt
                    && (dx.abs() > 1e-9 || dy.abs() > 1e-9)
                {
                    scale_raw_layer(l, FitTransform { k: 1.0, dx, dy })
                } else {
                    l
                }
            })
            .collect()
    }

    fn apply_areas(&self, areas: Vec<RawArea>) -> Vec<RawArea> {
        areas
            .into_iter()
            .map(|mut a| {
                if let Some(&[dx, dy]) = self.by_name.get(&a.n)
                    && (dx.abs() > 1e-9 || dy.abs() > 1e-9)
                {
                    a.d = scale_path_exact(&a.d, 1.0, dx, dy);
                }
                a
            })
            .collect()
    }
}

fn compute_spaced_shift(
    recipe: &IconRecipe,
    s: f64,
    style: Option<&ActiveStyle>,
) -> Option<SpacedShift> {
    let near = style.map(|st| st.space.near).unwrap_or(0.0);
    if !(near > 0.0) {
        return None;
    }
    let moves = recipe.moves.as_ref()?;
    let designed = parts_of_known(recipe, s, &moves.roots, None)?;
    let drawn = parts_of_known(
        recipe,
        s,
        &moves.roots,
        style.map(|st| st.without_fit()).as_ref(),
    );
    let mut f = near;
    for p_set in [Some(&designed), drawn.as_ref()].into_iter().flatten() {
        if p_set.tops.len() == moves.tops.len() {
            for e in &p_set.edges {
                let p = moves.tops[e.top_a];
                let q = moves.tops[e.top_b];
                for c in &e.contacts {
                    let d = (p[0] - q[0]) * c.n[0] + (p[1] - q[1]) * c.n[1];
                    if d > 1e-6 {
                        f = f.min(((c.g - SPACING_LEAST) / d).max(0.0));
                    }
                }
            }
        }
    }

    let mut by_name = HashMap::new();
    let mut group_vecs = Vec::with_capacity(designed.groups.len());
    for (gi, grp) in designed.groups.iter().enumerate() {
        let mut cur = gi;
        let mut guard = 0usize;
        while let Some(h) = designed.groups[cur].host {
            cur = h;
            guard += 1;
            if guard > 16 {
                break;
            }
        }
        let v = designed
            .tops
            .iter()
            .position(|&t| t == cur)
            .and_then(|ti| moves.tops.get(ti))
            .map(|mv| [mv[0] * f, mv[1] * f])
            .unwrap_or([0.0, 0.0]);
        for m in &grp.ms {
            if let Some(n) = &m.name {
                by_name.insert(n.clone(), v);
            }
        }
        let cloned_ms: Vec<SpaceSample> = grp
            .ms
            .iter()
            .map(|m| SpaceSample {
                polys: m.polys.clone(),
                accel: m.accel.clone(),
                pts: m.pts.clone(),
                r: m.r,
                box4: m.box4,
                name: m.name.clone(),
            })
            .collect();
        group_vecs.push((cloned_ms, v));
    }

    let mut out = SpacedShift {
        by_name,
        group_vecs,
        mark_vec: None,
    };
    if !designed.marks.is_empty() {
        let joined: String = designed
            .marks
            .iter()
            .map(|l| l.edge.as_deref().unwrap_or(&l.d))
            .collect();
        out.mark_vec = out.nearest_group_vec(&joined);
    }
    Some(out)
}

fn draw_spaced(
    recipe: &IconRecipe,
    s: f64,
    variant_is_fill: bool,
    draw_style: Option<&ActiveStyle>,
    space_style: Option<&ActiveStyle>,
) -> Vec<RawLayer> {
    let raw = recipe.draw_raw(s, variant_is_fill, draw_style);
    if let Some(shift) = compute_spaced_shift(recipe, s, space_style) {
        shift.apply_layers(raw)
    } else {
        raw
    }
}

/// Direct port of `kit.mjs::layersRaw` on a `spaced(icon)` wrapped under `space_style`.
fn layers_raw_with_space(
    recipe: &IconRecipe,
    s: f64,
    variant_is_fill: bool,
    style: Option<&ActiveStyle>,
    space_style: Option<&ActiveStyle>,
) -> Vec<RawLayer> {
    let mut layers = if style.and_then(|st| st.corner).is_some() {
        let raw = draw_spaced(recipe, s, variant_is_fill, style, space_style);
        let tidy_opts = recipe
            .icon_tidy
            .as_ref()
            .map(|t| t.to_opts(true))
            .unwrap_or(TidyOpts {
                hook: HOOK,
                scrap: SCRAP,
                styled: true,
            });
        let tidied = tidy_layers(raw.clone(), s, variant_is_fill, style, tidy_opts);
        tidied
            .into_iter()
            .map(|mut l| {
                if l.k == "shell"
                    && let Some(r) = raw.iter().find(|x| {
                        x.k == l.k && x.n == l.n && x.part == l.part && x.role == l.role
                    })
                    && r.d != l.d
                    && l.whole.is_none()
                {
                    l.whole = Some(r.d.clone());
                }
                l
            })
            .collect()
    } else {
        draw_spaced(recipe, s, variant_is_fill, style, space_style)
    };

    let want_variant = if variant_is_fill { "fill" } else { "outline" };
    layers.retain(|l| l.only.is_none() || l.only.as_deref() == Some(want_variant));

    if style.is_some_and(|st| st.cap_flat) && !recipe.level.is_empty() {
        for l in &mut layers {
            if let Some(n) = &l.n
                && recipe.level.contains(n)
            {
                l.level = true;
            }
        }
    }
    if style.is_some_and(|st| st.join_miter) && !recipe.trim.is_empty() {
        for l in &mut layers {
            if let Some(n) = &l.n
                && recipe.trim.contains(n)
            {
                l.trim = true;
            }
        }
    }
    if variant_is_fill {
        layers = open_notch(layers, s, style);
    }

    // Badge stroke trimming (`kit.mjs:1599-1634`)
    let mark_indices: Vec<usize> = layers
        .iter()
        .enumerate()
        .filter(|(_, l)| {
            l.part.as_deref() == Some("badge")
                && l.cut_d.is_some()
                && l.at.is_some()
                && l.tf.is_none()
        })
        .map(|(i, _)| i)
        .collect();

    if !mark_indices.is_empty() {
        let clear = s + gap_of(s, style);
        let pts: Vec<[f64; 2]> = layers
            .iter()
            .filter(|l| l.part.as_deref() == Some("badge") && l.tf.is_none())
            .flat_map(|b| sample_of(b.edge.as_deref().unwrap_or(&b.d)))
            .collect();
        if !pts.is_empty() {
            let mut bbox = [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ];
            for &[qx, qy] in &pts {
                bbox[0] = bbox[0].min(qx - clear);
                bbox[1] = bbox[1].min(qy - clear);
                bbox[2] = bbox[2].max(qx + clear);
                bbox[3] = bbox[3].max(qy + clear);
            }
            let clear2 = clear * clear;
            let within = |q: [f64; 2], p: [f64; 2]| {
                let dx = p[0] - q[0];
                let dy = p[1] - q[1];
                let e = dx * dx + dy * dy - clear2;
                if e.abs() < 1e-9 {
                    dx.hypot(dy) < clear
                } else {
                    e < 0.0
                }
            };
            let last_hit = RefCell::new(pts[0]);
            let near_fn = |p: [f64; 2]| -> bool {
                if p[0] < bbox[0] || p[1] < bbox[1] || p[0] > bbox[2] || p[1] > bbox[3] {
                    return false;
                }
                if within(*last_hit.borrow(), p) {
                    return true;
                }
                for &q in &pts {
                    if within(q, p) {
                        *last_hit.borrow_mut() = q;
                        return true;
                    }
                }
                false
            };

            let mut trim_cache = HashMap::<String, Option<String>>::new();
            let mut get_trim = |d: &str| -> Option<String> {
                if let Some(cached) = trim_cache.get(d) {
                    return cached.clone();
                }
                let res = trim_for_badge(d, &near_fn, 2.5, 1.5);
                trim_cache.insert(d.to_string(), res.clone());
                res
            };

            if variant_is_fill {
                for l in &mut layers {
                    if l.k == "shell"
                        && l.part.as_deref() != Some("badge")
                        && l.tf.is_none()
                        && get_trim(&l.d).is_some()
                    {
                        l.only = Some("fill".to_string());
                    }
                }
            } else {
                let mut next_l = Vec::with_capacity(layers.len());
                for mut l in layers {
                    if l.k == "solid"
                        && l.part.as_deref() != Some("badge")
                        && l.tf.is_none()
                        && sample_of(&l.d).into_iter().any(&near_fn)
                    {
                        continue;
                    }
                    let reach = l.part.as_deref() != Some("badge")
                        && l.tf.is_none()
                        && (l.k == "line" || l.k == "shell")
                        && get_trim(&l.d).is_some();
                    if !reach {
                        next_l.push(l);
                    } else if let Some(d_new) = get_trim(&l.d)
                        && !d_new.is_empty()
                    {
                        l.k = "line".to_string();
                        l.d = d_new;
                        next_l.push(l);
                    }
                }
                let unread = next_l.iter().any(|l| {
                    l.part.as_deref() != Some("badge")
                        && (l.k == "line" || l.k == "shell")
                        && (l.tf.is_some() || segments_of_strict(&l.d).is_none())
                });
                if !unread {
                    for l in &mut next_l {
                        if l.part.as_deref() == Some("badge") && l.at.is_some() && l.tf.is_none() {
                            l.cut_d = None;
                        }
                    }
                }
                layers = next_l;
            }
        }
    }

    if !variant_is_fill {
        return layers;
    }

    let snapshot = layers.clone();
    for l in &mut layers {
        let ends_mode = l
            .ends
            .as_deref()
            .or_else(|| (l.k == "line").then_some(recipe.ends.as_deref()).flatten());
        if let Some(mode) = ends_mode
            && mode != "keep"
            && let Some(on_name) = l.on.as_deref()
            && let Some(host) = snapshot.iter().find(|h| h.n.as_deref() == Some(on_name))
        {
            l.d = fit_ends(
                &l.d,
                &host.d,
                host.k == "solid",
                s / l.sc.unwrap_or(1.0),
                mode == "in",
            );
            if mode == "out" {
                l.through = true;
            }
        }
    }
    layers
}

// ---- kit.mjs::partFits & fitOf -----------------------------------------------------------------

fn centre_of_lone(
    recipe: &IconRecipe,
    s: f64,
    ix: &[usize],
    space_style: Option<&ActiveStyle>,
) -> Option<[f64; 2]> {
    if ix.len() != 1 {
        return None;
    }
    let sq = ActiveStyle::squared_for_centre();
    let raw = layers_raw_with_space(recipe, s, false, Some(&sq), space_style);
    let l = raw.get(ix[0])?;
    if !l.d.is_empty() && l.k != "solid" {
        heights_meet(l)
    } else {
        None
    }
}

fn refs_of(
    recipe: &IconRecipe,
    s: f64,
    style: Option<&ActiveStyle>,
    space_style: Option<&ActiveStyle>,
) -> Vec<Option<[f64; 2]>> {
    let sq = ActiveStyle::squared_for_refs(style);
    layers_raw_with_space(recipe, s, false, Some(&sq), space_style)
        .into_iter()
        .map(|l| {
            if l.d.is_empty() {
                return None;
            }
            let b = ink_box_of(std::slice::from_ref(&l), 0.0, None, None);
            if b[2] >= b[0] {
                Some([(b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5])
            } else {
                None
            }
        })
        .collect()
}

#[derive(Clone, Copy)]
struct PartFitEntry {
    fit: FitTransform,
    has_notch: bool,
    notch: Option<FitTransform>,
}

/// Direct port of `kit.mjs::partFits` (operating on `icon = spaced(icon)` under `style`).
fn part_fits(
    recipe: &IconRecipe,
    s: f64,
    drawn_opt: Option<&[RawLayer]>,
    style: Option<&ActiveStyle>,
) -> Option<HashMap<String, PartFitEntry>> {
    let st = style.filter(|st| st.fit)?;
    let a_layers = layers_raw_with_space(recipe, s, false, None, Some(st));
    let b_owned;
    let b_layers: &[RawLayer] = match drawn_opt {
        Some(d) => d,
        None => {
            b_owned = layers_raw_with_space(recipe, s, false, Some(st), Some(st));
            &b_owned
        }
    };
    let key_of = |l: &RawLayer, i: usize| -> String {
        l.n.clone().unwrap_or_else(|| format!("#{i}"))
    };
    if a_layers.len() != b_layers.len()
        || a_layers.len() < 2
        || a_layers
            .iter()
            .enumerate()
            .any(|(i, l)| key_of(l, i) != key_of(&b_layers[i], i))
    {
        return None;
    }

    let seen: Vec<bool> = a_layers.iter().map(|l| !l.ghost && !l.d.is_empty()).collect();
    let h = s * 0.5;
    let reach_of = |l: &RawLayer| if l.k == "solid" { 0.0 } else { h };

    let pts_a: Vec<Vec<[f64; 2]>> = a_layers
        .iter()
        .enumerate()
        .map(|(i, l)| {
            if seen[i] {
                placed(l.tf.as_deref(), &sample_of(&l.d))
            } else {
                Vec::new()
            }
        })
        .collect();
    let polys_a: Vec<AccelPolys> = a_layers
        .iter()
        .enumerate()
        .map(|(i, l)| {
            if seen[i] {
                let p: Vec<Vec<[f64; 2]>> = flatten(&l.d)
                    .into_iter()
                    .map(|q| placed(l.tf.as_deref(), &q))
                    .collect();
                AccelPolys::new(&p)
            } else {
                AccelPolys::default()
            }
        })
        .collect();

    let mut root: Vec<usize> = (0..a_layers.len()).collect();
    let find_top = |mut i: usize, r: &[usize]| {
        while r[i] != i {
            i = r[i];
        }
        i
    };
    for i in 0..a_layers.len() {
        for j in (i + 1)..a_layers.len() {
            if !seen[i] || !seen[j] || find_top(i, &root) == find_top(j, &root) {
                continue;
            }
            let lim = reach_of(&a_layers[i]) + reach_of(&a_layers[j]) + 0.1;
            if pts_a[i].iter().any(|&p| polys_a[j].distance(p) < lim)
                || pts_a[j].iter().any(|&p| polys_a[i].distance(p) < lim)
            {
                let ri = find_top(i, &root);
                let rj = find_top(j, &root);
                root[rj] = ri;
            }
        }
    }
    for names in &recipe.parts {
        let ix: Vec<usize> = a_layers
            .iter()
            .enumerate()
            .filter_map(|(i, l)| {
                (seen[i] && l.n.as_ref().is_some_and(|n| names.contains(n))).then_some(i)
            })
            .collect();
        if let Some(&first) = ix.first() {
            for &i in &ix[1..] {
                let r0 = find_top(first, &root);
                let ri = find_top(i, &root);
                root[ri] = r0;
            }
        }
    }
    {
        let ix: Vec<usize> = a_layers
            .iter()
            .enumerate()
            .filter_map(|(i, l)| (seen[i] && l.part.as_deref() == Some("badge")).then_some(i))
            .collect();
        if let Some(&first) = ix.first() {
            for &i in &ix[1..] {
                let r0 = find_top(first, &root);
                let ri = find_top(i, &root);
                root[ri] = r0;
            }
        }
    }

    let mut group_order = Vec::<usize>::new();
    let mut group_map = HashMap::<usize, Vec<usize>>::new();
    for i in 0..a_layers.len() {
        if seen[i] {
            let r = find_top(i, &root);
            if !group_map.contains_key(&r) {
                group_order.push(r);
            }
            group_map.entry(r).or_default().push(i);
        }
    }
    if group_order.len() < 2 {
        return None;
    }

    struct PartGrp {
        ix: Vec<usize>,
        was: [f64; 4],
        now: [f64; 4],
        mid: [f64; 4],
    }
    let groups: Vec<PartGrp> = group_order
        .into_iter()
        .map(|r| {
            let ix = group_map.remove(&r).unwrap();
            let sub_a: Vec<RawLayer> = ix.iter().map(|&i| a_layers[i].clone()).collect();
            let sub_b: Vec<RawLayer> = ix.iter().map(|&i| b_layers[i].clone()).collect();
            PartGrp {
                ix,
                was: ink_box_of(&sub_a, s, None, None),
                now: ink_box_of(&sub_b, s, Some(st), None),
                mid: ink_box_of(&sub_b, 0.0, None, None),
            }
        })
        .collect();

    let is_inside = |ga: usize, gb: usize| {
        if ga == gb {
            return false;
        }
        let a = groups[ga].was;
        let b = groups[gb].was;
        b[0] <= a[0] + 0.05 && b[1] <= a[1] + 0.05 && b[2] >= a[2] - 0.05 && b[3] >= a[3] - 0.05
    };
    let tops: Vec<usize> = (0..groups.len())
        .filter(|&gi| !(0..groups.len()).any(|oi| is_inside(gi, oi)))
        .collect();
    let all_box = [
        groups.iter().map(|g| g.was[0]).fold(f64::INFINITY, f64::min),
        groups.iter().map(|g| g.was[1]).fold(f64::INFINITY, f64::min),
        groups
            .iter()
            .map(|g| g.was[2])
            .fold(f64::NEG_INFINITY, f64::max),
        groups
            .iter()
            .map(|g| g.was[3])
            .fold(f64::NEG_INFINITY, f64::max),
    ];

    let polys_b: Vec<AccelPolys> = b_layers
        .iter()
        .enumerate()
        .map(|(i, l)| {
            if seen[i] && !l.d.is_empty() {
                let p: Vec<Vec<[f64; 2]>> = flatten(&l.d)
                    .into_iter()
                    .map(|q| placed(l.tf.as_deref(), &q))
                    .collect();
                AccelPolys::new(&p)
            } else {
                AccelPolys::default()
            }
        })
        .collect();

    #[derive(Clone, Copy)]
    struct InkPt {
        q: [f64; 2],
        r: f64,
        off: [f64; 2],
    }
    let ink_of_group = |gi: usize| -> Vec<InkPt> {
        let g = &groups[gi];
        let mut line = Vec::<InkPt>::new();
        for &i in &g.ix {
            if !b_layers[i].d.is_empty() {
                let r = reach_of(&b_layers[i]);
                for q in placed(b_layers[i].tf.as_deref(), &sample_of(&b_layers[i].d)) {
                    line.push(InkPt {
                        q,
                        r,
                        off: [0.0, 0.0],
                    });
                }
            }
        }
        if line.is_empty() {
            return line;
        }
        let sub_b: Vec<RawLayer> = g.ix.iter().map(|&i| b_layers[i].clone()).collect();
        let mut tips = Vec::new();
        ink_box_of(&sub_b, s, Some(st), Some(&mut tips));
        for tip in tips {
            let mut c = line[0].q;
            let mut best = f64::INFINITY;
            for pt in &line {
                let d = (pt.q[0] - tip[0]).hypot(pt.q[1] - tip[1]);
                if d < best {
                    best = d;
                    c = pt.q;
                }
            }
            line.push(InkPt {
                q: c,
                r: 0.0,
                off: [tip[0] - c[0], tip[1] - c[1]],
            });
        }
        line
    };

    let mut own = HashMap::<usize, FitTransform>::new();
    for gi in 0..groups.len() {
        let g = &groups[gi];
        if !(g.now[2] > g.now[0]) && !(g.now[3] > g.now[1]) {
            continue;
        }
        let lone = centre_of_lone(recipe, s, &g.ix, Some(st));
        let sub_a: Vec<RawLayer> = g.ix.iter().map(|&i| a_layers[i].clone()).collect();
        let sub_b: Vec<RawLayer> = g.ix.iter().map(|&i| b_layers[i].clone()).collect();
        let (Some(m0), Some(m_cur)) = (
            lone.or_else(|| ink_middle(&sub_a)),
            lone.or_else(|| ink_middle(&sub_b)),
        ) else {
            continue;
        };

        let hosts: Vec<usize> = (0..groups.len())
            .filter(|&oi| is_inside(gi, oi))
            .collect();

        let mut k_val = 1.0_f64;
        let final_shift: [f64; 2];

        if !hosts.is_empty() {
            let mut eye_shift: Option<([f64; 2], [f64; 2], [f64; 2])> = None;
            let mut has_mass_b = false;
            if g.ix.len() == 1 {
                let idx0 = g.ix[0];
                if let Some(mass_a) = mass_of(&a_layers[idx0], h)
                    && let Some(mass_b) = mass_of(&b_layers[idx0], h)
                {
                    has_mass_b = true;
                    let ref_a = refs_of(recipe, s, None, Some(st));
                    let ref_b = refs_of(recipe, s, Some(st), Some(st));
                    if ref_a.len() == a_layers.len()
                        && ref_b.len() == a_layers.len()
                        && let (Some(ra), Some(rb)) = (ref_a[idx0], ref_b[idx0])
                    {
                        let eye = [0, 1].map(|a| {
                            ((g.was[a] + g.was[a + 2]) * 0.5 + mass_a[a]) * 0.5 + rb[a] - ra[a]
                        });
                        let own_c =
                            [0, 1].map(|a| ((g.mid[a] + g.mid[a + 2]) * 0.5 + mass_b[a]) * 0.5);
                        let past = [0, 1]
                            .map(|a| (g.now[a] - g.mid[a] + g.now[a + 2] - g.mid[a + 2]) * 0.5);
                        eye_shift = Some((eye, own_c, past));
                    }
                }
            }
            let shift_at = |f: f64| -> [f64; 2] {
                if let Some((eye, own_c, past)) = eye_shift {
                    [
                        eye[0] - f * own_c[0] - past[0] * 0.5,
                        eye[1] - f * own_c[1] - past[1] * 0.5,
                    ]
                } else {
                    [m0[0] - m_cur[0] * f, m0[1] - m_cur[1] * f]
                }
            };

            let host_layers: Vec<usize> =
                hosts.iter().flat_map(|&oi| groups[oi].ix.iter().copied()).collect();
            let gap_to = |q: [f64; 2], r: f64| -> f64 {
                host_layers
                    .iter()
                    .map(|&hi| polys_a[hi].distance(q) - reach_of(&a_layers[hi]))
                    .fold(f64::INFINITY, f64::min)
                    - r
            };
            let mut d0 = f64::INFINITY;
            for &i in &g.ix {
                let r_i = reach_of(&a_layers[i]);
                for &q in &pts_a[i] {
                    d0 = d0.min(gap_to(q, r_i));
                }
            }
            let least = (d0 - (clear_of(s, None) - clear_of(s, Some(st))).max(0.0))
                .min(counter_of(s, Some(st)))
                - FIT_SLACK;

            let ink_pts = ink_of_group(gi);
            if ink_pts.is_empty() {
                continue;
            }
            let clear_with = |f: f64, [sx, sy]: [f64; 2]| -> f64 {
                let mut d = f64::INFINITY;
                for pt in &ink_pts {
                    d = d.min(gap_to(
                        [
                            f * pt.q[0] + sx + pt.off[0],
                            f * pt.q[1] + sy + pt.off[1],
                        ],
                        pt.r,
                    ));
                }
                d
            };

            if !has_mass_b
                && clear_with(1.0, [0.0, 0.0]).max(clear_with(1.0, shift_at(1.0))) >= least
            {
                continue;
            }
            if clear_with(1.0, shift_at(1.0)) < least {
                let mut lo = 0.5_f64;
                let mut hi = 1.0_f64;
                for _ in 0..12 {
                    let f = (lo + hi) * 0.5;
                    if clear_with(f, shift_at(f)) >= least {
                        lo = f;
                    } else {
                        hi = f;
                    }
                }
                k_val = lo;
                final_shift = shift_at(k_val);
            } else {
                let [fx, fy] = shift_at(1.0);
                let snap = [js_round(fx * 2.0) * 0.5, js_round(fy * 2.0) * 0.5];
                if clear_with(1.0, snap) >= least {
                    final_shift = snap;
                } else {
                    final_shift = [fx, fy];
                }
            }
        } else {
            if tops.len() < 2
                || (0..4).all(|side| (g.now[side] - g.was[side]).abs() < 0.1)
            {
                continue;
            }
            let self_ink = ink_of_group(gi);
            let space_to = |oi: usize, f: f64, sh: [f64; 2]| -> f64 {
                let o = &groups[oi];
                let mut d = f64::INFINITY;
                for pt in &self_ink {
                    let p_mov = [
                        f * pt.q[0] + sh[0] + pt.off[0],
                        f * pt.q[1] + sh[1] + pt.off[1],
                    ];
                    let min_t = o
                        .ix
                        .iter()
                        .map(|&ti| polys_b[ti].distance(p_mov) - reach_of(&b_layers[ti]))
                        .fold(f64::INFINITY, f64::min);
                    d = d.min(min_t - pt.r);
                }
                for pt in ink_of_group(oi) {
                    let at_pt = [
                        (pt.q[0] + pt.off[0] - sh[0]) / f,
                        (pt.q[1] + pt.off[1] - sh[1]) / f,
                    ];
                    let min_m = g
                        .ix
                        .iter()
                        .map(|&mi| f * polys_b[mi].distance(at_pt) - reach_of(&b_layers[mi]))
                        .fold(f64::INFINITY, f64::min);
                    d = d.min(min_m - pt.r);
                }
                d
            };

            struct NearInfo {
                oi: usize,
                least: f64,
                had: f64,
                way: Option<(usize, f64)>,
            }
            let reach = clear_of(s, Some(st)) + 1.0;
            let mut near_list = Vec::<NearInfo>::new();
            for &oi in &tops {
                if oi == gi {
                    continue;
                }
                let o = &groups[oi];
                if !(o.now[0] < g.now[2] + reach
                    && o.now[2] > g.now[0] - reach
                    && o.now[1] < g.now[3] + reach
                    && o.now[3] > g.now[1] - reach)
                {
                    continue;
                }
                let mut d0 = f64::INFINITY;
                for &i in &g.ix {
                    for &q in &pts_a[i] {
                        let min_o = o
                            .ix
                            .iter()
                            .map(|&ni| polys_a[ni].distance(q) - reach_of(&a_layers[ni]))
                            .fold(f64::INFINITY, f64::min);
                        d0 = d0.min(min_o - reach_of(&a_layers[i]));
                    }
                }
                for &ni in &o.ix {
                    for &q in &pts_a[ni] {
                        let min_g = g
                            .ix
                            .iter()
                            .map(|&i| polys_a[i].distance(q) - reach_of(&a_layers[i]))
                            .fold(f64::INFINITY, f64::min);
                        d0 = d0.min(min_g - reach_of(&a_layers[ni]));
                    }
                }
                let apart = [
                    (o.was[0] - g.was[2]).max(g.was[0] - o.was[2]),
                    (o.was[1] - g.was[3]).max(g.was[1] - o.was[3]),
                ];
                let axis = usize::from(apart[0] < apart[1]);
                let way = (apart[axis] > -0.05).then(|| {
                    (
                        axis,
                        if o.was[axis] + o.was[axis + 2] > g.was[axis] + g.was[axis + 2] {
                            -1.0
                        } else {
                            1.0
                        },
                    )
                });
                near_list.push(NearInfo {
                    oi,
                    least: d0.min(clear_of(s, Some(st))),
                    had: space_to(oi, 1.0, [0.0, 0.0]),
                    way,
                });
            }
            let bad: Vec<&NearInfo> = near_list
                .iter()
                .filter(|v| v.had < v.least - 0.1)
                .collect();
            let room = [
                all_box[0].min(1.0),
                all_box[1].min(1.0),
                all_box[2].max(23.0),
                all_box[3].max(23.0),
            ];
            let past = [
                (room[0] - g.now[0]).max(0.0),
                (room[1] - g.now[1]).max(0.0),
                (g.now[2] - room[2]).max(0.0),
                (g.now[3] - room[3]).max(0.0),
            ];
            let over = past.map(|v| v > FIT_OVER);
            if bad.is_empty() && !over.iter().any(|&b| b) {
                continue;
            }
            let side_at = |f: f64, sh: [f64; 2], side: usize| {
                f * g.mid[side] + sh[side % 2] + g.now[side] - g.mid[side]
            };
            let fits = |f: f64, sh: [f64; 2]| {
                (0..4).all(|side| {
                    if side < 2 {
                        side_at(f, sh, side) >= room[side] - FIT_SLACK
                    } else {
                        side_at(f, sh, side) <= room[side] + FIT_SLACK
                    }
                }) && near_list
                    .iter()
                    .all(|v| space_to(v.oi, f, sh) >= v.least.min(v.had) - FIT_SLACK)
                    && bad
                        .iter()
                        .all(|v| space_to(v.oi, f, sh) >= v.least - FIT_SLACK)
            };
            let way = if !bad.is_empty()
                && bad[0].way.is_some()
                && bad.iter().all(|v| v.way == bad[0].way)
            {
                bad[0].way
            } else {
                None
            };
            let inward = [0, 1].map(|a| {
                if over[a] && !over[a + 2] {
                    (past[a] * 2.0 - 1e-6).ceil() * 0.5
                } else if over[a + 2] && !over[a] {
                    -(past[a + 2] * 2.0 - 1e-6).ceil() * 0.5
                } else {
                    0.0
                }
            });
            let free = way.map_or(0.0, |(ax, dir)| {
                if dir < 0.0 {
                    (g.now[ax] - all_box[ax]).max(0.0)
                } else {
                    (all_box[ax + 2] - g.now[ax + 2]).max(0.0)
                }
            });
            let mut put: Option<(f64, [f64; 2])> = None;
            if bad.is_empty() || way.is_some() {
                let mut mv = 0.0_f64;
                while mv <= free + 1e-6 && put.is_none() {
                    let mut sh = inward;
                    if let Some((ax, dir)) = way {
                        sh[ax] += dir * mv;
                    }
                    if fits(1.0, sh) {
                        put = Some((1.0, sh));
                    }
                    mv += 0.5;
                }
            }
            if put.is_none() {
                let hold = [0, 1].map(|a| {
                    if let Some((wax, wdir)) = way
                        && wax == a
                    {
                        if wdir < 0.0 { g.mid[a] } else { g.mid[a + 2] }
                    } else if !bad.is_empty() && way.is_none() {
                        m_cur[a]
                    } else if over[a] && !over[a + 2] {
                        g.mid[a + 2]
                    } else if over[a + 2] && !over[a] {
                        g.mid[a]
                    } else {
                        m_cur[a]
                    }
                });
                let mv = if way.is_some() {
                    (free * 2.0).floor() * 0.5
                } else {
                    0.0
                };
                let at_f = |f: f64| -> [f64; 2] {
                    [0, 1].map(|a| {
                        (1.0 - f) * hold[a]
                            + match way {
                                Some((wax, wdir)) if wax == a => wdir * mv,
                                _ => 0.0,
                            }
                    })
                };
                let mut lo = 0.5_f64;
                let mut hi = 1.0_f64;
                for _ in 0..10 {
                    let f = (lo + hi) * 0.5;
                    if fits(f, at_f(f)) {
                        lo = f;
                    } else {
                        hi = f;
                    }
                }
                if fits(lo, at_f(lo)) {
                    put = Some((lo, at_f(lo)));
                }
            }
            let Some((pk, psh)) = put else {
                continue;
            };
            k_val = pk;
            final_shift = psh;
        }

        let t = FitTransform {
            k: round4(k_val),
            dx: round3(final_shift[0]),
            dy: round3(final_shift[1]),
        };
        if (t.k - 1.0).abs() < 1e-9 && t.dx.abs() < FIT_SLACK && t.dy.abs() < FIT_SLACK {
            continue;
        }
        own.insert(gi, t);
    }

    let after = |u: FitTransform, v: Option<FitTransform>| -> FitTransform {
        match v {
            None => u,
            Some(vi) => FitTransform {
                k: round4(u.k * vi.k),
                dx: round3(u.k * vi.dx + u.dx),
                dy: round3(u.k * vi.dy + u.dy),
            },
        }
    };

    let mut out = HashMap::<String, PartFitEntry>::new();
    for gi in 0..groups.len() {
        let mut t = own.get(&gi).copied();
        let mut host: Option<FitTransform> = None;
        for oi in 0..groups.len() {
            if is_inside(gi, oi)
                && let Some(&u) = own.get(&oi)
            {
                t = Some(after(u, t));
                host = Some(after(u, host));
            }
        }
        if let Some(fit_t) = t {
            for &i in &groups[gi].ix {
                let is_badge = a_layers[i].part.as_deref() == Some("badge");
                out.insert(
                    key_of(&a_layers[i], i),
                    PartFitEntry {
                        fit: fit_t,
                        has_notch: is_badge,
                        notch: host,
                    },
                );
            }
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

fn layers_of_unfitted_with_space(
    recipe: &IconRecipe,
    s: f64,
    variant_is_fill: bool,
    style: Option<&ActiveStyle>,
    space_style: Option<&ActiveStyle>,
) -> Vec<RawLayer> {
    let layers = layers_raw_with_space(recipe, s, variant_is_fill, style, space_style);
    let parts = part_fits(
        recipe,
        s,
        if !variant_is_fill { Some(&layers) } else { None },
        style,
    );
    let Some(parts_map) = parts else {
        return layers;
    };
    let has_near = style.is_some_and(|st| st.space.near > 0.0);
    layers
        .into_iter()
        .enumerate()
        .map(|(i, l)| {
            let lookup = l.n.clone().unwrap_or_else(|| {
                if !variant_is_fill {
                    format!("#{i}")
                } else {
                    String::new()
                }
            });
            let Some(&entry) = parts_map.get(&lookup) else {
                return l;
            };
            let orig_cut_d = l.cut_d.clone();
            let orig_tf_none = l.tf.is_none();
            let mut m = scale_raw_layer(l, entry.fit);
            if entry.has_notch
                && orig_tf_none
                && let Some(cd) = orig_cut_d
            {
                let notch_fit = entry.notch.or_else(|| {
                    (has_near && (entry.fit.k - 1.0).abs() < 1e-9).then_some(entry.fit)
                });
                m.cut_d = Some(match notch_fit {
                    Some(nf) => scale_path_exact(&cd, nf.k, nf.dx, nf.dy),
                    None => cd,
                });
            }
            m
        })
        .collect()
}

fn layers_of_unfitted(
    recipe: &IconRecipe,
    s: f64,
    variant_is_fill: bool,
    style: Option<&ActiveStyle>,
) -> Vec<RawLayer> {
    layers_of_unfitted_with_space(recipe, s, variant_is_fill, style, style)
}

/// Direct port of `kit.mjs::fitOf` (on `icon = spaced(icon)` wrapped under `style`).
fn fit_of_whole(
    recipe: &IconRecipe,
    s: f64,
    style: Option<&ActiveStyle>,
) -> Option<FitTransform> {
    if !recipe.fit_w {
        return None;
    }
    let st = style.filter(|st| st.fit)?;
    let join_box = |a: [f64; 4], b: [f64; 4]| {
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]
    };
    let mut own = ink_box_of(
        &layers_of_unfitted_with_space(recipe, s, false, None, Some(st)),
        s,
        None,
        None,
    );
    let mut want = [
        own[0].min(1.0),
        own[1].min(1.0),
        own[2].max(23.0),
        own[3].max(23.0),
    ];
    let l_base = layers_of_unfitted_with_space(recipe, s, false, Some(st), Some(st));
    let line_box = ink_box_of(&l_base, s, Some(st), None);

    let is_out = |v: f64, i: usize, want_ref: &[f64; 4]| {
        if i < 2 {
            let lim = if want_ref[i] < 1.0 - FIT_OVER {
                want_ref[i]
            } else {
                1.0
            };
            v < lim - FIT_OVER
        } else {
            let lim = if want_ref[i] > 23.0 + FIT_OVER {
                want_ref[i]
            } else {
                23.0
            };
            v > lim + FIT_OVER
        }
    };
    let is_past = |b: [f64; 4], want_ref: &[f64; 4]| {
        (0..4).any(|i| is_out(b[i], i, want_ref))
    };

    let fill_box_cache = RefCell::new(HashMap::<(u64, bool), Option<[f64; 4]>>::new());
    let fill_box = |q: f64, styled: bool| -> Option<[f64; 4]> {
        let key = (q.to_bits(), styled);
        if let Some(hit) = fill_box_cache.borrow().get(&key) {
            return *hit;
        }
        let st_arg = if styled { Some(st) } else { None };
        let fl: Vec<RawLayer> =
            layers_of_unfitted_with_space(recipe, s / q, true, st_arg, Some(st))
                .into_iter()
                .filter(|l| l.on.is_none())
                .collect();
        let b = ink_box_of(&fl, s / q, st_arg, None);
        let res = (b[2] > b[0]).then_some(b);
        fill_box_cache.borrow_mut().insert(key, res);
        res
    };

    let seen_ix = |layers: &[RawLayer]| -> Vec<usize> {
        layers
            .iter()
            .enumerate()
            .filter_map(|(i, l)| (!l.ghost && !l.d.is_empty()).then_some(i))
            .collect()
    };

    let solve = |wide: bool, own_cur: [f64; 4], want_cur: [f64; 4]| -> Option<FitTransform> {
        let f1_opt = if wide { fill_box(1.0, true) } else { None };
        let got = match f1_opt {
            Some(fb) => join_box(line_box, fb),
            None => line_box,
        };
        if !(got[2] > got[0]) || !is_past(got, &want_cur) {
            return None;
        }
        let mid0 = centre_of_lone(recipe, s, &seen_ix(&l_base), Some(st));

        struct NeedRes {
            ok: bool,
            d: [f64; 2],
            b: [f64; 4],
        }
        let need = |q: f64| -> NeedRes {
            let lq = if (q - 1.0).abs() < 1e-12 {
                l_base.clone()
            } else {
                layers_of_unfitted_with_space(recipe, s / q, false, Some(st), Some(st))
            };
            let mut b = ink_box_of(&lq, s / q, Some(st), None);
            if !(b[2] > b[0]) {
                return NeedRes {
                    ok: false,
                    d: [0.0, 0.0],
                    b,
                };
            }
            if wide {
                let Some(fb) = fill_box(q, true) else {
                    return NeedRes {
                        ok: false,
                        d: [0.0, 0.0],
                        b,
                    };
                };
                b = join_box(b, fb);
            }
            if let Some(m0) = mid0 {
                let m = centre_of_lone(recipe, s / q, &seen_ix(&lq), Some(st));
                let mut r = 1.0_f64;
                if let Some(mv) = m {
                    for a in [0, 1] {
                        if mv[a] - b[a] > 1e-6 {
                            r = r.min((m0[a] - want_cur[a]) / (mv[a] - b[a]));
                        }
                        if b[a + 2] - mv[a] > 1e-6 {
                            r = r.min((want_cur[a + 2] - m0[a]) / (b[a + 2] - mv[a]));
                        }
                    }
                    return NeedRes {
                        ok: r >= q - 1e-4,
                        d: [m0[0] - mv[0] * q, m0[1] - mv[1] * q],
                        b,
                    };
                }
                return NeedRes {
                    ok: false,
                    d: [0.0, 0.0],
                    b,
                };
            }

            let mut ok = true;
            let d = [0, 1].map(|a| {
                let c = (b[a] + b[a + 2]) * 0.5;
                let at = (own_cur[a] + own_cur[a + 2]) * 0.5 - c * q;
                let lo_e = q * b[a] + at;
                let hi_e = q * b[a + 2] + at;
                let raw_mv = if lo_e < want_cur[a] {
                    want_cur[a] - lo_e
                } else if hi_e > want_cur[a + 2] {
                    want_cur[a + 2] - hi_e
                } else {
                    0.0
                };
                let mv = raw_mv.clamp(-FIT_MOVE, FIT_MOVE);
                if lo_e + mv < want_cur[a] - 1e-4 || hi_e + mv > want_cur[a + 2] + 1e-4 {
                    ok = false;
                }
                at + mv
            });
            NeedRes { ok, d, b }
        };

        let tried = |q: f64| if wide { round4(q) } else { q };
        let mut lo = tried((s / FIT_HEAVIEST).max(0.5));
        let mut hi = 1.0_f64;
        let mut at = need(1.0);
        let mut passes = 9usize;
        let mut k = 1.0_f64;

        if !at.ok {
            let size_of = |b: [f64; 4], q: f64| [q * (b[2] - b[0]), q * (b[3] - b[1])];
            let room = size_of(want_cur, 1.0);
            let f1_sz = size_of(got, 1.0);
            let mut guessed = false;
            if wide {
                let as_sz = size_of(own_cur, 1.0);
                let q1_raw = [0, 1]
                    .map(|a| {
                        if f1_sz[a] > room[a] {
                            (room[a] - f1_sz[a] + as_sz[a]) / as_sz[a]
                        } else {
                            1.0
                        }
                    })
                    .into_iter()
                    .fold(f64::INFINITY, f64::min)
                    - 0.0005;
                let q1 = tried(q1_raw);
                if q1 > lo && q1 < 1.0 {
                    let r1 = need(q1);
                    if r1.ok {
                        let fn_sz = size_of(r1.b, q1);
                        let q2_raw = [0, 1]
                            .map(|a| {
                                if f1_sz[a] > room[a] && f1_sz[a] - fn_sz[a] > 1e-6 {
                                    1.0 - ((f1_sz[a] - room[a]) * (1.0 - q1))
                                        / (f1_sz[a] - fn_sz[a])
                                } else {
                                    1.0
                                }
                            })
                            .into_iter()
                            .fold(f64::INFINITY, f64::min)
                            - 0.0003;
                        let q2 = tried(q2_raw);
                        if q2 > q1 + 0.0008 && q2 < 1.0 {
                            let r2 = need(q2);
                            if r2.ok {
                                lo = q2;
                                at = r2;
                                passes = 0;
                            } else {
                                lo = q1;
                                at = r1;
                                passes = 0;
                            }
                        } else {
                            lo = q1;
                            at = r1;
                            passes = 0;
                        }
                        guessed = true;
                    } else {
                        let q0 = tried(q1 - 0.01);
                        if q0 > lo {
                            let r0 = need(q0);
                            if r0.ok {
                                lo = q0;
                                at = r0;
                                hi = q1;
                                passes = 4;
                                guessed = true;
                            }
                        }
                    }
                }
            }
            if !guessed {
                at = need(lo);
                while !at.ok && lo < 0.95 {
                    lo += 0.05;
                    at = need(lo);
                }
                if !at.ok {
                    return None;
                }
            }
            for _ in 0..passes {
                let q = tried((lo + hi) * 0.5);
                let r = need(q);
                if r.ok {
                    lo = q;
                    at = r;
                } else {
                    hi = q;
                }
            }
            k = lo;
        }

        let mut dx = at.d[0];
        let mut dy = at.d[1];
        if (k - 1.0).abs() < 1e-12 && mid0.is_none() {
            let inside_axis = |a: usize, d_val: f64| {
                !is_out(got[a] + d_val, a, &want_cur)
                    && !is_out(got[a + 2] + d_val, a + 2, &want_cur)
            };
            for (a, slot) in [(0usize, &mut dx), (1usize, &mut dy)] {
                let d_cur = *slot;
                let cand1 = js_round(d_cur * 2.0) * 0.5;
                let cand2 = (d_cur.signum() * (d_cur.abs() * 2.0 - 1e-6).ceil()) * 0.5;
                if inside_axis(a, cand1) {
                    *slot = cand1;
                } else if inside_axis(a, cand2) {
                    *slot = cand2;
                }
            }
        }
        Some(FitTransform {
            k: round4(k),
            dx: round3(dx),
            dy: round3(dy),
        })
    };

    let mut fit = solve(false, own, want);
    let fk = fit.map_or(1.0, |f| f.k);
    if let Some(f_cur) = fill_box(fk, true) {
        let under = |b: [f64; 4], ft: Option<FitTransform>| -> [f64; 4] {
            let k = ft.map_or(1.0, |x| x.k);
            let dx = ft.map_or(0.0, |x| x.dx);
            let dy = ft.map_or(0.0, |x| x.dy);
            [b[0] * k + dx, b[1] * k + dy, b[2] * k + dx, b[3] * k + dy]
        };
        if is_past(under(f_cur, fit), &want) {
            if let Some(f0) = fill_box(1.0, false) {
                own = join_box(own, f0);
                want = [
                    own[0].min(1.0),
                    own[1].min(1.0),
                    own[2].max(23.0),
                    own[3].max(23.0),
                ];
            }
            if is_past(under(f_cur, fit), &want)
                && let Some(wide_fit) = solve(true, own, want)
            {
                fit = Some(wide_fit);
            }
        }
    }
    fit
}

// ---- kit.mjs::freeEnds, coverCorners, holdEnds, flatEnds, cutPoints, levelClips ---------------

#[derive(Clone, Copy, Debug)]
enum EndState {
    Joined,
    Free,
    Corner(f64),
    Hold(f64),
    Level,
}

impl EndState {
    fn is_true_free(self) -> bool {
        matches!(self, Self::Free)
    }

    fn is_level(self) -> bool {
        matches!(self, Self::Level)
    }

    fn run_of(self, r: f64) -> f64 {
        match self {
            Self::Corner(f) => f * r,
            Self::Free | Self::Level => r,
            Self::Hold(k) => k * r,
            Self::Joined => 0.0,
        }
    }
}

fn nearest_on(p: [f64; 2], q: &[[f64; 2]]) -> [f64; 2] {
    let mut best = f64::INFINITY;
    let mut at = q.first().copied().unwrap_or(p);
    for k in 1..q.len() {
        let a = q[k - 1];
        let b = q[k];
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let l2 = dx * dx + dy * dy;
        let denom = if l2 != 0.0 { l2 } else { 1.0 };
        let f = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / denom).clamp(0.0, 1.0);
        let c = [a[0] + f * dx, a[1] + f * dy];
        let d = (p[0] - c[0]).hypot(p[1] - c[1]);
        if d < best {
            best = d;
            at = c;
        }
    }
    at
}

fn has_oval_arc(d: &str) -> bool {
    parse_path(d)
        .into_iter()
        .any(|cmd| cmd.c == b'A' && (cmd.a[0] - cmd.a[1]).abs() > 1e-6)
}

fn compute_free_and_hold_ends(
    layers: &[RawLayer],
    s: f64,
    fill: bool,
    style: Option<&ActiveStyle>,
    apart_fn: &dyn Fn(Option<&str>, Option<&str>, bool) -> bool,
) -> Vec<Vec<[EndState; 2]>> {
    let h = s * 0.5;
    let limit = style
        .filter(|st| st.join_miter)
        .map(|st| st.miter_limit)
        .unwrap_or(0.0);
    let gap = gap_of(s, style);

    #[derive(Clone)]
    struct SubPoly {
        pts: Vec<[f64; 2]>,
        oval: bool,
    }
    let live_indices: Vec<usize> = layers
        .iter()
        .enumerate()
        .filter_map(|(i, l)| (!l.ghost).then_some(i))
        .collect();
    let lines: Vec<(usize, Vec<SubPoly>)> = live_indices
        .iter()
        .map(|&li| {
            let l = &layers[li];
            let subs = split_subpaths(&l.d)
                .into_iter()
                .filter_map(|sub| {
                    let pts = flatten(sub).into_iter().next().unwrap_or_default();
                    (!pts.is_empty()).then(|| SubPoly {
                        pts,
                        oval: has_oval_arc(sub),
                    })
                })
                .collect();
            (li, subs)
        })
        .collect();

    struct CutSeg {
        li: usize,
        a: [f64; 2],
        b: [f64; 2],
        w: f64,
    }
    let cuts: Vec<CutSeg> = live_indices
        .iter()
        .filter_map(|&li| {
            let cut = layers[li].cut.as_ref()?;
            let fp = flatten(&cut.d);
            let first = fp.first()?;
            (first.len() >= 2).then(|| CutSeg {
                li,
                a: first[0],
                b: first[1],
                w: cut.w * 0.5,
            })
        })
        .collect();

    let in_band = |p: [f64; 2], a: [f64; 2], b: [f64; 2], w: f64| {
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let l = dx.hypot(dy).max(1e-12);
        let t = ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l;
        ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / l < w && t > -w && t < l + w
    };

    let away_poly = |pts: &[[f64; 2]], last: bool| -> Option<[f64; 2]> {
        let p = if last { *pts.last()? } else { pts[0] };
        let q = if last {
            pts.iter()
                .rev()
                .copied()
                .find(|v| (v[0] - p[0]).hypot(v[1] - p[1]) > 1e-4)?
        } else {
            pts.iter()
                .copied()
                .find(|v| (v[0] - p[0]).hypot(v[1] - p[1]) > 1e-4)?
        };
        let len = (q[0] - p[0]).hypot(q[1] - p[1]);
        Some([(q[0] - p[0]) / len, (q[1] - p[1]) / len])
    };

    let mut out: Vec<Vec<[EndState; 2]>> = vec![Vec::new(); layers.len()];

    struct CornerCand {
        li: usize,
        sub_i: usize,
        last: bool,
        p: [f64; 2],
        a: [f64; 2],
        hits: Vec<(usize, Option<usize>)>,
    }
    let mut corners = Vec::<CornerCand>::new();

    let find_hits = |live_pos: usize,
                     li: usize,
                     own_sub: Option<usize>,
                     p: [f64; 2],
                     a: Option<[f64; 2]>|
     -> Vec<(usize, Option<usize>)> {
        let l = &layers[li];
        let l_tf = l.tf.as_deref().unwrap_or("");
        let mut res = Vec::new();
        for (other_pos, &(mi, ref other_subs)) in lines.iter().enumerate() {
            let m = &layers[mi];
            let m_tf = m.tf.as_deref().unwrap_or("");
            if m_tf != l_tf {
                continue;
            }
            let same_part = match (l.part.as_deref(), m.part.as_deref()) {
                (Some(lp), Some(mp)) => lp == mp,
                _ => mi == li,
            };
            let clears = (l.cut_d.is_some() || l.gap || l.occ)
                && other_pos < live_pos
                && !same_part
                && l.on.is_none();
            if clears {
                continue;
            }
            if m.k == "solid" {
                for sp in other_subs {
                    if inside(p, std::slice::from_ref(&sp.pts)) {
                        res.push((mi, None));
                    }
                }
            } else {
                let rad = h / m.sc.unwrap_or(1.0);
                for (si, sp) in other_subs.iter().enumerate() {
                    if mi == li && own_sub == Some(si) {
                        continue;
                    }
                    if sp.pts.len() <= 1 {
                        continue;
                    }
                    if distance(p, std::slice::from_ref(&sp.pts)) <= rad + 1e-3 {
                        let c = nearest_on(p, &sp.pts);
                        let w = [p[0] - c[0], p[1] - c[1]];
                        let d = w[0].hypot(w[1]);
                        let overhangs = a.is_some_and(|av| {
                            d >= OVERHANG_BY * rad - 1e-3
                                && -(w[0] * av[0] + w[1] * av[1]) >= OVERHANG_ACROSS * d
                        });
                        if !overhangs {
                            res.push((mi, Some(si)));
                        }
                    }
                }
            }
        }
        res
    };

    for (live_pos, &(li, ref subs)) in lines.iter().enumerate() {
        let l = &layers[li];
        if l.k == "solid" {
            continue;
        }
        if let Some([f0, f1]) = l.free_override {
            let st0 = if f0 { EndState::Free } else { EndState::Joined };
            let st1 = if f1 { EndState::Free } else { EndState::Joined };
            out[li] = vec![[st0, st1]; subs.len()];
            continue;
        }
        let l_tf = l.tf.as_deref().unwrap_or("");
        let is_cut = |p: [f64; 2]| {
            cuts.iter().any(|c| {
                c.li != li
                    && layers[c.li].tf.as_deref().unwrap_or("") == l_tf
                    && in_band(p, c.a, c.b, c.w)
            })
        };
        let is_behind = |p: [f64; 2]| {
            lines[live_pos + 1..].iter().any(|&(mi, ref osubs)| {
                let m = &layers[mi];
                let same_part = match (l.part.as_deref(), m.part.as_deref()) {
                    (Some(lp), Some(mp)) => lp == mp,
                    _ => false,
                };
                if !((m.gap || m.occ)
                    && m.cut_d.is_none()
                    && m.cut.is_none()
                    && !same_part
                    && m.tf.as_deref().unwrap_or("") == l_tf
                    && m.sc.is_none())
                {
                    return false;
                }
                let raw_polys: Vec<Vec<[f64; 2]>> = osubs.iter().map(|s| s.pts.clone()).collect();
                ((m.occ || m.k == "solid") && inside(p, &raw_polys))
                    || distance(p, &raw_polys)
                        < (if m.k == "solid" { 0.0 } else { h }) + gap - h * 0.5
            })
        };

        let eval_end = |sub_i: usize, sp: &SubPoly, last: bool| -> EndState {
            let p = if last { *sp.pts.last().unwrap() } else { sp.pts[0] };
            let a = away_poly(&sp.pts, last);
            if is_cut(p) || is_behind(p) {
                return EndState::Joined;
            }
            let hits = find_hits(live_pos, li, Some(sub_i), p, a);
            if hits.is_empty() {
                return EndState::Free;
            }
            let (mi, q_si_opt) = hits[0];
            let m = &layers[mi];
            let Some(q_si) = q_si_opt else {
                return EndState::Joined;
            };
            let Some(av) = a else {
                return EndState::Joined;
            };
            let m_pos = lines.iter().position(|&(x, _)| x == mi).unwrap();
            let q = &lines[m_pos].1[q_si];
            if limit == 0.0
                || hits.len() > 1
                || sp.oval
                || q.oval
                || l.cap_butt
                || m.cap_butt
                || m.free_override.is_some()
                || (m.sc.unwrap_or(1.0) - l.sc.unwrap_or(1.0)).abs() > 1e-9
            {
                return EndState::Joined;
            }
            let at_end = [false, true].into_iter().find(|&e| {
                let qp = if e { *q.pts.last().unwrap() } else { q.pts[0] };
                (qp[0] - p[0]).hypot(qp[1] - p[1]) < 0.02
            });
            let closed_q = (q.pts[0][0] - q.pts.last().unwrap()[0])
                .hypot(q.pts[0][1] - q.pts.last().unwrap()[1])
                < 1e-6;
            let Some(bv) = at_end.filter(|_| !closed_q).and_then(|e| away_poly(&q.pts, e)) else {
                return EndState::Joined;
            };
            let half = (av[0] * bv[0] + av[1] * bv[1]).clamp(-1.0, 1.0).acos() * 0.5;
            if half > 1.55 || 1.0 / half.sin() > limit {
                return EndState::Joined;
            }
            let ext = 1.0 / half.tan();
            if apart_fn(l.n.as_deref(), m.n.as_deref(), false) && ext > JOINT_APART {
                EndState::Joined
            } else {
                EndState::Corner(ext)
            }
        };

        out[li] = subs
            .iter()
            .enumerate()
            .map(|(si, sp)| [eval_end(si, sp, false), eval_end(si, sp, true)])
            .collect();

        if limit > 0.0 && !l.cap_butt && l.part.as_deref() != Some("slash") {
            for (si, sp) in subs.iter().enumerate() {
                for last in [false, true] {
                    let p = if last { *sp.pts.last().unwrap() } else { sp.pts[0] };
                    if matches!(out[li][si][usize::from(last)], EndState::Joined)
                        && let Some(av) = away_poly(&sp.pts, last)
                        && !is_cut(p)
                        && !is_behind(p)
                    {
                        let hits = find_hits(live_pos, li, Some(si), p, Some(av));
                        corners.push(CornerCand {
                            li,
                            sub_i: si,
                            last,
                            p,
                            a: av,
                            hits,
                        });
                    }
                }
            }
        }
    }

    // `coverCorners` (`kit.mjs:154-213`)
    if !corners.is_empty() {
        corners.sort_by_key(|c| usize::from(c.a[0].abs().min(c.a[1].abs()) >= 0.02));
        let same_pt = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) < 1e-6;
        let inked = |q: [f64; 2], pts: &[[f64; 2]], r: f64, run: [f64; 2]| -> bool {
            let mut p_dedup = Vec::<[f64; 2]>::with_capacity(pts.len());
            for &v in pts {
                if p_dedup.last().is_none_or(|&prev| !same_pt(v, prev)) {
                    p_dedup.push(v);
                }
            }
            let n = p_dedup.len();
            let shut = n > 2 && same_pt(p_dedup[0], p_dedup[n - 1]);
            for k in 1..n {
                let a = p_dedup[k - 1];
                let b = p_dedup[k];
                let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-12);
                let ux = (b[0] - a[0]) / len;
                let uy = (b[1] - a[1]) / len;
                let t = (q[0] - a[0]) * ux + (q[1] - a[1]) * uy;
                let w = ((q[0] - a[0]) * uy - (q[1] - a[1]) * ux).abs();
                let lo_t = if k == 1 && !shut { -run[0] } else { 0.0 };
                let hi_t = len + if k + 1 == n && !shut { run[1] } else { 0.0 };
                if w <= r && t >= lo_t && t <= hi_t {
                    return true;
                }
                let next_opt = if k + 1 < n {
                    Some(p_dedup[k + 1])
                } else if shut && n > 1 {
                    Some(p_dedup[1])
                } else {
                    None
                };
                let Some(next) = next_opt else {
                    continue;
                };
                if (q[0] - b[0]).hypot(q[1] - b[1]) > r {
                    continue;
                }
                let l2 = (next[0] - b[0]).hypot(next[1] - b[1]).max(1e-12);
                let vx = (next[0] - b[0]) / l2;
                let vy = (next[1] - b[1]) / l2;
                let sin_half = ((1.0 - (-ux * vx - uy * vy)) * 0.5).max(0.0).sqrt();
                if sin_half * limit >= 1.0 {
                    return true;
                }
                let ox = ux - vx;
                let oy = uy - vy;
                let ol = ox.hypot(oy).max(1e-12);
                if ((q[0] - b[0]) * ox + (q[1] - b[1]) * oy) / ol <= r * sin_half {
                    return true;
                }
            }
            false
        };

        let runs_on = |q_pts: &[[f64; 2]], p: [f64; 2], a: [f64; 2], r: f64| -> bool {
            let mut p_dedup = Vec::<[f64; 2]>::with_capacity(q_pts.len());
            for &v in q_pts {
                if p_dedup.last().is_none_or(|&prev| !same_pt(v, prev)) {
                    p_dedup.push(v);
                }
            }
            let n = p_dedup.len();
            if n < 2 {
                return false;
            }
            let shut = n > 2 && same_pt(p_dedup[0], p_dedup[n - 1]);
            let mut turns = Vec::<[f64; 2]>::new();
            for (k, &v) in p_dedup.iter().enumerate() {
                let pa = if k > 0 {
                    Some(p_dedup[k - 1])
                } else if shut && n >= 2 {
                    Some(p_dedup[n - 2])
                } else {
                    None
                };
                let pb = if k + 1 < n {
                    Some(p_dedup[k + 1])
                } else if shut && n >= 2 {
                    Some(p_dedup[1])
                } else {
                    None
                };
                let (Some(pa), Some(pb)) = (pa, pb) else {
                    turns.push(v);
                    continue;
                };
                let u = [v[0] - pa[0], v[1] - pa[1]];
                let w = [pb[0] - v[0], pb[1] - v[1]];
                if u[0] * w[0] + u[1] * w[1] < 0.9 * u[0].hypot(u[1]) * w[0].hypot(w[1]) {
                    turns.push(v);
                }
            }
            let c = nearest_on(p, &p_dedup);
            let seg_k = (1..n).find(|&j| {
                let d1 = (p_dedup[j][0] - c[0]).hypot(p_dedup[j][1] - c[1]);
                let d2 = (p_dedup[j - 1][0] - c[0]).hypot(p_dedup[j - 1][1] - c[1]);
                let ds = (p_dedup[j][0] - p_dedup[j - 1][0]).hypot(p_dedup[j][1] - p_dedup[j - 1][1]);
                (d1 + d2 - ds).abs() < 1e-6
            });
            if let Some(k) = seg_k {
                let sx = p_dedup[k][0] - p_dedup[k - 1][0];
                let sy = p_dedup[k][1] - p_dedup[k - 1][1];
                if (sx * a[0] + sy * a[1]).abs() > 0.7 * sx.hypot(sy) {
                    return false;
                }
            }
            turns.into_iter().all(|v| (v[0] - c[0]).hypot(v[1] - c[1]) > r)
        };

        for cand in corners {
            let l = &layers[cand.li];
            if fill && l.on.is_some() {
                continue;
            }
            if cand
                .hits
                .iter()
                .any(|&(mi, _)| apart_fn(l.n.as_deref(), layers[mi].n.as_deref(), true))
            {
                continue;
            }
            let skip = cand.hits.iter().any(|&(mi, q_si_opt)| {
                let m = &layers[mi];
                if m.k == "solid" {
                    return true;
                }
                let Some(q_si) = q_si_opt else {
                    return true;
                };
                let m_pos = lines.iter().position(|&(x, _)| x == mi).unwrap();
                runs_on(
                    &lines[m_pos].1[q_si].pts,
                    cand.p,
                    cand.a,
                    h / m.sc.unwrap_or(1.0),
                )
            });
            if skip {
                continue;
            }
            let r = h / l.sc.unwrap_or(1.0);
            let l_tf = l.tf.as_deref().unwrap_or("");
            let mut bare = 0usize;
            for k in 0..24 {
                let t = (TAU * k as f64) / 24.0;
                let q = [cand.p[0] + 0.9 * r * t.cos(), cand.p[1] + 0.9 * r * t.sin()];
                let covered = lines.iter().any(|&(mi, ref osubs)| {
                    let m = &layers[mi];
                    if m.tf.as_deref().unwrap_or("") != l_tf || (fill && m.on.is_some()) {
                        return false;
                    }
                    if m.k == "solid" || (fill && m.k == "shell") {
                        let raw_polys: Vec<Vec<[f64; 2]>> =
                            osubs.iter().map(|s| s.pts.clone()).collect();
                        if inside(q, &raw_polys) {
                            return true;
                        }
                    }
                    if m.k != "solid" {
                        let mr = h / m.sc.unwrap_or(1.0);
                        for (j, o) in osubs.iter().enumerate() {
                            let f = out[mi]
                                .get(j)
                                .copied()
                                .unwrap_or([EndState::Joined, EndState::Joined]);
                            if inked(q, &o.pts, mr, [f[0].run_of(r), f[1].run_of(r)]) {
                                return true;
                            }
                        }
                    }
                    false
                });
                if !covered {
                    bare += 1;
                }
            }
            if bare >= 2 {
                out[cand.li][cand.sub_i][usize::from(cand.last)] = EndState::Free;
            }
        }
    }

    for &li in &live_indices {
        for (si, ends) in level_ends_of_layer(&layers[li], s, 0.0)
            .into_iter()
            .enumerate()
        {
            for e in 0..2 {
                if ends[e].is_some()
                    && let Some(slot) = out[li].get_mut(si)
                    && slot[e].is_true_free()
                {
                    slot[e] = EndState::Level;
                }
            }
        }
    }

    // `holdEnds` (`kit.mjs:233-277`)
    let clear = clear_of(s, style);
    let near1 = style.map(|st| st.space.near).unwrap_or(0.0);
    let keep = (clear * END_CLOSE).max(SPACING_CORNER * near1);

    struct HoldSub {
        li: usize,
        si: usize,
        sub_str: String,
        accel: AccelPolys,
        r: f64,
        away: Option<[[f64; 2]; 2]>,
        ends: Option<[[f64; 2]; 2]>,
        tips: Option<Vec<[f64; 2]>>,
    }
    let mut hold_subs = Vec::<HoldSub>::new();
    for (li, l) in layers.iter().enumerate() {
        if l.ghost || l.d.is_empty() || l.tf.is_some() {
            continue;
        }
        for (si, sub) in split_subpaths(&l.d).into_iter().enumerate() {
            let fp = flatten(sub);
            let Some(p0) = fp.into_iter().next() else {
                continue;
            };
            if p0.is_empty() {
                continue;
            }
            let is_open = l.k == "line" && !ends_with_z(sub) && !l.cap_butt;
            let away = if is_open && p0.len() > 1 {
                away_from(sub)
            } else {
                None
            };
            let ends = away.map(|_| [p0[0], *p0.last().unwrap()]);
            let accel = AccelPolys::new(std::slice::from_ref(&p0));
            hold_subs.push(HoldSub {
                li,
                si,
                sub_str: sub.to_string(),
                accel,
                r: if l.k == "solid" { 0.0 } else { h },
                away,
                ends,
                tips: None,
            });
        }
    }

    let face_pts = |ends: [[f64; 2]; 2], away: [[f64; 2]; 2], e: usize, k: f64| -> [[f64; 2]; 5] {
        let [x, y] = ends[e];
        let [ux, uy] = away[e];
        [-1.0, -0.5, 0.0, 0.5, 1.0]
            .map(|c| [x + ux * h * k - uy * h * c, y + uy * h * k + ux * h * c])
    };

    let faces: Vec<Vec<Vec<[f64; 2]>>> = hold_subs
        .iter()
        .map(|q| {
            let (Some(away), Some(ends)) = (q.away, q.ends) else {
                return Vec::new();
            };
            let free_q = out[q.li]
                .get(q.si)
                .copied()
                .unwrap_or([EndState::Joined, EndState::Joined]);
            let mut list = Vec::new();
            for e in [0usize, 1usize] {
                if free_q[e].is_true_free() {
                    list.push(face_pts(ends, away, e, 1.0).to_vec());
                } else if free_q[e].is_level()
                    && let Some(le) = level_ends_of_layer(&layers[q.li], s, 0.0)
                        .get(q.si)
                        .and_then(|pair| pair[e])
                {
                    list.push(le.corners().to_vec());
                }
            }
            list
        })
        .collect();

    for a in 0..hold_subs.len() {
        let (Some(q_away), Some(q_ends)) = (hold_subs[a].away, hold_subs[a].ends) else {
            continue;
        };
        let q_li = hold_subs[a].li;
        let q_si = hold_subs[a].si;
        for e in [0usize, 1usize] {
            let cur_state = out[q_li]
                .get(q_si)
                .map(|pair| pair[e])
                .unwrap_or(EndState::Joined);
            if !cur_state.is_true_free() {
                continue;
            }
            let along = (0..2).find(|&ax| q_away[e][ax].abs() > 1.0 - 1e-6);
            let is_row = along.is_some_and(|ax| {
                hold_subs
                    .iter()
                    .enumerate()
                    .filter(|&(b, o)| {
                        b != a
                            && o.away.is_some()
                            && [0usize, 1usize].into_iter().any(|i| {
                                (o.away.unwrap()[i][ax] - q_away[e][ax]).abs() < 1e-3
                                    && (o.ends.unwrap()[i][ax] - q_ends[e][ax]).abs() < 0.02
                            })
                    })
                    .count()
                    > 1
            });

            struct NearSub {
                b: usize,
                least: f64,
            }
            let mut near_subs = Vec::<NearSub>::new();
            for b in 0..hold_subs.len() {
                if b == a {
                    continue;
                }
                let o_li = hold_subs[b].li;
                let front = &layers[o_li.max(q_li)];
                if o_li != q_li
                    && (front.gap || front.occ || front.cut.is_some() || front.cut_d.is_some())
                {
                    continue;
                }
                let had = hold_subs[b].accel.distance(q_ends[e]) - h - hold_subs[b].r;
                if had > 0.1 && had < 3.0 * h + clear {
                    let target = if near1 > 0.0
                        && (layers[q_li].part.as_deref() == Some("badge") || is_row)
                    {
                        clear * END_CLOSE
                    } else {
                        keep
                    };
                    if hold_subs[b].tips.is_none() {
                        hold_subs[b].tips = Some(if hold_subs[b].r > 0.0 {
                            let mut tmp = layers[o_li].clone();
                            tmp.d = hold_subs[b].sub_str.clone();
                            miter_tips_of(&[tmp], s, style)
                        } else {
                            Vec::new()
                        });
                    }
                    near_subs.push(NearSub {
                        b,
                        least: had.min(target),
                    });
                }
            }
            if near_subs.is_empty() {
                continue;
            }
            let short_fn = |k: f64| -> f64 {
                let f_pts = face_pts(q_ends, q_away, e, k);
                near_subs
                    .iter()
                    .map(|ns| {
                        let o = &hold_subs[ns.b];
                        let tips = o.tips.as_deref().unwrap_or(&[]);
                        let min_d = f_pts
                            .iter()
                            .map(|&p| {
                                let mut d = o.accel.distance(p) - o.r;
                                for &tp in tips {
                                    d = d.min((tp[0] - p[0]).hypot(tp[1] - p[1]));
                                }
                                for g_face in &faces[ns.b] {
                                    d = d.min(distance(p, std::slice::from_ref(g_face)));
                                }
                                d
                            })
                            .fold(f64::INFINITY, f64::min);
                        ns.least - min_d
                    })
                    .fold(f64::NEG_INFINITY, f64::max)
            };
            if short_fn(1.0) < 0.1 {
                continue;
            }
            let mut lo = 0.0_f64;
            let mut hi = 1.0_f64;
            for _ in 0..8 {
                let k = (lo + hi) * 0.5;
                if short_fn(k) <= 0.0 {
                    lo = k;
                } else {
                    hi = k;
                }
            }
            out[q_li][q_si][e] = EndState::Hold(round3(lo));
        }
    }

    if !fill {
        for a in 0..hold_subs.len() {
            let q = &hold_subs[a];
            let (Some(q_away), Some(q_ends)) = (q.away, q.ends) else {
                continue;
            };
            let ql = &layers[q.li];
            if !ql.gap || ql.cut.is_some() || ql.cut_d.is_some() {
                continue;
            }
            let back: Vec<usize> = (0..hold_subs.len())
                .filter(|&b| {
                    let ol = &layers[hold_subs[b].li];
                    ol.k != "solid"
                        && hold_subs[b].li < q.li
                        && (ql.part.is_none() || ol.part != ql.part)
                })
                .collect();
            for e in [0usize, 1usize] {
                let most_opt = match out[q.li].get(q.si).map(|p| p[e]) {
                    Some(EndState::Free) => Some(1.0),
                    Some(EndState::Hold(k)) => Some(k),
                    _ => None,
                };
                let Some(most) = most_opt else {
                    continue;
                };
                let bites = |k: f64| -> bool {
                    let out_r = h * k + gap;
                    let w = h + gap;
                    let [x, y] = q_ends[e];
                    let [ux, uy] = q_away[e];
                    [-1.0, 1.0].into_iter().any(|sgn| {
                        let c = [x + ux * out_r - uy * w * sgn, y + uy * out_r + ux * w * sgn];
                        back.iter()
                            .any(|&bi| hold_subs[bi].r - hold_subs[bi].accel.distance(c) > NICK)
                    })
                };
                if !bites(most) {
                    continue;
                }
                let mut k = most - 0.05;
                while k > -1e-6 {
                    if !bites(k) {
                        out[q.li][q.si][e] = EndState::Hold(round3(k.max(0.0)));
                        break;
                    }
                    k -= 0.05;
                }
            }
        }
    }

    out
}

/// Direct port of `kit.mjs::dropEmpty`.
fn drop_empty(d: &str) -> String {
    if d.is_empty()
        || !d.bytes().any(|b| matches!(b, b'L' | b'H' | b'V'))
        || d.bytes().any(|b| b.is_ascii_lowercase() && b != b'z' && b != b'e')
    {
        return d.to_string();
    }
    let mut out = String::with_capacity(d.len());
    for sub in split_subpaths(d) {
        let mut cmds = Vec::<&str>::new();
        let bytes = sub.as_bytes();
        let mut start = 0usize;
        for i in 1..bytes.len() {
            if bytes[i].is_ascii_uppercase() {
                cmds.push(&sub[start..i]);
                start = i;
            }
        }
        if start < bytes.len() {
            cmds.push(&sub[start..]);
        }

        let mut keep = Vec::<&str>::with_capacity(cmds.len());
        let mut x = f64::NAN;
        let mut y = f64::NAN;
        let mut gone = false;
        for &c_str in &cmds {
            let k = c_str.as_bytes()[0];
            let nums: Vec<f64> = parse_numbers(c_str);
            let to = match k {
                b'H' => [*nums.last().unwrap_or(&x), y],
                b'V' => [x, *nums.last().unwrap_or(&y)],
                b'Z' => [x, y],
                _ if nums.len() >= 2 => [nums[nums.len() - 2], nums[nums.len() - 1]],
                _ => [x, y],
            };
            if matches!(k, b'L' | b'H' | b'V')
                && nums.len() <= 2
                && (to[0] - x).abs() < 1e-6
                && (to[1] - y).abs() < 1e-6
            {
                gone = true;
                continue;
            }
            keep.push(c_str);
            x = to[0];
            y = to[1];
        }
        if gone && keep.iter().any(|c| !matches!(c.as_bytes()[0], b'M' | b'Z')) {
            for s in keep {
                out.push_str(s);
            }
        } else {
            out.push_str(sub);
        }
    }
    out
}

fn parse_numbers(s: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'-' || b == b'+' || b == b'.' || b.is_ascii_digit() {
            let start = i;
            if b == b'-' || b == b'+' {
                i += 1;
            }
            let mut dot = false;
            while i < bytes.len() {
                match bytes[i] {
                    b'0'..=b'9' => i += 1,
                    b'.' if !dot => {
                        dot = true;
                        i += 1;
                    }
                    b'e' | b'E' => {
                        i += 1;
                        if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
                            i += 1;
                        }
                        while i < bytes.len() && bytes[i].is_ascii_digit() {
                            i += 1;
                        }
                        break;
                    }
                    _ => break,
                }
            }
            if let Ok(v) = s[start..i].parse::<f64>() {
                out.push(v);
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Direct port of `kit.mjs::cutPoints`.
fn cut_points(d: &str, point_deg: f64) -> String {
    if d.is_empty()
        || !(point_deg > 0.0)
        || d.bytes().any(|b| b.is_ascii_lowercase() && b != b'z' && b != b'e')
    {
        return d.to_string();
    }
    let cos_lim = ((point_deg * PI) / 180.0).cos();
    let cusp_lim = ((CUSP_DEG * PI) / 180.0).cos();
    let mut result = String::with_capacity(d.len() + 32);

    for sub in split_subpaths(d) {
        let cmds = parse_path(sub);
        if cmds.is_empty() {
            result.push_str(sub);
            continue;
        }
        let shut = cmds.last().is_some_and(|c| c.c == b'Z');
        struct SegPiece {
            c: u8,
            a: Vec<f64>,
            from: [f64; 2],
            to: [f64; 2],
            out: [f64; 2],
            on: [f64; 2],
            z: bool,
        }
        let mut segs = Vec::<SegPiece>::new();
        let mut at = [cmds[0].a[0], cmds[0].a[1]];
        let mut bail = false;
        for cmd in &cmds[1..] {
            let to = if cmd.c == b'Z' {
                [cmds[0].a[0], cmds[0].a[1]]
            } else {
                cmd.end_xy()
            };
            if (to[0] - at[0]).hypot(to[1] - at[1]) > 1e-6 {
                let c_ch = if cmd.c == b'Z' { b'L' } else { cmd.c };
                let args_vec: Vec<f64> = if cmd.c == b'Z' {
                    vec![to[0], to[1]]
                } else {
                    cmd.args().to_vec()
                };
                let mut tmp = format!("M{} {}{}", at[0], at[1], c_ch as char);
                for (i, v) in args_vec.iter().enumerate() {
                    if i > 0 {
                        tmp.push(' ');
                    }
                    let _ = write!(tmp, "{v}");
                }
                let Some(u) = away_from(&tmp) else {
                    bail = true;
                    break;
                };
                segs.push(SegPiece {
                    c: c_ch,
                    a: args_vec,
                    from: at,
                    to,
                    out: u[0],
                    on: u[1],
                    z: cmd.c == b'Z',
                });
            } else if cmd.c != b'Z' && cmd.c != b'L' {
                bail = true;
                break;
            }
            at = to;
        }
        if bail || segs.is_empty() {
            result.push_str(sub);
            continue;
        }
        let across = |p: &SegPiece, q: &SegPiece| -> Option<[f64; 2]> {
            let back = [-p.on[0], -p.on[1]];
            let fwd = [-q.out[0], -q.out[1]];
            let dot = back[0] * fwd[0] + back[1] * fwd[1];
            if dot <= cos_lim
                || dot > cusp_lim
                || (p.to[0] - p.from[0]).hypot(p.to[1] - p.from[1]) < SHORT_SEG
                || (q.to[0] - q.from[0]).hypot(q.to[1] - q.from[1]) < SHORT_SEG
            {
                return None;
            }
            let m = (back[0] + fwd[0]).hypot(back[1] + fwd[1]);
            if m < 1e-12 {
                return None;
            }
            let w = [-(back[1] + fwd[1]) / m, (back[0] + fwd[0]) / m];
            let turn = if w[0] * (fwd[0] - back[0]) + w[1] * (fwd[1] - back[1]) < 0.0 {
                -1.0
            } else {
                1.0
            };
            Some([w[0] * ACROSS_CUT * turn, w[1] * ACROSS_CUT * turn])
        };

        let w_list: Vec<Option<[f64; 2]>> = (0..segs.len())
            .map(|i| {
                if i + 1 < segs.len() {
                    across(&segs[i], &segs[i + 1])
                } else if shut && segs.len() > 1 {
                    across(&segs[i], &segs[0])
                } else {
                    None
                }
            })
            .collect();
        if !w_list.iter().any(Option::is_some) {
            result.push_str(sub);
            continue;
        }
        result.push('M');
        push_pt(&mut result, cmds[0].a[0], cmds[0].a[1]);
        for (i, p) in segs.iter().enumerate() {
            let last = i + 1 == segs.len();
            let v = w_list[i];
            let mut a = p.a.clone();
            if last && let Some(vv) = v {
                let alen = a.len();
                a[alen - 2] -= vv[0];
                a[alen - 1] -= vv[1];
            }
            if !(last && p.z && v.is_none()) {
                result.push(p.c as char);
                for (j, &val) in a.iter().enumerate() {
                    if j > 0 {
                        result.push(' ');
                    }
                    push_num(&mut result, val);
                }
            }
            if let Some(vv) = v
                && !last
            {
                result.push('L');
                push_pt(&mut result, p.to[0] + vv[0], p.to[1] + vv[1]);
            }
        }
        if shut {
            result.push('Z');
        }
    }
    result
}

/// Direct port of `kit.mjs::flatEnds`.
fn flat_ends(
    d: &str,
    free: &[[EndState; 2]],
    reach: f64,
    more: f64,
    box_opt: Option<[f64; 4]>,
) -> String {
    if d.is_empty() {
        return String::new();
    }
    let part = |p: [f64; 2], u: [f64; 2]| -> f64 {
        let mut k = 1.0_f64;
        for i in [0usize, 1usize] {
            let along = u[i].abs();
            let across = u[1 - i].abs();
            if along < 1e-6 || reach <= 0.0 {
                continue;
            }
            let room = match box_opt {
                Some(b) => {
                    if u[i] > 0.0 {
                        (b[i + 2] - (p[i] + reach)).max(0.0)
                    } else {
                        (p[i] - reach - b[i]).max(0.0)
                    }
                }
                None => 0.0,
            };
            k = k.min((reach * (1.0 - across) + room) / (along * reach));
        }
        k.max(0.0)
    };
    let fits_box = |f: f64, p: [f64; 2], u: [f64; 2]| -> bool {
        let Some(b) = box_opt else {
            return true;
        };
        [-1.0, 1.0].into_iter().all(|k| {
            let cx = p[0] + u[0] * reach * f - k * u[1] * reach;
            let cy = p[1] + u[1] * reach * f + k * u[0] * reach;
            cx >= b[0] - 0.05 && cy >= b[1] - 0.05 && cx <= b[2] + 0.05 && cy <= b[3] + 0.05
        })
    };
    let ext = |f: EndState, p: [f64; 2], u: [f64; 2]| -> f64 {
        match f {
            EndState::Level => {
                let min_u = u[0].abs().min(u[1].abs());
                let max_u = u[0].abs().max(u[1].abs()).max(1e-12);
                ((reach + more) * (1.0 + min_u)) / max_u + 0.05
            }
            EndState::Corner(f_val) => {
                if fits_box(f_val, p, u) {
                    (reach + more) * f_val
                } else {
                    more
                }
            }
            EndState::Free => reach * part(p, u) + more,
            EndState::Hold(k_val) => reach * part(p, u).min(k_val) + more,
            EndState::Joined => more * 0.5,
        }
    };

    let mut out = String::with_capacity(d.len() + 32);
    for (i, sub) in split_subpaths(d).into_iter().enumerate() {
        if ends_with_z(sub) {
            out.push_str(sub);
            continue;
        }
        let fp = flatten(sub);
        let Some(pts) = fp.first() else {
            out.push_str(sub);
            continue;
        };
        if pts.is_empty() || pts.iter().any(|q| !q[0].is_finite() || !q[1].is_finite()) {
            out.push_str(sub);
            continue;
        }
        let a = pts[0];
        let b = *pts.last().unwrap();
        let Some([u, v]) = away_from(sub) else {
            let e = reach + more;
            if e > 0.0 {
                out.push('M');
                push_pt(&mut out, a[0] - e, a[1]);
                out.push('L');
                push_pt(&mut out, a[0] + e, a[1]);
            } else {
                out.push_str(sub);
            }
            continue;
        };
        let [f0, f1] = free.get(i).copied().unwrap_or([EndState::Free, EndState::Free]);
        let e0 = ext(f0, a, u);
        let e1 = ext(f1, b, v);
        if e0 > 0.0 {
            out.push('M');
            push_pt(&mut out, a[0] + u[0] * e0, a[1] + u[1] * e0);
            out.push('L');
            out.push_str(sub.strip_prefix('M').unwrap_or(sub).trim_start());
        } else {
            out.push_str(sub);
        }
        if e1 > 0.0 {
            out.push('L');
            push_pt(&mut out, b[0] + v[0] * e1, b[1] + v[1] * e1);
        }
    }
    out
}

/// Direct port of `kit.mjs::levelClips`.
fn level_clips(
    l: &RawLayer,
    s: f64,
    more: f64,
    free: &[[EndState; 2]],
    style: Option<&ActiveStyle>,
) -> Vec<String> {
    struct ClipItem {
        box2: [[f64; 2]; 2],
        d: String,
    }
    let mut groups = Vec::<Vec<ClipItem>>::new();
    let mut add = |pts: [[f64; 2]; 4]| {
        let box2 = [
            [
                pts.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min),
                pts.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max),
            ],
            [
                pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min),
                pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max),
            ],
        ];
        let mut d = String::from("M");
        for (idx, &[x, y]) in pts.iter().enumerate() {
            if idx > 0 {
                d.push('L');
            }
            push_pt(&mut d, x, y);
        }
        d.push('Z');
        let item = ClipItem { box2, d };
        if let Some(grp) = groups.iter_mut().find(|g| {
            g.iter().all(|o| {
                (0..2).any(|k| o.box2[k][1] < box2[k][0] || box2[k][1] < o.box2[k][0])
            })
        }) {
            grp.push(item);
        } else {
            groups.push(vec![item]);
        }
    };

    for (i, ends) in level_ends_of_layer(l, s, more).into_iter().enumerate() {
        for e in 0..2 {
            let Some(q) = ends[e] else {
                continue;
            };
            if !free.get(i).is_some_and(|pair| pair[e].is_level()) {
                continue;
            }
            let sc = l.sc.unwrap_or(1.0);
            let deep = ((s + 2.0 * more) / sc) * q.u[1 - q.a].abs() + 0.08;
            let side = q.u[q.a].signum();
            let go = (q.u[1 - q.a] / q.u[q.a].abs().max(1e-12)) * deep;
            let w = q.w + 0.1;
            let raw_pts = [
                [q.c - w, q.line],
                [q.c + w, q.line],
                [q.c + w + go, q.line + side * deep],
                [q.c - w + go, q.line + side * deep],
            ];
            add(raw_pts.map(|[x, y]| if q.a != 0 { [x, y] } else { [y, x] }));
        }
    }

    for q in trim_corners_of_layer(l, s, more, style) {
        let out_line = q.line + q.side * (q.past_cut() + 0.1);
        let b0 = q.b - q.t * (q.r + 0.1);
        let b1 = q.b - q.t * q.r + q.t * (q.past_cut() * q.slope + 0.1);
        let raw_pts = [
            [q.line, b0],
            [out_line, b0],
            [out_line, b1],
            [q.line, b1],
        ];
        add(raw_pts.map(|[x, y]| if q.a != 0 { [y, x] } else { [x, y] }));
    }

    groups
        .into_iter()
        .map(|g| {
            let mut s_out = String::from("M-12 -12H36V36H-12Z");
            for h in g {
                s_out.push_str(&h.d);
            }
            s_out
        })
        .collect()
}

// ---- kit.mjs::lightOf, tintOf, litClips --------------------------------------------------------

fn light_of(recipe: &IconRecipe, layers: &[RawLayer]) -> HashSet<usize> {
    if let Some(explicit) = &recipe.light {
        return layers
            .iter()
            .enumerate()
            .filter_map(|(i, l)| {
                l.n.as_ref()
                    .is_some_and(|n| explicit.contains(n))
                    .then_some(i)
            })
            .collect();
    }
    let live: Vec<usize> = layers
        .iter()
        .enumerate()
        .filter_map(|(i, l)| (!l.ghost).then_some(i))
        .collect();
    let by_name: HashMap<&str, &RawLayer> = layers
        .iter()
        .filter_map(|l| l.n.as_deref().map(|n| (n, l)))
        .collect();
    let inner: Vec<usize> = live
        .iter()
        .copied()
        .filter(|&i| {
            let l = &layers[i];
            l.role.as_deref() == Some("detail")
                || l.on
                    .as_deref()
                    .and_then(|on| by_name.get(on))
                    .is_some_and(|h| h.k == "shell")
        })
        .collect();
    if !inner.is_empty() && inner.len() < live.len() {
        return inner.into_iter().collect();
    }
    let sec: Vec<usize> = live
        .iter()
        .copied()
        .filter(|&i| layers[i].role.as_deref() == Some("secondary"))
        .collect();
    if sec.len() < live.len() {
        sec.into_iter().collect()
    } else {
        HashSet::new()
    }
}

fn tint_of(recipe: &IconRecipe, layers: &[RawLayer]) -> HashSet<usize> {
    if let Some(explicit) = &recipe.tint {
        return layers
            .iter()
            .enumerate()
            .filter_map(|(i, l)| {
                (l.k == "shell" && l.n.as_ref().is_some_and(|n| explicit.contains(n)))
                    .then_some(i)
            })
            .collect();
    }
    layers
        .iter()
        .enumerate()
        .filter_map(|(i, l)| {
            (l.k == "shell" && !l.ghost && l.role.as_deref().unwrap_or("primary") != "detail")
                .then_some(i)
        })
        .collect()
}

struct GridNear {
    cells: HashMap<(i32, i32), Vec<[f64; 4]>>,
}

impl GridNear {
    fn new(polys: &[Vec<[f64; 2]>]) -> Self {
        let mut cells = HashMap::<(i32, i32), Vec<[f64; 4]>>::new();
        for q in polys {
            for k in 1..q.len() {
                let [ax, ay] = q[k - 1];
                let [bx, by] = q[k];
                let sg = [ax, ay, bx - ax, by - ay];
                let i0 = ax.min(bx).floor() as i32;
                let i1 = ax.max(bx).floor() as i32;
                let j0 = ay.min(by).floor() as i32;
                let j1 = ay.max(by).floor() as i32;
                for i in i0..=i1 {
                    for j in j0..=j1 {
                        cells.entry((i, j)).or_default().push(sg);
                    }
                }
            }
        }
        Self { cells }
    }

    fn is_near(&self, [px, py]: [f64; 2], thr: f64) -> bool {
        let i0 = (px - thr).floor() as i32;
        let i1 = (px + thr).floor() as i32;
        let j0 = (py - thr).floor() as i32;
        let j1 = (py + thr).floor() as i32;
        for i in i0..=i1 {
            for j in j0..=j1 {
                if let Some(list) = self.cells.get(&(i, j)) {
                    for &[ax, ay, dx, dy] in list {
                        let ll = dx * dx + dy * dy;
                        let denom = if ll != 0.0 { ll } else { 1.0 };
                        let t = (((px - ax) * dx + (py - ay) * dy) / denom).clamp(0.0, 1.0);
                        if (px - ax - t * dx).hypot(py - ay - t * dy) <= thr {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }
}

fn fine_poly(p: &[[f64; 2]], e: f64) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    for (k, &q) in p.iter().enumerate() {
        if k == 0 {
            out.push(q);
            continue;
        }
        let a = p[k - 1];
        let m = ((q[0] - a[0]).hypot(q[1] - a[1]) / e).ceil().max(1.0) as usize;
        for j in 1..=m {
            let f = j as f64 / m as f64;
            out.push([a[0] + (q[0] - a[0]) * f, a[1] + (q[1] - a[1]) * f]);
        }
    }
    out
}

fn side_of_polys([px, py]: [f64; 2], polys: &[Vec<[f64; 2]>]) -> i8 {
    let mut best = f64::INFINITY;
    let mut sg = 0i8;
    for q in polys {
        if q.len() < 2 {
            continue;
        }
        let open_poly =
            (q[0][0] - q[q.len() - 1][0]).hypot(q[0][1] - q[q.len() - 1][1]) > 1e-6;
        for k in 1..q.len() {
            let [ax, ay] = q[k - 1];
            let [bx, by] = q[k];
            let dx = bx - ax;
            let dy = by - ay;
            let ll = dx * dx + dy * dy;
            let denom = if ll != 0.0 { ll } else { 1.0 };
            let t = ((px - ax) * dx + (py - ay) * dy) / denom;
            let tc = t.clamp(0.0, 1.0);
            let e = (px - ax - tc * dx).hypot(py - ay - tc * dy);
            if e < best - 1e-9 {
                best = e;
                let at_end = ((t < 0.0 && k == 1) || (t > 1.0 && k + 1 == q.len())) && open_poly;
                let cross = dx * (py - ay) - dy * (px - ax);
                sg = if at_end || cross == 0.0 {
                    0
                } else if cross > 0.0 {
                    1
                } else {
                    -1
                };
            }
        }
    }
    sg
}

/// Direct port of `kit.mjs::litClips`.
fn compute_lit_clips(
    layers: &[RawLayer],
    keys: &[String],
    lit: &HashSet<usize>,
    s_at: f64,
    fx: &[LineFx],
) -> HashMap<usize, Vec<[String; 3]>> {
    let mut out = HashMap::<usize, Vec<[String; 3]>>::new();
    let dark_indices: Vec<usize> = layers
        .iter()
        .enumerate()
        .filter_map(|(i, m)| (!lit.contains(&i) && !m.ghost && m.k != "solid").then_some(i))
        .collect();
    if lit.is_empty() || dark_indices.is_empty() {
        return out;
    }

    let poses = motion_poses_for_clips(fx);
    let poly_box = |m: &[Vec<[f64; 2]>]| -> [f64; 4] {
        let mut b = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for p in m {
            for &[x, y] in p {
                b[0] = b[0].min(x);
                b[1] = b[1].min(y);
                b[2] = b[2].max(x);
                b[3] = b[3].max(y);
            }
        }
        b
    };

    let side_through = |p_pts: &[[f64; 2]],
                        m_polys: &[Vec<[f64; 2]>],
                        h: f64,
                        li: usize,
                        mi: usize,
                        shut: bool|
     -> Option<i8> {
        let eval_at = |pp: &[[f64; 2]], mm: &[Vec<[f64; 2]>]| -> HashSet<i8> {
            let gn = GridNear::new(mm);
            let accel = if shut {
                Some(AccelPolys::new(mm))
            } else {
                None
            };
            let mut set = HashSet::new();
            for &p in pp {
                if gn.is_near(p, h + 0.05) {
                    continue;
                }
                let v = if let Some(ref ac) = accel {
                    if ac.inside(p) { 1 } else { -1 }
                } else {
                    side_of_polys(p, mm)
                };
                if v != 0 {
                    set.insert(v);
                }
            }
            set
        };
        let side = eval_at(p_pts, m_polys);
        if side.len() != 1 {
            return None;
        }
        let &v = side.iter().next().unwrap();
        let l_key = keys[li].as_str();
        let m_key = keys[mi].as_str();
        let l_fit = layers[li].fit_by;
        let m_fit = layers[mi].fit_by;
        for frame in &poses {
            let ql = frame.get(l_key).copied().unwrap_or_default();
            let qm = frame.get(m_key).copied().unwrap_or_default();
            let same_fit = match (l_fit, m_fit) {
                (None, None) => true,
                (Some(a), Some(b)) => {
                    (a.k - b.k).abs() < 1e-9
                        && (a.dx - b.dx).abs() < 1e-9
                        && (a.dy - b.dy).abs() < 1e-9
                }
                _ => false,
            };
            if ql.same_rigid(&qm) && ql.gx.is_none() && ql.gy.is_none() && same_fit {
                continue;
            }
            if ql.a.unwrap_or(1.0) < 0.05
                || qm.a.unwrap_or(1.0) < 0.05
                || qm.w.unwrap_or(1.0) < 0.01
            {
                continue;
            }
            let p_moved: Vec<[f64; 2]> =
                p_pts.iter().map(|&p| ql.transform_point(p, l_fit)).collect();
            let m_moved: Vec<Vec<[f64; 2]>> = m_polys
                .iter()
                .map(|q| q.iter().map(|&p| qm.transform_point(p, m_fit)).collect())
                .collect();
            let now = eval_at(&p_moved, &m_moved);
            if now.len() > 1 || (now.len() == 1 && !now.contains(&v)) {
                return None;
            }
        }
        Some(v)
    };

    let is_closed_path = |d: &str| {
        let m_cnt = d.bytes().filter(|&b| b == b'M').count();
        let z_cnt = d.bytes().filter(|&b| b == b'Z').count();
        m_cnt > 0 && m_cnt == z_cnt
    };
    let straight_seg = |d: &str| -> Option<[[f64; 2]; 2]> {
        let cmds: Vec<SvgCmd> = parse_path(d);
        (cmds.len() == 2 && cmds[0].c == b'M' && cmds[1].c == b'L')
            .then(|| [[cmds[0].a[0], cmds[0].a[1]], [cmds[1].a[0], cmds[1].a[1]]])
    };

    let mut sorted_lit: Vec<usize> = lit.iter().copied().collect();
    sorted_lit.sort_unstable();

    for li in sorted_lit {
        let l = &layers[li];
        if l.k == "solid" || l.d.is_empty() {
            continue;
        }
        let h = s_at / l.sc.unwrap_or(1.0) * 0.5;
        let p_samples: Vec<[f64; 2]> = flatten(&l.d)
            .into_iter()
            .flat_map(|p| fine_poly(&p, 0.1))
            .collect();
        if p_samples.is_empty() {
            continue;
        }
        let lb = poly_box(std::slice::from_ref(&p_samples));
        let mut list = Vec::<[String; 3]>::new();
        let l_tf = l.tf.as_deref().unwrap_or("");

        for &mi in &dark_indices {
            let m = &layers[mi];
            if m.tf.as_deref().unwrap_or("") != l_tf || m.d.is_empty() {
                continue;
            }
            let m_polys = flatten(&m.d);
            if m_polys.is_empty() {
                continue;
            }
            let mb = poly_box(&m_polys);
            if lb[0] > mb[2] + h + 0.05
                || mb[0] > lb[2] + h + 0.05
                || lb[1] > mb[3] + h + 0.05
                || mb[1] > lb[3] + h + 0.05
            {
                continue;
            }
            let m_grid = GridNear::new(&m_polys);
            if !p_samples.iter().any(|&p| m_grid.is_near(p, h + 0.02)) {
                continue;
            }
            let shut = is_closed_path(&m.d);
            let seg = if shut { None } else { straight_seg(&m.d) };
            if shut || seg.is_some() {
                if let Some(v) = side_through(&p_samples, &m_polys, h, li, mi, shut) {
                    if shut {
                        list.push([
                            keys[mi].clone(),
                            if v > 0 { "in" } else { "out" }.to_string(),
                            String::new(),
                        ]);
                        continue;
                    }
                    let [[ax, ay], [bx, by]] = seg.unwrap();
                    let len = (bx - ax).hypot(by - ay).max(1e-12);
                    let ux = (bx - ax) / len;
                    let uy = (by - ay) / len;
                    let nx = -uy * (v as f64);
                    let ny = ux * (v as f64);
                    let big_r = 40.0;
                    let mut d_side = String::from("M");
                    let pt = |out_s: &mut String, t: f64, o: f64| {
                        push_pt(out_s, ax + ux * t + nx * o, ay + uy * t + ny * o);
                    };
                    pt(&mut d_side, -big_r, 0.0);
                    d_side.push('L');
                    pt(&mut d_side, len + big_r, 0.0);
                    d_side.push('L');
                    pt(&mut d_side, len + big_r, big_r);
                    d_side.push('L');
                    pt(&mut d_side, -big_r, big_r);
                    d_side.push('Z');
                    list.push([keys[mi].clone(), "side".to_string(), d_side]);
                    continue;
                }
            }

            let mut strips = String::new();
            let w_strip = s_at / m.sc.unwrap_or(1.0) + 0.5;
            for piece in split_subpaths(&l.d) {
                let q_samples: Vec<[f64; 2]> = flatten(piece)
                    .into_iter()
                    .flat_map(|p| fine_poly(&p, 0.1))
                    .collect();
                if q_samples.is_empty() || !q_samples.iter().any(|&p| m_grid.is_near(p, h + 0.02))
                {
                    continue;
                }
                let q_grid = GridNear::new(std::slice::from_ref(&q_samples));
                for raw in &m_polys {
                    let r1 = std::slice::from_ref(raw);
                    let r1_grid = GridNear::new(r1);
                    if !q_samples.iter().any(|&p| r1_grid.is_near(p, h + 0.02)) {
                        continue;
                    }
                    let Some(v) = side_through(&q_samples, r1, h, li, mi, false) else {
                        continue;
                    };
                    let d_fine = fine_poly(raw, 0.25);
                    let hit: Vec<bool> = (0..d_fine.len())
                        .map(|k| {
                            k > 0
                                && q_grid.is_near(
                                    [
                                        (d_fine[k][0] + d_fine[k - 1][0]) * 0.5,
                                        (d_fine[k][1] + d_fine[k - 1][1]) * 0.5,
                                    ],
                                    2.0 * h + 0.3,
                                )
                        })
                        .collect();
                    let mut k = 1usize;
                    while k < d_fine.len() {
                        if !hit[k] || hit[k - 1] {
                            k += 1;
                            continue;
                        }
                        let mut e = k;
                        while e + 1 < d_fine.len() && hit[e + 1] {
                            e += 1;
                        }
                        let a_idx = k.saturating_sub(2);
                        let b_idx = (d_fine.len() - 1).min(e + 1);
                        let run = &d_fine[a_idx..=b_idx];
                        let mut off: Vec<[f64; 2]> = (0..run.len())
                            .map(|j| {
                                let p0 = run[j.saturating_sub(1)];
                                let p1 = run[(run.len() - 1).min(j + 1)];
                                let tl = (p1[0] - p0[0]).hypot(p1[1] - p0[1]).max(1e-12);
                                [
                                    run[j][0] - ((-(p1[1] - p0[1]) / tl) * (v as f64) * w_strip),
                                    run[j][1] - (((p1[0] - p0[0]) / tl) * (v as f64) * w_strip),
                                ]
                            })
                            .collect();
                        off.reverse();
                        let mut poly_pts: Vec<[f64; 2]> = run.to_vec();
                        poly_pts.extend(off);
                        let area: f64 = (0..poly_pts.len())
                            .map(|j| {
                                let q0 = poly_pts[j];
                                let r0 = poly_pts[(j + 1) % poly_pts.len()];
                                q0[0] * r0[1] - r0[0] * q0[1]
                            })
                            .sum();
                        if area < 0.0 {
                            poly_pts.reverse();
                        }
                        let mut ring_closed = poly_pts.clone();
                        ring_closed.push(poly_pts[0]);
                        let ring_slice = std::slice::from_ref(&ring_closed);
                        let ring_accel = AccelPolys::new(ring_slice);
                        let ring_grid = GridNear::new(ring_slice);
                        let overlaps_other = p_samples.iter().any(|&p| {
                            !r1_grid.is_near(p, h + 0.05)
                                && (ring_accel.inside(p) || ring_grid.is_near(p, h))
                        });
                        if !overlaps_other {
                            strips.push('M');
                            for (idx, &[px, py]) in poly_pts.iter().enumerate() {
                                if idx > 0 {
                                    strips.push('L');
                                }
                                push_pt(&mut strips, px, py);
                            }
                            strips.push('Z');
                        }
                        k = e + 1;
                    }
                }
            }
            if !strips.is_empty() {
                list.push([keys[mi].clone(), "strip".to_string(), strips]);
            }
        }
        if !list.is_empty() {
            out.insert(li, list);
        }
    }
    out
}

// ---- Top-level snapshot preparation (`kit.mjs::render`) ----------------------------------------

pub(crate) fn prepare_snap(
    recipe: &IconRecipe,
    fx: &[LineFx],
    s_stroke: f64,
    s_geo: f64,
    variant: Variant,
    shape: LineShape,
) -> PreparedSnap {
    let style = style_at(shape);
    let style_ref = style.as_ref();

    let whole_fit = fit_of_whole(recipe, s_geo, style_ref);
    let (s_eff, at_eff) = match whole_fit {
        Some(f) => (s_stroke / f.k, s_geo / f.k),
        None => (s_stroke, s_geo),
    };

    let fill = variant == Variant::Fill;
    let duo = variant == Variant::SolidTint;
    let two = variant == Variant::LineDuo;

    let base_layers = layers_of_unfitted(recipe, at_eff, fill, style_ref);
    let keys: Vec<String> = base_layers
        .iter()
        .enumerate()
        .map(|(i, l)| l.n.clone().unwrap_or_else(|| i.to_string()))
        .collect();
    let parts: Vec<String> = base_layers
        .iter()
        .enumerate()
        .map(|(i, l)| l.part.clone().unwrap_or_else(|| format!("#{i}")))
        .collect();

    let lit_set = if two {
        light_of(recipe, &base_layers)
    } else {
        HashSet::new()
    };

    let extra_fill_shells: Vec<RawLayer> = if duo {
        layers_of_unfitted(recipe, at_eff, true, style_ref)
            .into_iter()
            .filter(|l| l.only.as_deref() == Some("fill") && l.k == "shell")
            .collect()
    } else {
        Vec::new()
    };

    let tinted_base: HashSet<usize> = if duo {
        let mut combined = base_layers.clone();
        combined.extend(extra_fill_shells.clone());
        let all_tinted = tint_of(recipe, &combined);
        all_tinted
            .into_iter()
            .filter(|&idx| idx < base_layers.len())
            .collect()
    } else {
        HashSet::new()
    };

    let tinted_extra: Vec<RawLayer> = if duo {
        let mut combined = base_layers.clone();
        let base_len = combined.len();
        combined.extend(extra_fill_shells.clone());
        let all_tinted = tint_of(recipe, &combined);
        extra_fill_shells
            .into_iter()
            .enumerate()
            .filter_map(|(i, l)| all_tinted.contains(&(base_len + i)).then_some(l))
            .collect()
    } else {
        Vec::new()
    };

    let clips_map = if two {
        compute_lit_clips(&base_layers, &keys, &lit_set, at_eff, fx)
    } else {
        HashMap::new()
    };

    let moving_sets: Vec<Vec<&str>> = fx
        .iter()
        .filter(|f| f.on.is_some() && !matches!(f.t.as_str(), "draw" | "variable"))
        .map(|f| {
            f.on.as_ref()
                .unwrap()
                .iter()
                .flat_map(|g| g.iter().map(String::as_str))
                .collect()
        })
        .collect();
    let apart_fn = |a: Option<&str>, b: Option<&str>, own: bool| -> bool {
        let a_s = a.unwrap_or("");
        let b_s = b.unwrap_or("");
        moving_sets.iter().any(|on| {
            let has_a = on.contains(&a_s);
            let has_b = on.contains(&b_s);
            has_a != has_b && (!own || has_a)
        })
    };

    let cap_flat = style_ref.is_some_and(|st| st.cap_flat);
    let join_miter = style_ref.is_some_and(|st| st.join_miter);
    let miter_limit = style_ref.map_or(2.0, |st| st.miter_limit);
    let point_deg = style_ref
        .filter(|st| st.join_miter)
        .and_then(|st| st.corner.map(|c| c.point))
        .unwrap_or(0.0);

    let free_ends = if cap_flat {
        compute_free_and_hold_ends(&base_layers, s_eff, fill, style_ref, &apart_fn)
    } else {
        vec![Vec::new(); base_layers.len()]
    };
    let ink_box_flat = if cap_flat {
        let for_box: Vec<RawLayer> = if fill {
            base_layers.iter().filter(|l| l.on.is_none()).cloned().collect()
        } else {
            base_layers.clone()
        };
        Some(ink_box_of(&for_box, s_eff, None, None))
    } else {
        None
    };

    let gap_wide = gap_of(s_eff, style_ref);
    let has_near = style_ref.is_some_and(|st| st.space.near > 0.0);
    let band_on = |li: usize, mi: usize| -> f64 {
        let l = &base_layers[li];
        let m = &base_layers[mi];
        if !has_near || l.tf.is_some() || m.tf.is_some() || l.d.is_empty() || m.d.is_empty() {
            return gap_wide;
        }
        let m_polys = flatten(&m.d);
        let l_pts = sample_of(&l.d);
        if m_polys.is_empty() || l_pts.is_empty() {
            return gap_wide;
        }
        let m_accel = AccelPolys::new(&m_polys);
        let r = (if l.k == "solid" { 0.0 } else { s_eff * 0.5 })
            + (if m.k == "solid" { 0.0 } else { s_eff * 0.5 });
        let clear = l_pts
            .iter()
            .map(|&p| m_accel.distance(p))
            .fold(f64::INFINITY, f64::min)
            - r;
        if !(clear > 0.5 && clear < gap_wide) {
            return gap_wide;
        }
        if m.occ {
            let shut: Vec<Vec<[f64; 2]>> = m_polys
                .iter()
                .filter(|q| !q.is_empty())
                .map(|q| {
                    let mut c = q.clone();
                    c.push(q[0]);
                    c
                })
                .collect();
            if inside(l_pts[0], &shut) {
                return gap_wide;
            }
        }
        clear - 0.01
    };

    let solid_form = |l: &RawLayer| l.k == "solid" || (l.k == "shell" && fill);

    let d0_list: Vec<String> = base_layers
        .iter()
        .map(|l| {
            if join_miter && !l.trim {
                cut_points(&drop_empty(&l.d), point_deg)
            } else {
                l.d.clone()
            }
        })
        .collect();

    let mut prepared_layers = Vec::with_capacity(base_layers.len());
    for (i, l) in base_layers.iter().enumerate() {
        let filled = solid_form(l);
        let sc = l.sc.unwrap_or(1.0);
        let d0 = &d0_list[i];
        let d_main = if cap_flat && !l.cap_butt && !filled {
            flat_ends(
                d0,
                &free_ends[i],
                s_eff * 0.5 / sc,
                0.0,
                if l.tf.is_some() { None } else { ink_box_flat },
            )
        } else {
            d0.clone()
        };
        let main_level_clips = if !l.cap_butt && !filled {
            level_clips(l, s_eff, 0.0, &free_ends[i], style_ref)
        } else {
            Vec::new()
        };

        // Precompute per-back-layer clear-band geometry for front layers `i` with `gap || occ`
        let mut d_band_cache = Vec::<(usize, String, f64)>::new();
        let mut band_level_clips = HashMap::<usize, Vec<String>>::new();
        if (l.gap || l.occ) && l.cut_d.is_none() && l.cut.is_none() {
            let band_filled = if l.occ { true } else { filled };
            for back_i in 0..i {
                if parts[back_i] == parts[i] {
                    continue;
                }
                let extra = 2.0 * band_on(back_i, i);
                let d_band = if cap_flat && !l.cap_butt && !band_filled {
                    flat_ends(
                        d0,
                        &free_ends[i],
                        s_eff * 0.5 / sc,
                        extra * 0.5 / sc,
                        if l.tf.is_some() { None } else { ink_box_flat },
                    )
                } else {
                    d0.clone()
                };
                if !l.cap_butt && !band_filled {
                    let b_clips = level_clips(l, s_eff, extra * 0.5, &free_ends[i], style_ref);
                    if !b_clips.is_empty() {
                        band_level_clips.insert(back_i, b_clips);
                    }
                }
                d_band_cache.push((back_i, d_band, extra));
            }
        }

        prepared_layers.push(PreparedLayer {
            raw_d: l.d.clone(),
            d0: d0.clone(),
            d: d_main,
            d_band_cache,
            k: l.k.clone(),
            key: keys[i].clone(),
            part: parts[i].clone(),
            lit: lit_set.contains(&i),
            tint: tinted_base.contains(&i),
            tint_d: l.whole.clone().unwrap_or_else(|| l.d.clone()),
            ghost: l.ghost,
            gap: l.gap,
            occ: l.occ,
            through: l.through,
            trim: l.trim,
            butt: l.cap_butt,
            on: l.on.clone(),
            tf: l.tf.clone(),
            sc: l.sc,
            cut_d: l.cut_d.clone(),
            cut: l.cut.as_ref().map(|c| PreparedCut {
                d: c.d.clone(),
                w: c.w,
            }),
            fit_by: l.fit_by,
            level_clips: main_level_clips,
            band_level_clips,
            clip: clips_map.get(&i).cloned().unwrap_or_default(),
        });
    }

    let mut prepared_areas = Vec::<PreparedArea>::new();
    if duo {
        for x in tinted_extra {
            prepared_areas.push(PreparedArea {
                key: x.n.unwrap_or_else(|| "x".to_string()),
                d: x.d,
                tf: x.tf,
                fit_by: x.fit_by,
            });
        }
        let mut raw_areas = recipe.draw_areas(at_eff, style_ref);
        if let Some(shift) = compute_spaced_shift(recipe, at_eff, style_ref) {
            raw_areas = shift.apply_areas(raw_areas);
        }
        for a in raw_areas {
            let matching = base_layers.iter().find(|l| l.n.as_deref() == Some(&a.n));
            prepared_areas.push(PreparedArea {
                tf: matching.and_then(|l| l.tf.clone()).or(a.tf),
                fit_by: matching.and_then(|l| l.fit_by),
                key: a.n,
                d: a.d,
            });
        }
    }

    PreparedSnap {
        s_eff,
        join_miter,
        miter_limit,
        cap_flat,
        band_cap_str: band_cap(style_ref),
        whole_fit,
        layers: prepared_layers,
        areas: prepared_areas,
    }
}
