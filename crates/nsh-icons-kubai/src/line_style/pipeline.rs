//! Full Kubai Line Style Engine pipeline (`spacing.mjs` + `kit.mjs` `layersRaw`,
//! `fitOf`, `partFits`, `freeEnds`, `coverCorners`, `holdEnds`, `flatEnds`,
//! `cutPoints`, `levelClips`, `bandOn`, and `litClips`).

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    f64::consts::{PI, TAU},
    fmt::Write as _,
    rc::Rc,
};

use crate::{
    line::{LineFx, LinePose, Variant, motion_poses_for_clips},
    svg_path::{fmt_num, path_has_sub_milli_precision, push_exact_num, push_num},
};

use super::{
    ActiveStyle, LineShape, band_cap, clear_of, counter_of, gap_of,
    geom::{
        AccelPolys, FitTransform, RawArea, RawCut, RawLayer, SvgCmd, away_from,
        away_from_with_start_dec, bbox_dist_sq, circ_path, distance, ends_with_z, fit_ends,
        flatten, flatten_grouped_strict, heights_meet, ink_box_of, ink_middle, inside,
        is_dot_subpath_with_start_dec, less_disc, level_ends_of_layer, mass_of, parse_path, placed,
        sample_of, scale_path_exact, scale_path_exact_with_precision, segments_of_strict,
        trim_corners_of_layer, trim_for_badge,
    },
    js_round,
    recipe::{AiFillSpec, IconRecipe},
    round3, round4, style_at,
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
    pub ends: Option<(String, f64)>,
}

#[derive(Clone, Debug)]
pub(crate) struct FlatArcMeta {
    pub free_ends: Vec<[EndState; 2]>,
    pub ink_box: Option<[f64; 4]>,
}

#[derive(Clone, Debug)]
pub(crate) struct PreparedLayer {
    pub raw_d: String,
    pub d0: String,
    pub d: String,
    pub flat_arc_meta: Option<FlatArcMeta>,
    pub default_band_extra: f64,
    pub default_band_d: Option<String>,
    pub default_band_clips: Vec<String>,
    pub band_overrides: HashMap<usize, (Option<Rc<str>>, f64, Vec<String>)>,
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
    s_bits: u64,
    geo_bits: u64,
    variant: u8,
    shape_bits: u64,
}

fn canonical_stroke_bits(v: f64) -> u64 {
    if v.is_nan() {
        f64::NAN.to_bits()
    } else {
        round3(v).to_bits()
    }
}

const SNAP_CACHE_CAP: usize = 1024;
const SNAP_CACHE_MAX_ENTRY_BYTES: usize = 512 * 1024;
const SNAP_CACHE_MAX_TOTAL_BYTES: usize = 16 * 1024 * 1024;

fn approx_snap_bytes(snap: &PreparedSnap) -> usize {
    let mut bytes = std::mem::size_of::<PreparedSnap>()
        .saturating_add(
            snap.layers
                .capacity()
                .saturating_mul(std::mem::size_of::<PreparedLayer>()),
        )
        .saturating_add(
            snap.areas
                .capacity()
                .saturating_mul(std::mem::size_of::<PreparedArea>()),
        );
    let mut seen_band_ptrs = HashSet::<*const u8>::new();
    for l in &snap.layers {
        bytes = bytes
            .saturating_add(l.raw_d.capacity())
            .saturating_add(l.d0.capacity())
            .saturating_add(l.d.capacity())
            .saturating_add(l.flat_arc_meta.as_ref().map_or(0, |m| {
                m.free_ends
                    .capacity()
                    .saturating_mul(std::mem::size_of::<[EndState; 2]>())
            }))
            .saturating_add(l.k.capacity())
            .saturating_add(l.key.capacity())
            .saturating_add(l.part.capacity())
            .saturating_add(l.tint_d.capacity())
            .saturating_add(l.on.as_ref().map_or(0, String::capacity))
            .saturating_add(l.tf.as_ref().map_or(0, String::capacity))
            .saturating_add(l.cut_d.as_ref().map_or(0, String::capacity))
            .saturating_add(l.cut.as_ref().map_or(0, |c| c.d.capacity()))
            .saturating_add(l.default_band_d.as_ref().map_or(0, String::capacity))
            .saturating_add(
                l.default_band_clips
                    .capacity()
                    .saturating_mul(std::mem::size_of::<String>()),
            )
            .saturating_add(
                l.band_overrides
                    .capacity()
                    .saturating_mul(std::mem::size_of::<(
                        usize,
                        (Option<Rc<str>>, f64, Vec<String>),
                    )>()),
            )
            .saturating_add(
                l.level_clips
                    .capacity()
                    .saturating_mul(std::mem::size_of::<String>()),
            )
            .saturating_add(
                l.clip
                    .capacity()
                    .saturating_mul(std::mem::size_of::<[String; 3]>()),
            );
        for lc in &l.default_band_clips {
            bytes = bytes.saturating_add(lc.capacity());
        }
        for (bd, _, clips) in l.band_overrides.values() {
            if let Some(rc_str) = bd
                && seen_band_ptrs.insert(rc_str.as_ptr())
            {
                bytes = bytes.saturating_add(rc_str.len());
            }
            bytes = bytes.saturating_add(
                clips
                    .capacity()
                    .saturating_mul(std::mem::size_of::<String>()),
            );
            for lc in clips {
                bytes = bytes.saturating_add(lc.capacity());
            }
        }
        for lc in &l.level_clips {
            bytes = bytes.saturating_add(lc.capacity());
        }
        for [a, b, c] in &l.clip {
            bytes = bytes
                .saturating_add(a.capacity())
                .saturating_add(b.capacity())
                .saturating_add(c.capacity());
        }
    }
    for a in &snap.areas {
        bytes = bytes
            .saturating_add(a.key.capacity())
            .saturating_add(a.d.capacity())
            .saturating_add(a.tf.as_ref().map_or(0, String::capacity));
    }
    bytes
}

struct SnapCacheState {
    entries: HashMap<SnapCacheKey, (Rc<PreparedSnap>, u64, usize)>,
    tick: u64,
    total_bytes: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct WholeFitCacheKey {
    record_hash: u64,
    geo_bits: u64,
    shape_bits: u64,
}

const WHOLE_FIT_CACHE_CAP: usize = 2048;

struct WholeFitCacheState {
    entries: HashMap<WholeFitCacheKey, (Option<FitTransform>, u64)>,
    tick: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct BaseLayersCacheKey {
    record_hash: u64,
    s_bits: u64,
    fill: bool,
    shape_bits: u64,
}

const BASE_LAYERS_CACHE_CAP: usize = 512;

struct BaseLayersCacheState {
    entries: HashMap<BaseLayersCacheKey, (Rc<Vec<RawLayer>>, u64)>,
    tick: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum LayerStyleTag {
    None,
    Active,
    SquaredCentre,
    SquaredRefs,
}

#[derive(Default)]
struct PrepMemo {
    spaced_shift: HashMap<u64, Option<Rc<SpacedShift>>>,
    layers_raw: HashMap<(u64, bool, LayerStyleTag), Rc<Vec<RawLayer>>>,
    part_fits: HashMap<u64, Option<Rc<HashMap<String, PartFitEntry>>>>,
    layers_unfitted: HashMap<(u64, bool, bool), Rc<Vec<RawLayer>>>,
}

thread_local! {
    static SNAP_CACHE: RefCell<SnapCacheState> = RefCell::new(SnapCacheState {
        entries: HashMap::new(),
        tick: 0,
        total_bytes: 0,
    });
    static WHOLE_FIT_CACHE: RefCell<WholeFitCacheState> = RefCell::new(WholeFitCacheState {
        entries: HashMap::new(),
        tick: 0,
    });
    static BASE_LAYERS_CACHE: RefCell<BaseLayersCacheState> = RefCell::new(BaseLayersCacheState {
        entries: HashMap::new(),
        tick: 0,
    });
}

fn lookup_base_layers_cached(key: BaseLayersCacheKey) -> Option<Rc<Vec<RawLayer>>> {
    BASE_LAYERS_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        guard.tick = guard.tick.wrapping_add(1);
        let tick = guard.tick;
        guard.entries.get_mut(&key).map(|entry| {
            entry.1 = tick;
            Rc::clone(&entry.0)
        })
    })
}

fn store_base_layers_cached(key: BaseLayersCacheKey, layers: Rc<Vec<RawLayer>>) {
    BASE_LAYERS_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        if guard.entries.len() >= BASE_LAYERS_CACHE_CAP && !guard.entries.contains_key(&key) {
            let mut order: Vec<(u64, BaseLayersCacheKey)> =
                guard.entries.iter().map(|(k, (_, ts))| (*ts, *k)).collect();
            order.sort_unstable_by_key(|(ts, _)| *ts);
            for &(_, k) in order.iter().take(64) {
                guard.entries.remove(&k);
            }
        }
        guard.tick = guard.tick.wrapping_add(1);
        let tick = guard.tick;
        guard.entries.insert(key, (layers, tick));
    });
}

fn lookup_whole_fit_cached(key: WholeFitCacheKey) -> Option<Option<FitTransform>> {
    WHOLE_FIT_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        guard.tick = guard.tick.wrapping_add(1);
        let tick = guard.tick;
        guard.entries.get_mut(&key).map(|entry| {
            entry.1 = tick;
            entry.0
        })
    })
}

fn store_whole_fit_cached(key: WholeFitCacheKey, fit: Option<FitTransform>) {
    WHOLE_FIT_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        if guard.entries.len() >= WHOLE_FIT_CACHE_CAP && !guard.entries.contains_key(&key) {
            let mut order: Vec<(u64, WholeFitCacheKey)> =
                guard.entries.iter().map(|(k, (_, ts))| (*ts, *k)).collect();
            order.sort_unstable_by_key(|(ts, _)| *ts);
            for &(_, k) in order.iter().take(128) {
                guard.entries.remove(&k);
            }
        }
        guard.tick = guard.tick.wrapping_add(1);
        let tick = guard.tick;
        guard.entries.insert(key, (fit, tick));
    });
}

pub(crate) fn peek_snap_cached(
    record_hash: u64,
    s_stroke: f64,
    s_geo: f64,
    variant: Variant,
    shape: LineShape,
) -> Option<Rc<PreparedSnap>> {
    let shape = shape.normalized();
    let key = SnapCacheKey {
        record_hash,
        s_bits: canonical_stroke_bits(s_stroke),
        geo_bits: canonical_stroke_bits(s_geo),
        variant: variant as u8,
        shape_bits: shape.cache_bits(),
    };
    SNAP_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        guard.tick = guard.tick.wrapping_add(1);
        let tick = guard.tick;
        guard.entries.get_mut(&key).map(|entry| {
            entry.1 = tick;
            Rc::clone(&entry.0)
        })
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_snap_cached(
    record_hash: u64,
    recipe: &IconRecipe,
    fx: &[LineFx],
    geo_fx: &[LineFx],
    s_stroke: f64,
    s_geo: f64,
    variant: Variant,
    shape: LineShape,
) -> Rc<PreparedSnap> {
    if let Some(hit) = peek_snap_cached(record_hash, s_stroke, s_geo, variant, shape) {
        return hit;
    }

    let shape = shape.normalized();
    let key = SnapCacheKey {
        record_hash,
        s_bits: canonical_stroke_bits(s_stroke),
        geo_bits: canonical_stroke_bits(s_geo),
        variant: variant as u8,
        shape_bits: shape.cache_bits(),
    };
    let snap = Rc::new(prepare_snap_with_hash(
        Some(record_hash),
        recipe,
        fx,
        geo_fx,
        s_stroke,
        s_geo,
        variant,
        shape,
    ));
    let entry_bytes = approx_snap_bytes(&snap);
    if entry_bytes <= SNAP_CACHE_MAX_ENTRY_BYTES {
        SNAP_CACHE.with(|cell| {
            let mut guard = cell.borrow_mut();
            if let Some((_, _, old_bytes)) = guard.entries.remove(&key) {
                guard.total_bytes = guard.total_bytes.saturating_sub(old_bytes);
            }
            if guard.entries.len() >= SNAP_CACHE_CAP
                || guard.total_bytes.saturating_add(entry_bytes) > SNAP_CACHE_MAX_TOTAL_BYTES
            {
                let mut order: Vec<(u64, SnapCacheKey)> = guard
                    .entries
                    .iter()
                    .map(|(k, (_, ts, _))| (*ts, *k))
                    .collect();
                order.sort_unstable_by_key(|(ts, _)| *ts);
                let cap_target = if guard.entries.len() >= SNAP_CACHE_CAP {
                    64
                } else {
                    0
                };
                let mut evicted = 0usize;
                for &(_, k) in &order {
                    let over_cap = evicted < cap_target;
                    let over_bytes =
                        guard.total_bytes.saturating_add(entry_bytes) > SNAP_CACHE_MAX_TOTAL_BYTES;
                    if !over_cap && !over_bytes {
                        break;
                    }
                    if let Some((_, _, b)) = guard.entries.remove(&k) {
                        guard.total_bytes = guard.total_bytes.saturating_sub(b);
                        evicted += 1;
                    }
                }
            }
            guard.tick = guard.tick.wrapping_add(1);
            let tick = guard.tick;
            guard.total_bytes = guard.total_bytes.saturating_add(entry_bytes);
            guard
                .entries
                .insert(key, (Rc::clone(&snap), tick, entry_bytes));
        });
    }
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
        layers[badge_idx]
            .cut_d
            .as_deref()
            .and_then(parse_disc_radius),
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

fn split_m_subpaths(d: &str) -> Vec<&str> {
    let bytes = d.as_bytes();
    let mut parts = Vec::new();
    let mut start = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'M' && i > start {
            parts.push(&d[start..i]);
            start = i;
        }
    }
    if start < d.len() {
        parts.push(&d[start..]);
    }
    parts
}

fn trim_each_for_ai(d: &str, near: &dyn Fn([f64; 2]) -> bool) -> Option<String> {
    let was = split_m_subpaths(d);
    let now: Vec<Option<String>> = was
        .iter()
        .map(|q| trim_for_badge(q, near, 2.5, 1.5))
        .collect();
    if now.iter().all(Option::is_none) {
        return None;
    }
    let mut out = String::with_capacity(d.len());
    for (i, piece) in now.into_iter().enumerate() {
        match piece {
            Some(s) => out.push_str(&s),
            None => out.push_str(was[i]),
        }
    }
    Some(out)
}

fn length_of_path(d: &str) -> f64 {
    flatten(d)
        .into_iter()
        .map(|poly| {
            poly.windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum::<f64>()
        })
        .sum()
}

fn parse_ai_numbers(rest: &str) -> Vec<f64> {
    let bytes = rest.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        let is_start = b.is_ascii_digit()
            || (b == b'-'
                && i + 1 < bytes.len()
                && (bytes[i + 1].is_ascii_digit() || bytes[i + 1] == b'.'))
            || (b == b'.' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit());
        if !is_start {
            i += 1;
            continue;
        }
        let start = i;
        if bytes[i] == b'-' {
            i += 1;
        }
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'.' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
        }
        if let Ok(v) = rest[start..i].parse::<f64>() {
            out.push(v);
        }
    }
    out
}

fn fmt_js_plain_num(v: f64) -> String {
    if v == 0.0 {
        "0".to_string()
    } else {
        format!("{v}")
    }
}

fn ai_ellipse_to_curves(from: [f64; 2], v: &[f64]) -> String {
    let (x0, y0) = (from[0], from[1]);
    let (rx, ry, large, sweep, x1, y1) = (v[0], v[1], v[3] != 0.0, v[4] != 0.0, v[5], v[6]);
    let ax = x0 / rx;
    let ay = y0 / ry;
    let bx = x1 / rx;
    let by = y1 / ry;
    let mx = (ax - bx) * 0.5;
    let my = (ay - by) * 0.5;
    let q = mx * mx + my * my;
    let m = 1.0_f64.max(q.sqrt());
    let sign = if large == sweep { -1.0 } else { 1.0 };
    let f = (0.0_f64.max((m * m) / q - 1.0)).sqrt() * sign;
    let cx = (ax + bx) * 0.5 + f * my;
    let cy = (ay + by) * 0.5 - f * mx;
    let a0 = (ay - cy).atan2(ax - cx);
    let mut turn = (by - cy).atan2(bx - cx) - a0;
    if sweep && turn <= 1e-9 {
        turn += TAU;
    }
    if !sweep && turn >= -1e-9 {
        turn -= TAU;
    }
    let count = ((turn.abs() / (PI * 0.5)) - 1e-6).ceil().max(1.0) as usize;
    let t = turn / count as f64;
    let k = (4.0 / 3.0) * (t / 4.0).tan();
    let at = |a: f64, e: f64| -> String {
        let px = (cx + m * (a.cos() - e * a.sin())) * rx;
        let py = (cy + m * (a.sin() + e * a.cos())) * ry;
        format!("{} {}", fmt_num(px), fmt_num(py))
    };
    let mut out = String::new();
    for i in 0..count {
        let a = a0 + (i as f64) * t;
        let end = if i + 1 == count {
            format!("{} {}", fmt_js_plain_num(x1), fmt_js_plain_num(y1))
        } else {
            at(a + t, 0.0)
        };
        let _ = write!(out, "C{} {} {}", at(a, k), at(a + t, -k), end);
    }
    out
}

/// Direct port of `styles/line/ai.mjs::plain`.
fn plain_for_ai(d: &str) -> String {
    let bytes = d.as_bytes();
    let is_cmd = |b: u8| matches!(b, b'M' | b'L' | b'H' | b'V' | b'C' | b'A' | b'Z');
    let mut out = String::with_capacity(d.len());
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    let mut i = 0usize;
    while i < bytes.len() {
        if !is_cmd(bytes[i]) {
            let start = i;
            while i < bytes.len() && !is_cmd(bytes[i]) {
                i += 1;
            }
            out.push_str(&d[start..i]);
            continue;
        }
        let cmd = bytes[i];
        let cmd_start = i;
        i += 1;
        let rest_start = i;
        while i < bytes.len() && !is_cmd(bytes[i]) {
            i += 1;
        }
        let all = &d[cmd_start..i];
        let rest = &d[rest_start..i];
        let v = parse_ai_numbers(rest);
        let from = [x, y];
        match cmd {
            b'H' => {
                if let Some(&nx) = v.last() {
                    x = nx;
                }
                let _ = write!(out, "L{} {}", fmt_js_plain_num(x), fmt_js_plain_num(y));
            }
            b'V' => {
                if let Some(&ny) = v.last() {
                    y = ny;
                }
                let _ = write!(out, "L{} {}", fmt_js_plain_num(x), fmt_js_plain_num(y));
            }
            _ => {
                if v.len() >= 2 {
                    x = v[v.len() - 2];
                    y = v[v.len() - 1];
                }
                if cmd == b'A' && v.len() >= 7 && v[0] != v[1] {
                    out.push_str(&ai_ellipse_to_curves(from, &v));
                } else {
                    out.push_str(all);
                }
            }
        }
    }
    out
}

/// Direct port of `styles/line/ai.mjs` fill post-processing (lines 89–119).
pub(crate) fn apply_ai_fill(
    layers: Vec<RawLayer>,
    s: f64,
    style: Option<&ActiveStyle>,
    spec: &AiFillSpec,
) -> Vec<RawLayer> {
    let shell_names: Vec<Option<String>> = layers
        .iter()
        .filter(|m| m.k == "shell")
        .map(|m| m.n.clone())
        .collect();
    let is_on_shell = |l: &RawLayer| shell_names.iter().any(|mn| mn == &l.on);

    let open = open_notch(layers, s, style);
    let Some(badge) = open.last() else {
        return open;
    };
    let (Some([x, y]), Some(r)) = (badge.at, badge.cut_d.as_deref().and_then(parse_disc_radius))
    else {
        return open;
    };
    let ink = flatten(&badge.d);
    let clear = s + gap_of(s, style);
    let h = s * 0.5;
    let styled = style.is_some();
    let within = |reach: f64, p: [f64; 2]| (p[0] - x).hypot(p[1] - y) < reach;
    let near = |p: [f64; 2]| distance(p, &ink) < clear;

    let mut masked = false;
    let mut cut = Vec::with_capacity(open.len());
    for mut l in open {
        if l.n.as_deref() == Some("badge") {
            cut.push(l);
            continue;
        }
        if l.tf.is_some() {
            masked = true;
            cut.push(l);
            continue;
        }
        if l.k == "line" {
            let on_shell = is_on_shell(&l);
            if on_shell && l.ends.as_deref().or(spec.icon_ends.as_deref()) == Some("out") {
                cut.push(l);
                continue;
            }
            if on_shell
                && (spec.run_all
                    || l.n
                        .as_deref()
                        .is_some_and(|n| spec.run.iter().any(|rn| rn == n)))
            {
                if l.ends.is_none() {
                    l.ends = Some("keep".to_string());
                }
                cut.push(l);
                continue;
            }
            let trimmed = if on_shell {
                trim_each_for_ai(&l.d, &|p| within(r + h + s, p))
            } else {
                trim_each_for_ai(&l.d, &near)
            };
            let Some(d) = trimmed else {
                cut.push(l);
                continue;
            };
            let left = if on_shell {
                split_m_subpaths(&d)
                    .into_iter()
                    .filter(|q| length_of_path(q) > s)
                    .collect::<String>()
            } else {
                d
            };
            if !left.is_empty() {
                l.d = left;
                cut.push(l);
            }
            continue;
        }
        if l.k == "solid" && l.n.as_deref() != Some("scrap") {
            let on_shell = is_on_shell(&l);
            let hit = flatten(&l.d).into_iter().flatten().any(|p| {
                if on_shell {
                    within(r + 0.75 * s, p)
                } else {
                    near(p)
                }
            });
            if !hit {
                cut.push(l);
            }
            continue;
        }
        let pts: Vec<[f64; 2]> = flatten(&l.d).into_iter().flatten().collect();
        if l.on.as_deref().is_some_and(|v| !v.is_empty())
            || l.n.as_deref() == Some("scrap")
            || !pts.iter().any(|&p| within(r + h, p))
        {
            cut.push(l);
            continue;
        }
        if pts.iter().all(|&p| within(r + h, p)) {
            continue;
        }
        let whole = plain_for_ai(&l.d);
        let d = less_disc(&whole, x, y, r + h, true, styled);
        if d == whole {
            masked = true;
        }
        l.only = Some("fill".to_string());
        l.d = d;
        cut.push(l);
    }
    if !masked {
        for l in &mut cut {
            if l.n.as_deref() == Some("badge") {
                l.cut_d = None;
            }
        }
    }
    cut
}

fn miter_tips_of(layers: &[RawLayer], s: f64, style: Option<&ActiveStyle>) -> Vec<[f64; 2]> {
    let mut tips = Vec::new();
    if style.is_some_and(|st| st.join_miter) {
        let non_solid: Vec<RawLayer> = layers.iter().filter(|l| l.k != "solid").cloned().collect();
        ink_box_of(&non_solid, s, style, Some(&mut tips));
    }
    for t in &mut tips {
        t[0] = round3(t[0]);
        t[1] = round3(t[1]);
    }
    tips
}

/// Direct port of `kit.mjs::drawnCut`.
fn drawn_cut(
    layer_d: &str,
    cut: &RawCut,
    inked: Option<&str>,
    style: Option<&ActiveStyle>,
) -> PreparedCut {
    let cut_polys = flatten(&cut.d);
    let layer_polys = flatten(layer_d);
    let (Some(cut_seg), Some(layer_seg)) = (cut_polys.first(), layer_polys.first()) else {
        return PreparedCut {
            d: cut.d.clone(),
            w: cut.w,
            ends: None,
        };
    };
    if cut_seg.len() != 2 || layer_seg.is_empty() {
        return PreparedCut {
            d: cut.d.clone(),
            w: cut.w,
            ends: None,
        };
    }
    let a = cut_seg[0];
    let b = cut_seg[1];
    let p = layer_seg[0];
    let len = (b[0] - a[0]).hypot(b[1] - a[1]);
    if len <= 1e-12 {
        return PreparedCut {
            d: cut.d.clone(),
            w: cut.w,
            ends: None,
        };
    }
    let u = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
    let o = (a[1] - p[1]) * u[0] - (a[0] - p[0]) * u[1];
    let v = if o < 0.0 {
        [u[1], -u[0]]
    } else {
        [-u[1], u[0]]
    };
    let off = o.abs();
    if off < 1e-3 {
        return PreparedCut {
            d: cut.d.clone(),
            w: cut.w,
            ends: None,
        };
    }
    let w = off + cut.w * 0.5;
    let mv = w * 0.5 - off;
    let is_round = band_cap(style) == "round";
    let on = ((cut.w - w) * 0.5)
        * if is_round {
            std::f64::consts::SQRT_2 - 1.0
        } else {
            1.0
        };
    let at = |e: [f64; 2], k: f64, m: f64| -> String {
        format!(
            "{} {}",
            fmt_num(e[0] + v[0] * m + u[0] * k),
            fmt_num(e[1] + v[1] * m + u[1] * k)
        )
    };
    let drawn_d = format!("M{}L{}", at(a, -on, mv), at(b, on, mv));
    let drawn_w = round3(w);
    let ends = inked.and_then(|ink_str| {
        let ink_polys = flatten(ink_str);
        let ink = ink_polys.first()?;
        let (&first, &last) = (ink.first()?, ink.last()?);
        let r = cut.w * 0.5;
        let ends_d = format!(
            "M{}L{}M{}L{}",
            at(a, -r, 0.0),
            at(first, 0.0, off),
            at(last, 0.0, off),
            at(b, r, 0.0)
        );
        Some((ends_d, round3(cut.w)))
    });
    PreparedCut {
        d: drawn_d,
        w: drawn_w,
        ends,
    }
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
            l.d = scale_path_exact_with_precision(&l.d, f.k, f.dx, f.dy, l.exact_d);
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

struct SpaceGroup {
    ms: Vec<SpaceSample>,
    tips: Vec<SpaceSample>,
    box4: [f64; 4],
    host: Option<usize>,
}

struct SpaceParts {
    groups: Vec<SpaceGroup>,
    tops: Vec<usize>,
    marks: Vec<RawLayer>,
}

impl SpaceParts {
    /// Streams all close pairs of top-level groups to tighten the shared move scale `f`
    /// without materializing an `O(T^2)` `SpaceEdge` vector in memory.
    fn tighten_move_scale(&self, top_moves: &[[f64; 2]], f: &mut f64) {
        if self.tops.len() != top_moves.len() || !(*f > 0.0) {
            return;
        }
        let mut a_refs = Vec::<&SpaceSample>::new();
        let mut b_refs = Vec::<&SpaceSample>::new();
        for ti in 0..self.tops.len() {
            let p = top_moves[ti];
            let gi = &self.groups[self.tops[ti]];
            a_refs.clear();
            a_refs.extend(gi.ms.iter().chain(gi.tips.iter()));
            for tj in (ti + 1)..self.tops.len() {
                if !(*f > 0.0) {
                    return;
                }
                let q = top_moves[tj];
                let dvx = p[0] - q[0];
                let dvy = p[1] - q[1];
                if dvx.hypot(dvy) <= 1e-6 {
                    continue;
                }
                let gj = &self.groups[self.tops[tj]];
                if apart_by(gi.box4, gj.box4) >= SPACING_FAR {
                    continue;
                }
                b_refs.clear();
                b_refs.extend(gj.ms.iter().chain(gj.tips.iter()));
                let (g, contacts) = gap_between_samples(&a_refs, &b_refs);
                if g < SPACING_FAR + SPACING_EPS {
                    for c in &contacts {
                        let d = dvx * c.n[0] + dvy * c.n[1];
                        if d > 1e-6 {
                            *f = f.min(((c.g - SPACING_LEAST) / d).max(0.0));
                        }
                    }
                }
            }
        }
    }
}

fn apart_by(a: [f64; 4], b: [f64; 4]) -> f64 {
    (a[0] - b[2])
        .max(b[0] - a[2])
        .max(a[1] - b[3])
        .max(b[1] - a[3])
}

#[derive(Clone, Copy, PartialEq, PartialOrd)]
struct ContactTieKey {
    pass: u8,
    sp_idx: usize,
    poly_idx: usize,
    seg_idx: usize,
    j_ord: f64,
    sq_idx: usize,
    sq_seg_idx: usize,
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn record_sample_contact_against_seg(
    pt: [f64; 2],
    q0: [f64; 2],
    q1: [f64; 2],
    r_sum: f64,
    sign: f64,
    tie_key: ContactTieKey,
    g_min: &mut f64,
    seen: &mut [Option<(Contact, ContactTieKey)>; 8],
) {
    let [x0, y0] = q0;
    let ux = q1[0] - x0;
    let uy = q1[1] - y0;
    let l2 = ux * ux + uy * uy;
    let t = if l2 != 0.0 {
        (((pt[0] - x0) * ux + (pt[1] - y0) * uy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let vx = sign * (x0 + t * ux - pt[0]);
    let vy = sign * (y0 + t * uy - pt[1]);
    let d2 = vx * vx + vy * vy;
    let lim = *g_min + 0.5 + r_sum;
    if lim.is_finite() && (lim < 0.0 || d2 > lim * lim + 1e-11) {
        return;
    }
    let d = d2.sqrt();
    let w = d - r_sum;
    if w > *g_min + 0.5 {
        return;
    }
    let sector = (js_round(vy.atan2(vx) / (PI * 0.25)) as isize).rem_euclid(8) as usize;
    *g_min = (*g_min).min(w);
    if seen[sector]
        .as_ref()
        .is_none_or(|(prev, prev_key)| w < prev.g || (w == prev.g && tie_key < *prev_key))
    {
        seen[sector] = Some((
            Contact {
                g: w,
                n: if d > 1e-6 {
                    [vx / d, vy / d]
                } else {
                    [0.0, 0.0]
                },
            },
            tie_key,
        ));
    }
}

/// Evaluates all critical `0.5`-unit grid samples on long segment `pa -> pb` (`k_f > 64`)
/// against `q0 -> q1` in `O(1)` time while preserving exact forward tie-breaking order.
#[allow(clippy::too_many_arguments)]
fn eval_long_seg_half_unit_against_seg(
    pa: [f64; 2],
    pb: [f64; 2],
    k_f: f64,
    q0: [f64; 2],
    q1: [f64; 2],
    r_sum: f64,
    sign: f64,
    base_key: ContactTieKey,
    g_min: &mut f64,
    seen: &mut [Option<(Contact, ContactTieKey)>; 8],
) {
    if g_min.is_finite() && seg_to_seg_dist(pa, pb, q0, q1) - r_sum > *g_min + 0.5 {
        return;
    }
    let dpx = pb[0] - pa[0];
    let dpy = pb[1] - pa[1];
    let dp_len = dpx.hypot(dpy);
    if !(dp_len > 0.0) {
        record_sample_contact_against_seg(pa, q0, q1, r_sum, sign, base_key, g_min, seen);
        return;
    }
    let upx = dpx / dp_len;
    let upy = dpy / dp_len;

    let mut ts = [0.0_f64; 32];
    let mut tn = 2usize;
    ts[0] = 0.0;
    ts[1] = 1.0;
    let mut push_t = |t: f64| {
        if t.is_finite() && t > 0.0 && t < 1.0 && tn < ts.len() {
            ts[tn] = t;
            tn += 1;
        }
    };

    // Projections of `q0` and `q1` onto line `pa -> pb`.
    for q in [q0, q1] {
        push_t(((q[0] - pa[0]) * upx + (q[1] - pa[1]) * upy) / dp_len);
    }

    let dqx = q1[0] - q0[0];
    let dqy = q1[1] - q0[1];
    let dq_len = dqx.hypot(dqy);
    if dq_len > 0.0 {
        let uqx = dqx / dq_len;
        let uqy = dqy / dq_len;
        // Line-line intersection of `pa -> pb` and `q0 -> q1`.
        let cross = upx * uqy - upy * uqx;
        if cross != 0.0 {
            let rx = q0[0] - pa[0];
            let ry = q0[1] - pa[1];
            push_t((rx * uqy - ry * uqx) / (cross * dp_len));
        }
        // Perpendicular strip boundaries through `q0` and `q1` (clamped vs interior transitions).
        let dot = upx * uqx + upy * uqy;
        if dot.abs() > 1e-12 {
            for q in [q0, q1] {
                push_t(((q[0] - pa[0]) * uqx + (q[1] - pa[1]) * uqy) / (dot * dp_len));
            }
        }
    }

    // Octant-boundary lines (`22.5°`, `67.5°`, `112.5°`, `157.5°`) through `q0` and `q1`
    // where `js_round(atan2(vy, vx) / (PI/4))` transitions between sectors.
    const OCTANT_NORMALS: [[f64; 2]; 4] = [
        [-0.382_683_432_365_089_8, 0.923_879_532_511_286_7],
        [-0.923_879_532_511_286_7, 0.382_683_432_365_089_8],
        [-0.923_879_532_511_286_7, -0.382_683_432_365_089_8],
        [-0.382_683_432_365_089_8, -0.923_879_532_511_286_7],
    ];
    for q in [q0, q1] {
        for [nx, ny] in OCTANT_NORMALS {
            let den = upx * nx + upy * ny;
            if den.abs() > 1e-12 {
                let num = (q[0] - pa[0]) * nx + (q[1] - pa[1]) * ny;
                push_t(num / (den * dp_len));
            }
        }
    }

    let max_j = prev_grid_f64(k_f).max(0.0);
    ts[..tn].sort_by(|u, v| u.total_cmp(v));
    let mut prev_j = f64::NEG_INFINITY;
    for &t in &ts[..tn] {
        let jf = (t * k_f).clamp(0.0, max_j);
        let j0 = jf.floor().clamp(0.0, max_j);
        let j1 = jf.ceil().clamp(0.0, max_j);
        let cands = [
            prev_grid_f64(j0).clamp(0.0, max_j),
            j0,
            j1,
            next_grid_f64(j1).clamp(0.0, max_j),
        ];
        for j in cands {
            if j <= prev_j {
                continue;
            }
            prev_j = j;
            let f = j / k_f;
            let pt = [pa[0] + dpx * f, pa[1] + dpy * f];
            let key = ContactTieKey {
                j_ord: j,
                ..base_key
            };
            record_sample_contact_against_seg(pt, q0, q1, r_sum, sign, key, g_min, seen);
        }
    }
}

fn gap_between_samples(a: &[&SpaceSample], b: &[&SpaceSample]) -> (f64, Vec<Contact>) {
    let mut seen: [Option<(Contact, ContactTieKey)>; 8] = std::array::from_fn(|_| None);
    let mut g_min = f64::INFINITY;
    let mut sweep = |p_set: &[&SpaceSample], q_set: &[&SpaceSample], sign: f64, pass: u8| {
        let eval_pt_against_sq =
            |pt: [f64; 2],
             sp_r: f64,
             sq: &SpaceSample,
             base_key: ContactTieKey,
             g_min: &mut f64,
             seen: &mut [Option<(Contact, ContactTieKey)>; 8]| {
                if sq.polys.is_empty() {
                    return;
                }
                let r_sum = sp_r + sq.r;
                sq.accel
                    .visit_segs_near(pt, *g_min + 0.5 + r_sum, |q0, q1, sq_seg_idx| {
                        let key = ContactTieKey {
                            sq_seg_idx,
                            ..base_key
                        };
                        record_sample_contact_against_seg(
                            pt, q0, q1, r_sum, sign, key, g_min, seen,
                        );
                        *g_min + 0.5 + r_sum
                    });
            };

        for (sp_idx, sp) in p_set.iter().enumerate() {
            if sp.polys.is_empty() {
                for (pt_idx, &pt) in sp.pts.iter().enumerate() {
                    for (sq_idx, sq) in q_set.iter().enumerate() {
                        let key = ContactTieKey {
                            pass,
                            sp_idx,
                            poly_idx: 0,
                            seg_idx: pt_idx,
                            j_ord: 0.0,
                            sq_idx,
                            sq_seg_idx: 0,
                        };
                        eval_pt_against_sq(pt, sp.r, sq, key, &mut g_min, &mut seen);
                    }
                }
                continue;
            }
            for (poly_idx, p_poly) in sp.polys.iter().enumerate() {
                for (seg_idx, w) in p_poly.windows(2).enumerate() {
                    let pa = w[0];
                    let pb = w[1];
                    let len = (pb[0] - pa[0]).hypot(pb[1] - pa[1]);
                    let k_f = if len.is_finite() {
                        (len / 0.5).ceil().max(1.0)
                    } else {
                        1.0
                    };
                    if k_f <= 64.0 {
                        let k = k_f as usize;
                        for j in 0..k {
                            let f = j as f64 / k_f;
                            let pt = [pa[0] + (pb[0] - pa[0]) * f, pa[1] + (pb[1] - pa[1]) * f];
                            for (sq_idx, sq) in q_set.iter().enumerate() {
                                let key = ContactTieKey {
                                    pass,
                                    sp_idx,
                                    poly_idx,
                                    seg_idx,
                                    j_ord: j as f64,
                                    sq_idx,
                                    sq_seg_idx: 0,
                                };
                                eval_pt_against_sq(pt, sp.r, sq, key, &mut g_min, &mut seen);
                            }
                        }
                    } else {
                        let seg_box = [
                            pa[0].min(pb[0]),
                            pa[1].min(pb[1]),
                            pa[0].max(pb[0]),
                            pa[1].max(pb[1]),
                        ];
                        for (sq_idx, sq) in q_set.iter().enumerate() {
                            if sq.polys.is_empty() {
                                continue;
                            }
                            let r_sum = sp.r + sq.r;
                            if g_min.is_finite()
                                && sq
                                    .accel
                                    .bounds()
                                    .is_some_and(|sb| apart_by(seg_box, sb) - r_sum > g_min + 0.5)
                            {
                                continue;
                            }
                            let mut sq_seg_idx = 0usize;
                            for s_poly in &sq.polys {
                                for i in 1..s_poly.len() {
                                    let base_key = ContactTieKey {
                                        pass,
                                        sp_idx,
                                        poly_idx,
                                        seg_idx,
                                        j_ord: 0.0,
                                        sq_idx,
                                        sq_seg_idx,
                                    };
                                    eval_long_seg_half_unit_against_seg(
                                        pa,
                                        pb,
                                        k_f,
                                        s_poly[i - 1],
                                        s_poly[i],
                                        r_sum,
                                        sign,
                                        base_key,
                                        &mut g_min,
                                        &mut seen,
                                    );
                                    sq_seg_idx += 1;
                                }
                            }
                        }
                    }
                }
                if let Some(&last_pt) = p_poly.last() {
                    for (sq_idx, sq) in q_set.iter().enumerate() {
                        let key = ContactTieKey {
                            pass,
                            sp_idx,
                            poly_idx,
                            seg_idx: p_poly.len(),
                            j_ord: 0.0,
                            sq_idx,
                            sq_seg_idx: 0,
                        };
                        eval_pt_against_sq(last_pt, sp.r, sq, key, &mut g_min, &mut seen);
                    }
                }
            }
        }
    };
    sweep(a, b, 1.0, 0);
    sweep(b, a, -1.0, 1);
    let contacts = seen
        .into_iter()
        .flatten()
        .map(|(c, _)| c)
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
        let accel = AccelPolys::new(&polys);
        let r = if l.k == "solid" { 0.0 } else { h };
        let box4 = ink_box_of(std::slice::from_ref(l), s, None, None);

        let mut tip_pts = Vec::<[f64; 2]>::new();
        if l.k != "solid" {
            if style.is_some_and(|st| st.join_miter) {
                ink_box_of(std::slice::from_ref(l), s, style, Some(&mut tip_pts));
            }
            if style.is_some_and(|st| st.cap_flat) && l.k == "line" && !l.cap_butt {
                crate::svg_path::for_each_subpath_abs(&l.d, true, |sub_slice| {
                    let sub = sub_slice.abs.as_ref();
                    if ends_with_z(sub) {
                        return true;
                    }
                    let fp = flatten(sub);
                    if let Some(p0) = fp.first()
                        && p0.len() > 1
                        && let Some(away) = away_from_with_start_dec(
                            sub,
                            sub_slice.start_dec.as_ref().map(|(x, y)| (x, y)),
                        )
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
                    true
                });
            }
        }
        m_list.push((
            SpaceSample {
                polys,
                accel,
                pts: Vec::new(),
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
    let resolve_known_roots = |r: &[usize], len: usize| -> Option<Vec<usize>> {
        if r.len() != len {
            return None;
        }
        let mut out = Vec::with_capacity(len);
        for start in 0..len {
            let mut cur = start;
            let mut steps = 0usize;
            loop {
                let &next = r.get(cur)?;
                if next >= len {
                    return None;
                }
                if next == cur {
                    out.push(cur);
                    break;
                }
                steps += 1;
                if steps >= len {
                    return None;
                }
                cur = next;
            }
        }
        Some(out)
    };
    let root: Vec<usize> = if let Some(valid) = resolve_known_roots(known_roots, m_list.len()) {
        valid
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
        b[0] <= a[0] + 0.05 && b[1] <= a[1] + 0.05 && b[2] >= a[2] - 0.05 && b[3] >= a[3] - 0.05
    };
    for i in 0..groups.len() {
        let mut best_host: Option<(usize, f64)> = None;
        for j in 0..groups.len() {
            if i != j && is_inside_box(groups[i].box4, groups[j].box4) {
                let area = (groups[j].box4[2] - groups[j].box4[0])
                    * (groups[j].box4[3] - groups[j].box4[1]);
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

    let marks = all
        .into_iter()
        .filter(|l| l.part.as_deref() == Some("badge") && l.tf.is_none())
        .collect();

    Some(SpaceParts {
        groups,
        tops,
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
        let q = SpaceSample {
            accel: AccelPolys::new(&polys),
            polys,
            pts: Vec::new(),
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
        p_set.tighten_move_scale(&moves.tops, &mut f);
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

fn compute_spaced_shift_memo(
    recipe: &IconRecipe,
    s: f64,
    style: Option<&ActiveStyle>,
    memo: &mut PrepMemo,
) -> Option<Rc<SpacedShift>> {
    let near = style.map(|st| st.space.near).unwrap_or(0.0);
    if !(near > 0.0) {
        return None;
    }
    let key = s.to_bits();
    if let Some(hit) = memo.spaced_shift.get(&key) {
        return hit.clone();
    }
    let res = compute_spaced_shift(recipe, s, style).map(Rc::new);
    memo.spaced_shift.insert(key, res.clone());
    res
}

fn draw_spaced(
    recipe: &IconRecipe,
    s: f64,
    variant_is_fill: bool,
    draw_style: Option<&ActiveStyle>,
    space_style: Option<&ActiveStyle>,
    memo: &mut PrepMemo,
) -> Vec<RawLayer> {
    let raw = recipe.draw_raw(s, variant_is_fill, draw_style);
    if let Some(shift) = compute_spaced_shift_memo(recipe, s, space_style, memo) {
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
    style_tag: LayerStyleTag,
    space_style: Option<&ActiveStyle>,
    memo: &mut PrepMemo,
) -> Rc<Vec<RawLayer>> {
    let memo_key = (s.to_bits(), variant_is_fill, style_tag);
    if let Some(hit) = memo.layers_raw.get(&memo_key) {
        return Rc::clone(hit);
    }
    let mut layers = if style.and_then(|st| st.corner).is_some() {
        let raw = draw_spaced(recipe, s, variant_is_fill, style, space_style, memo);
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
                    && let Some(r) = raw
                        .iter()
                        .find(|x| x.k == l.k && x.n == l.n && x.part == l.part && x.role == l.role)
                    && r.d != l.d
                    && l.whole.is_none()
                {
                    l.whole = Some(r.d.clone());
                }
                l
            })
            .collect()
    } else {
        draw_spaced(recipe, s, variant_is_fill, style, space_style, memo)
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
        let out = Rc::new(layers);
        memo.layers_raw.insert(memo_key, Rc::clone(&out));
        return out;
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
            let had_arc = l.d.as_bytes().iter().any(|&b| b == b'A' || b == b'a');
            l.d = fit_ends(
                &l.d,
                &host.d,
                host.k == "solid",
                s / l.sc.unwrap_or(1.0),
                mode == "in",
            );
            if had_arc && !l.d.as_bytes().iter().any(|&b| b == b'A' || b == b'a') {
                l.exact_d = true;
            }
            if mode == "out" {
                l.through = true;
            }
        }
    }
    let out = Rc::new(layers);
    memo.layers_raw.insert(memo_key, Rc::clone(&out));
    out
}

// ---- kit.mjs::partFits & fitOf -----------------------------------------------------------------

fn centre_of_lone(
    recipe: &IconRecipe,
    s: f64,
    ix: &[usize],
    space_style: Option<&ActiveStyle>,
    memo: &mut PrepMemo,
) -> Option<[f64; 2]> {
    if ix.len() != 1 {
        return None;
    }
    let sq = ActiveStyle::squared_for_centre();
    let raw = layers_raw_with_space(
        recipe,
        s,
        false,
        Some(&sq),
        LayerStyleTag::SquaredCentre,
        space_style,
        memo,
    );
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
    memo: &mut PrepMemo,
) -> Vec<Option<[f64; 2]>> {
    let tag = if style.is_some() {
        LayerStyleTag::SquaredRefs
    } else {
        LayerStyleTag::SquaredCentre
    };
    let sq = ActiveStyle::squared_for_refs(style);
    layers_raw_with_space(recipe, s, false, Some(&sq), tag, space_style, memo)
        .iter()
        .map(|l| {
            if l.d.is_empty() {
                return None;
            }
            let b = ink_box_of(std::slice::from_ref(l), 0.0, None, None);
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
    memo: &mut PrepMemo,
) -> Option<Rc<HashMap<String, PartFitEntry>>> {
    let st = style.filter(|st| st.fit)?;
    let memo_key = s.to_bits();
    if let Some(hit) = memo.part_fits.get(&memo_key) {
        return hit.clone();
    }
    let a_layers =
        layers_raw_with_space(recipe, s, false, None, LayerStyleTag::None, Some(st), memo);
    let b_owned;
    let b_layers: &[RawLayer] = match drawn_opt {
        Some(d) => d,
        None => {
            b_owned = layers_raw_with_space(
                recipe,
                s,
                false,
                Some(st),
                LayerStyleTag::Active,
                Some(st),
                memo,
            );
            &b_owned
        }
    };
    let key_of =
        |l: &RawLayer, i: usize| -> String { l.n.clone().unwrap_or_else(|| format!("#{i}")) };
    if a_layers.len() != b_layers.len()
        || a_layers.len() < 2
        || a_layers
            .iter()
            .enumerate()
            .any(|(i, l)| key_of(l, i) != key_of(&b_layers[i], i))
    {
        memo.part_fits.insert(memo_key, None);
        return None;
    }

    let seen: Vec<bool> = a_layers
        .iter()
        .map(|l| !l.ghost && !l.d.is_empty())
        .collect();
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
    let pts_bounds: Vec<Option<[f64; 4]>> = pts_a
        .iter()
        .map(|pts| {
            if pts.is_empty() {
                return None;
            }
            let mut b = [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ];
            for &[x, y] in pts {
                b[0] = b[0].min(x);
                b[1] = b[1].min(y);
                b[2] = b[2].max(x);
                b[3] = b[3].max(y);
            }
            Some(b)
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
            let lim2 = lim * lim;
            let i_hits_j = pts_bounds[i]
                .zip(polys_a[j].bounds())
                .is_some_and(|(pb, qb)| bbox_dist_sq(pb, qb) < lim2)
                && pts_a[i].iter().any(|&p| polys_a[j].distance_lt(p, lim));
            let j_hits_i = !i_hits_j
                && pts_bounds[j]
                    .zip(polys_a[i].bounds())
                    .is_some_and(|(pb, qb)| bbox_dist_sq(pb, qb) < lim2)
                && pts_a[j].iter().any(|&p| polys_a[i].distance_lt(p, lim));
            if i_hits_j || j_hits_i {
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
        memo.part_fits.insert(memo_key, None);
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
        groups
            .iter()
            .map(|g| g.was[0])
            .fold(f64::INFINITY, f64::min),
        groups
            .iter()
            .map(|g| g.was[1])
            .fold(f64::INFINITY, f64::min),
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
    let ink_cache: RefCell<Vec<Option<Rc<Vec<InkPt>>>>> = RefCell::new(vec![None; groups.len()]);
    let ink_of_group = |gi: usize| -> Rc<Vec<InkPt>> {
        if let Some(hit) = &ink_cache.borrow()[gi] {
            return Rc::clone(hit);
        }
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
            let rc = Rc::new(line);
            ink_cache.borrow_mut()[gi] = Some(Rc::clone(&rc));
            return rc;
        }
        let sub_b: Vec<RawLayer> = g.ix.iter().map(|&i| b_layers[i].clone()).collect();
        let mut tips = Vec::new();
        ink_box_of(&sub_b, s, Some(st), Some(&mut tips));
        for tip in tips {
            let mut c = line[0].q;
            let mut best = f64::INFINITY;
            for pt in &line {
                let dx = pt.q[0] - tip[0];
                let dy = pt.q[1] - tip[1];
                let d2 = dx * dx + dy * dy;
                if d2 < best {
                    best = d2;
                    c = pt.q;
                }
            }
            line.push(InkPt {
                q: c,
                r: 0.0,
                off: [tip[0] - c[0], tip[1] - c[1]],
            });
        }
        let rc = Rc::new(line);
        ink_cache.borrow_mut()[gi] = Some(Rc::clone(&rc));
        rc
    };

    let mut own = HashMap::<usize, FitTransform>::new();
    for gi in 0..groups.len() {
        let g = &groups[gi];
        if !(g.now[2] > g.now[0]) && !(g.now[3] > g.now[1]) {
            continue;
        }
        let lone = centre_of_lone(recipe, s, &g.ix, Some(st), memo);
        let sub_a: Vec<RawLayer> = g.ix.iter().map(|&i| a_layers[i].clone()).collect();
        let sub_b: Vec<RawLayer> = g.ix.iter().map(|&i| b_layers[i].clone()).collect();
        let (Some(m0), Some(m_cur)) = (
            lone.or_else(|| ink_middle(&sub_a)),
            lone.or_else(|| ink_middle(&sub_b)),
        ) else {
            continue;
        };

        let hosts: Vec<usize> = (0..groups.len()).filter(|&oi| is_inside(gi, oi)).collect();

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
                    let ref_a = refs_of(recipe, s, None, Some(st), memo);
                    let ref_b = refs_of(recipe, s, Some(st), Some(st), memo);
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

            let host_layers: Vec<usize> = hosts
                .iter()
                .flat_map(|&oi| groups[oi].ix.iter().copied())
                .collect();
            let mut d0 = f64::INFINITY;
            for &i in &g.ix {
                let r_i = reach_of(&a_layers[i]);
                for &q in &pts_a[i] {
                    for &hi in &host_layers {
                        let r_h = reach_of(&a_layers[hi]);
                        let cap = d0 + r_i + r_h;
                        let dist = polys_a[hi].distance_capped(q, cap);
                        let v = dist - r_h - r_i;
                        if v < d0 {
                            d0 = v;
                        }
                    }
                }
            }
            let least = (d0 - (clear_of(s, None) - clear_of(s, Some(st))).max(0.0))
                .min(counter_of(s, Some(st)))
                - FIT_SLACK;

            let ink_pts = ink_of_group(gi);
            if ink_pts.is_empty() {
                continue;
            }
            let clear_at_least = |f: f64, [sx, sy]: [f64; 2], req: f64| -> bool {
                for pt in ink_pts.iter() {
                    let p = [f * pt.q[0] + sx + pt.off[0], f * pt.q[1] + sy + pt.off[1]];
                    for &hi in &host_layers {
                        let lim = req + pt.r + reach_of(&a_layers[hi]);
                        if polys_a[hi].distance_lt(p, lim) {
                            return false;
                        }
                    }
                }
                true
            };

            if !has_mass_b
                && (clear_at_least(1.0, [0.0, 0.0], least)
                    || clear_at_least(1.0, shift_at(1.0), least))
            {
                continue;
            }
            if !clear_at_least(1.0, shift_at(1.0), least) {
                let mut lo = 0.5_f64;
                let mut hi = 1.0_f64;
                for _ in 0..12 {
                    let f = (lo + hi) * 0.5;
                    if clear_at_least(f, shift_at(f), least) {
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
                if clear_at_least(1.0, snap, least) {
                    final_shift = snap;
                } else {
                    final_shift = [fx, fy];
                }
            }
        } else {
            if tops.len() < 2 || (0..4).all(|side| (g.now[side] - g.was[side]).abs() < 0.1) {
                continue;
            }
            let self_ink = ink_of_group(gi);
            let space_to = |oi: usize, f: f64, sh: [f64; 2]| -> f64 {
                let o = &groups[oi];
                let mut d = f64::INFINITY;
                for pt in self_ink.iter() {
                    let p_mov = [
                        f * pt.q[0] + sh[0] + pt.off[0],
                        f * pt.q[1] + sh[1] + pt.off[1],
                    ];
                    for &ti in &o.ix {
                        let r_t = reach_of(&b_layers[ti]);
                        let dist = polys_b[ti].distance_capped(p_mov, d + pt.r + r_t);
                        let v = dist - r_t - pt.r;
                        if v < d {
                            d = v;
                        }
                    }
                }
                let o_ink = ink_of_group(oi);
                for pt in o_ink.iter() {
                    let at_pt = [
                        (pt.q[0] + pt.off[0] - sh[0]) / f,
                        (pt.q[1] + pt.off[1] - sh[1]) / f,
                    ];
                    for &mi in &g.ix {
                        let r_m = reach_of(&b_layers[mi]);
                        let cap = if d.is_finite() {
                            (d + pt.r + r_m) / f
                        } else {
                            f64::INFINITY
                        };
                        let dist = polys_b[mi].distance_capped(at_pt, cap);
                        let v = f * dist - r_m - pt.r;
                        if v < d {
                            d = v;
                        }
                    }
                }
                d
            };
            let space_at_least = |oi: usize, f: f64, sh: [f64; 2], req: f64| -> bool {
                let o = &groups[oi];
                for pt in self_ink.iter() {
                    let p_mov = [
                        f * pt.q[0] + sh[0] + pt.off[0],
                        f * pt.q[1] + sh[1] + pt.off[1],
                    ];
                    for &ti in &o.ix {
                        let lim = req + pt.r + reach_of(&b_layers[ti]);
                        if polys_b[ti].distance_lt(p_mov, lim) {
                            return false;
                        }
                    }
                }
                let o_ink = ink_of_group(oi);
                for pt in o_ink.iter() {
                    let at_pt = [
                        (pt.q[0] + pt.off[0] - sh[0]) / f,
                        (pt.q[1] + pt.off[1] - sh[1]) / f,
                    ];
                    for &mi in &g.ix {
                        let lim = (req + pt.r + reach_of(&b_layers[mi])) / f;
                        if polys_b[mi].distance_lt(at_pt, lim) {
                            return false;
                        }
                    }
                }
                true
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
                    let r_i = reach_of(&a_layers[i]);
                    for &q in &pts_a[i] {
                        for &ni in &o.ix {
                            let r_n = reach_of(&a_layers[ni]);
                            let dist = polys_a[ni].distance_capped(q, d0 + r_i + r_n);
                            let v = dist - r_n - r_i;
                            if v < d0 {
                                d0 = v;
                            }
                        }
                    }
                }
                for &ni in &o.ix {
                    let r_n = reach_of(&a_layers[ni]);
                    for &q in &pts_a[ni] {
                        for &i in &g.ix {
                            let r_i = reach_of(&a_layers[i]);
                            let dist = polys_a[i].distance_capped(q, d0 + r_n + r_i);
                            let v = dist - r_i - r_n;
                            if v < d0 {
                                d0 = v;
                            }
                        }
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
            let bad: Vec<&NearInfo> = near_list.iter().filter(|v| v.had < v.least - 0.1).collect();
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
                    .all(|v| space_at_least(v.oi, f, sh, v.least.min(v.had) - FIT_SLACK))
                    && bad
                        .iter()
                        .all(|v| space_at_least(v.oi, f, sh, v.least - FIT_SLACK))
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
    let res = if out.is_empty() {
        None
    } else {
        Some(Rc::new(out))
    };
    memo.part_fits.insert(memo_key, res.clone());
    res
}

fn layers_of_unfitted_with_space(
    recipe: &IconRecipe,
    s: f64,
    variant_is_fill: bool,
    style: Option<&ActiveStyle>,
    space_style: Option<&ActiveStyle>,
    memo: &mut PrepMemo,
) -> Rc<Vec<RawLayer>> {
    let styled = style.is_some();
    let memo_key = (s.to_bits(), variant_is_fill, styled);
    if let Some(hit) = memo.layers_unfitted.get(&memo_key) {
        return Rc::clone(hit);
    }
    let style_tag = if styled {
        LayerStyleTag::Active
    } else {
        LayerStyleTag::None
    };
    let layers = layers_raw_with_space(
        recipe,
        s,
        variant_is_fill,
        style,
        style_tag,
        space_style,
        memo,
    );
    let parts = part_fits(
        recipe,
        s,
        if !variant_is_fill {
            Some(layers.as_slice())
        } else {
            None
        },
        style,
        memo,
    );
    let Some(parts_map) = parts else {
        memo.layers_unfitted.insert(memo_key, Rc::clone(&layers));
        return layers;
    };
    let has_near = style.is_some_and(|st| st.space.near > 0.0);
    let mapped: Vec<RawLayer> = layers
        .iter()
        .cloned()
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
        .collect();
    let out = Rc::new(mapped);
    memo.layers_unfitted.insert(memo_key, Rc::clone(&out));
    out
}

fn layers_of_unfitted(
    recipe: &IconRecipe,
    s: f64,
    variant_is_fill: bool,
    style: Option<&ActiveStyle>,
    memo: &mut PrepMemo,
) -> Rc<Vec<RawLayer>> {
    layers_of_unfitted_with_space(recipe, s, variant_is_fill, style, style, memo)
}

/// Direct port of `kit.mjs::fitOf` (on `icon = spaced(icon)` wrapped under `style`).
fn fit_of_whole(
    recipe: &IconRecipe,
    s: f64,
    style: Option<&ActiveStyle>,
    memo: &mut PrepMemo,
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
        &layers_of_unfitted_with_space(recipe, s, false, None, Some(st), memo),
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
    let l_base = layers_of_unfitted_with_space(recipe, s, false, Some(st), Some(st), memo);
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
    let is_past = |b: [f64; 4], want_ref: &[f64; 4]| (0..4).any(|i| is_out(b[i], i, want_ref));

    let fill_box_cache = RefCell::new(HashMap::<(u64, bool), Option<[f64; 4]>>::new());
    let fill_box = |q: f64, styled: bool, memo: &mut PrepMemo| -> Option<[f64; 4]> {
        let key = (q.to_bits(), styled);
        if let Some(hit) = fill_box_cache.borrow().get(&key) {
            return *hit;
        }
        let st_arg = if styled { Some(st) } else { None };
        let fl_rc = layers_of_unfitted_with_space(recipe, s / q, true, st_arg, Some(st), memo);
        let fl: Vec<RawLayer> = fl_rc.iter().filter(|l| l.on.is_none()).cloned().collect();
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

    let solve = |wide: bool,
                 own_cur: [f64; 4],
                 want_cur: [f64; 4],
                 memo: &mut PrepMemo|
     -> Option<FitTransform> {
        let f1_opt = if wide {
            fill_box(1.0, true, memo)
        } else {
            None
        };
        let got = match f1_opt {
            Some(fb) => join_box(line_box, fb),
            None => line_box,
        };
        if !(got[2] > got[0]) || !is_past(got, &want_cur) {
            return None;
        }
        let mid0 = centre_of_lone(recipe, s, &seen_ix(&l_base), Some(st), memo);

        struct NeedRes {
            ok: bool,
            d: [f64; 2],
            b: [f64; 4],
        }
        let need = |q: f64, memo: &mut PrepMemo| -> NeedRes {
            let lq = if (q - 1.0).abs() < 1e-12 {
                Rc::clone(&l_base)
            } else {
                layers_of_unfitted_with_space(recipe, s / q, false, Some(st), Some(st), memo)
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
                let Some(fb) = fill_box(q, true, memo) else {
                    return NeedRes {
                        ok: false,
                        d: [0.0, 0.0],
                        b,
                    };
                };
                b = join_box(b, fb);
            }
            if let Some(m0) = mid0 {
                let m = centre_of_lone(recipe, s / q, &seen_ix(&lq), Some(st), memo);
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
        let mut at = need(1.0, memo);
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
                    let r1 = need(q1, memo);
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
                            let r2 = need(q2, memo);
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
                            let r0 = need(q0, memo);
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
                at = need(lo, memo);
                while !at.ok && lo < 0.95 {
                    lo += 0.05;
                    at = need(lo, memo);
                }
                if !at.ok {
                    return None;
                }
            }
            for _ in 0..passes {
                let q = tried((lo + hi) * 0.5);
                let r = need(q, memo);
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

    let mut fit = solve(false, own, want, memo);
    let fk = fit.map_or(1.0, |f| f.k);
    if let Some(f_cur) = fill_box(fk, true, memo) {
        let under = |b: [f64; 4], ft: Option<FitTransform>| -> [f64; 4] {
            let k = ft.map_or(1.0, |x| x.k);
            let dx = ft.map_or(0.0, |x| x.dx);
            let dy = ft.map_or(0.0, |x| x.dy);
            [b[0] * k + dx, b[1] * k + dy, b[2] * k + dx, b[3] * k + dy]
        };
        if is_past(under(f_cur, fit), &want) {
            if let Some(f0) = fill_box(1.0, false, memo) {
                own = join_box(own, f0);
                want = [
                    own[0].min(1.0),
                    own[1].min(1.0),
                    own[2].max(23.0),
                    own[3].max(23.0),
                ];
            }
            if is_past(under(f_cur, fit), &want)
                && let Some(wide_fit) = solve(true, own, want, memo)
            {
                fit = Some(wide_fit);
            }
        }
    }
    fit
}

// ---- kit.mjs::freeEnds, coverCorners, holdEnds, flatEnds, cutPoints, levelClips ---------------

#[derive(Clone, Copy, Debug)]
pub(crate) enum EndState {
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
            // Preserve 1-to-1 indexing with `split_subpaths_abs(&l.d)` (splitting
            // on both `M` and embedded relative `m`) even when an earlier subpath
            // flattens empty (e.g. a coincident arc or bare `M`/`m`), so
            // `free_override`, `level_ends_of_layer`, `hold_subs`, and
            // `flat_ends_with_scale` never shift subsequent subpath states.
            let mut subs = Vec::new();
            crate::svg_path::for_each_subpath_abs(&l.d, false, |sub| {
                let pts = flatten(&sub.abs).into_iter().next().unwrap_or_default();
                subs.push(SubPoly {
                    pts,
                    oval: has_oval_arc(&sub.abs),
                });
                true
            });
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
                    if !sp.pts.is_empty() && inside(p, std::slice::from_ref(&sp.pts)) {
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
                let raw_polys: Vec<Vec<[f64; 2]>> = osubs
                    .iter()
                    .filter(|s| !s.pts.is_empty())
                    .map(|s| s.pts.clone())
                    .collect();
                ((m.occ || m.k == "solid") && inside(p, &raw_polys))
                    || distance(p, &raw_polys)
                        < (if m.k == "solid" { 0.0 } else { h }) + gap - h * 0.5
            })
        };

        let eval_end = |sub_i: usize, sp: &SubPoly, last: bool| -> EndState {
            if sp.pts.is_empty() {
                return EndState::Joined;
            }
            let p = if last {
                *sp.pts.last().unwrap()
            } else {
                sp.pts[0]
            };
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
            let Some(bv) = at_end
                .filter(|_| !closed_q)
                .and_then(|e| away_poly(&q.pts, e))
            else {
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
                if sp.pts.is_empty() {
                    continue;
                }
                for last in [false, true] {
                    let p = if last {
                        *sp.pts.last().unwrap()
                    } else {
                        sp.pts[0]
                    };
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
                let ds =
                    (p_dedup[j][0] - p_dedup[j - 1][0]).hypot(p_dedup[j][1] - p_dedup[j - 1][1]);
                (d1 + d2 - ds).abs() < 1e-6
            });
            if let Some(k) = seg_k {
                let sx = p_dedup[k][0] - p_dedup[k - 1][0];
                let sy = p_dedup[k][1] - p_dedup[k - 1][1];
                if (sx * a[0] + sy * a[1]).abs() > 0.7 * sx.hypot(sy) {
                    return false;
                }
            }
            turns
                .into_iter()
                .all(|v| (v[0] - c[0]).hypot(v[1] - c[1]) > r)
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
                        let raw_polys: Vec<Vec<[f64; 2]>> = osubs
                            .iter()
                            .filter(|s| !s.pts.is_empty())
                            .map(|s| s.pts.clone())
                            .collect();
                        if inside(q, &raw_polys) {
                            return true;
                        }
                    }
                    if m.k != "solid" {
                        let mr = h / m.sc.unwrap_or(1.0);
                        for (j, o) in osubs.iter().enumerate() {
                            if o.pts.is_empty() {
                                continue;
                            }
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
        let mut si = 0usize;
        crate::svg_path::for_each_subpath_abs(&l.d, true, |sub| {
            let cur_si = si;
            si += 1;
            let fp = flatten(&sub.abs);
            let Some(p0) = fp.into_iter().next() else {
                return true;
            };
            if p0.is_empty() {
                return true;
            }
            let is_open = l.k == "line" && !ends_with_z(&sub.abs) && !l.cap_butt;
            let away = if is_open && p0.len() > 1 {
                away_from_with_start_dec(&sub.abs, sub.start_dec.as_ref().map(|(x, y)| (x, y)))
            } else {
                None
            };
            let ends = away.map(|_| [p0[0], *p0.last().unwrap()]);
            let accel = AccelPolys::new(std::slice::from_ref(&p0));
            hold_subs.push(HoldSub {
                li,
                si: cur_si,
                sub_str: sub.abs.into_owned(),
                accel,
                r: if l.k == "solid" { 0.0 } else { h },
                away,
                ends,
                tips: None,
            });
            true
        });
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

/// Direct port of `kit.mjs::dropEmpty`, preserving non-zero positioning segments
/// whenever the subpath contains arcs, sub-milli precision, or degraded arcs,
/// and preserving positioning lines after non-zero-radius arcs when the layer
/// participates in `gx`/`gy` animation scaling.
fn drop_empty(d: &str, preserve_nonzero: bool, has_geo_scale: bool) -> String {
    if d.is_empty() || !d.bytes().any(|b| matches!(b, b'L' | b'H' | b'V')) {
        return d.to_string();
    }
    let mut out = String::with_capacity(d.len());
    crate::svg_path::for_each_subpath_abs(d, false, |sub_slice| {
        let sub = sub_slice.raw;
        if sub_slice.is_rel_m
            || sub_slice.is_implicit_after_z
            || !sub.starts_with('M')
            || !sub.bytes().any(|b| matches!(b, b'L' | b'H' | b'V'))
            || sub
                .bytes()
                .any(|b| b.is_ascii_lowercase() && b != b'z' && b != b'e')
            || crate::svg_path::has_interior_z(sub)
        {
            out.push_str(sub);
            return true;
        }
        let strict_zero =
            preserve_nonzero || sub.as_bytes().contains(&b'A') || path_has_sub_milli_precision(sub);
        let mut cmds = Vec::<&str>::new();
        let bytes = sub.as_bytes();
        let mut start = 0usize;
        for i in 1..bytes.len() {
            if (bytes[i].is_ascii_uppercase() && bytes[i] != b'E') || bytes[i] == b'z' {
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
        let mut nom_x = f64::NAN;
        let mut nom_y = f64::NAN;
        let mut sx = f64::NAN;
        let mut sy = f64::NAN;
        let mut dec_x = crate::svg_path::AxisCoord::default();
        let mut dec_y = crate::svg_path::AxisCoord::default();
        let mut dec_valid = false;
        let mut gone = false;
        for (idx, &c_str) in cmds.iter().enumerate() {
            let k = c_str.as_bytes()[0];
            if k == b'A' {
                keep.push(c_str);
                let (end, nom_end) =
                    crate::svg_path::advance_arc_cmd_cursor(x, y, c_str, has_geo_scale);
                x = end[0];
                y = end[1];
                nom_x = nom_end[0];
                nom_y = nom_end[1];
                let toks = parse_number_tokens(c_str);
                if end[0].is_finite()
                    && end[1].is_finite()
                    && toks.len() >= 7
                    && toks.len().is_multiple_of(7)
                {
                    let lx = toks[toks.len() - 2];
                    let ly = toks[toks.len() - 1];
                    dec_x.set_abs(lx.0, lx.1);
                    dec_y.set_abs(ly.0, ly.1);
                } else {
                    dec_valid = false;
                }
                continue;
            }
            let toks = parse_number_tokens(c_str);
            let nums: Vec<f64> = toks.iter().map(|&(_, v)| v).collect();
            let (to, to_nom) = match k {
                b'M' if nums.len() >= 2 && nums.len().is_multiple_of(2) => {
                    sx = nums[0];
                    sy = nums[1];
                    let pt = [nums[nums.len() - 2], nums[nums.len() - 1]];
                    (pt, pt)
                }
                b'H' if !nums.is_empty() => {
                    let nx = *nums.last().unwrap();
                    ([nx, y], [nx, nom_y])
                }
                b'V' if !nums.is_empty() => {
                    let ny = *nums.last().unwrap();
                    ([x, ny], [nom_x, ny])
                }
                b'Z' | b'z' => {
                    if nums.is_empty() {
                        ([sx, sy], [sx, sy])
                    } else {
                        ([f64::NAN, f64::NAN], [f64::NAN, f64::NAN])
                    }
                }
                b'L' | b'T' if nums.len() >= 2 && nums.len().is_multiple_of(2) => {
                    let pt = [nums[nums.len() - 2], nums[nums.len() - 1]];
                    (pt, pt)
                }
                b'Q' | b'S' if nums.len() >= 4 && nums.len().is_multiple_of(4) => {
                    let pt = [nums[nums.len() - 2], nums[nums.len() - 1]];
                    (pt, pt)
                }
                b'C' if nums.len() >= 6 && nums.len().is_multiple_of(6) => {
                    let pt = [nums[nums.len() - 2], nums[nums.len() - 1]];
                    (pt, pt)
                }
                _ => ([f64::NAN, f64::NAN], [f64::NAN, f64::NAN]),
            };
            let is_single_line = match k {
                b'L' => nums.len() == 2,
                b'H' | b'V' => nums.len() == 1,
                _ => false,
            };
            let coords_finite = x.is_finite()
                && y.is_finite()
                && nom_x.is_finite()
                && nom_y.is_finite()
                && to[0].is_finite()
                && to[1].is_finite()
                && to_nom[0].is_finite()
                && to_nom[1].is_finite();
            let dec_unchanged = if !dec_valid {
                false
            } else {
                match k {
                    b'H' if toks.len() == 1 => {
                        dec_x.exact_dec_eq(toks[0].0, toks[0].1) == Some(true)
                    }
                    b'V' if toks.len() == 1 => {
                        dec_y.exact_dec_eq(toks[0].0, toks[0].1) == Some(true)
                    }
                    b'L' if toks.len() == 2 => {
                        dec_x.exact_dec_eq(toks[0].0, toks[0].1) == Some(true)
                            && dec_y.exact_dec_eq(toks[1].0, toks[1].1) == Some(true)
                    }
                    _ => false,
                }
            };
            let is_empty_line = if !coords_finite || !dec_unchanged {
                false
            } else if strict_zero {
                to[0].to_bits() == x.to_bits()
                    && to[1].to_bits() == y.to_bits()
                    && to_nom[0].to_bits() == nom_x.to_bits()
                    && to_nom[1].to_bits() == nom_y.to_bits()
            } else {
                (to[0] - x).abs() < 1e-6
                    && (to[1] - y).abs() < 1e-6
                    && (to_nom[0] - nom_x).abs() < 1e-6
                    && (to_nom[1] - nom_y).abs() < 1e-6
            };
            let next_is_shorthand = cmds
                .get(idx + 1)
                .is_some_and(|next| matches!(next.as_bytes()[0], b'S' | b'T'));
            if is_single_line && is_empty_line && !next_is_shorthand {
                gone = true;
                continue;
            }
            keep.push(c_str);
            x = to[0];
            y = to[1];
            nom_x = to_nom[0];
            nom_y = to_nom[1];
            match k {
                b'M' if toks.len() >= 2 && toks.len().is_multiple_of(2) => {
                    dec_x.move_abs(toks[0].0, toks[0].1);
                    dec_y.move_abs(toks[1].0, toks[1].1);
                    if toks.len() > 2 {
                        let lx = toks[toks.len() - 2];
                        let ly = toks[toks.len() - 1];
                        dec_x.set_abs(lx.0, lx.1);
                        dec_y.set_abs(ly.0, ly.1);
                    }
                    dec_valid = true;
                }
                b'H' if !toks.is_empty() => {
                    let lx = *toks.last().unwrap();
                    dec_x.set_abs(lx.0, lx.1);
                }
                b'V' if !toks.is_empty() => {
                    let ly = *toks.last().unwrap();
                    dec_y.set_abs(ly.0, ly.1);
                }
                b'Z' | b'z' if toks.is_empty() => {
                    dec_x.close_subpath();
                    dec_y.close_subpath();
                }
                b'L' | b'T' if toks.len() >= 2 && toks.len().is_multiple_of(2) => {
                    let lx = toks[toks.len() - 2];
                    let ly = toks[toks.len() - 1];
                    dec_x.set_abs(lx.0, lx.1);
                    dec_y.set_abs(ly.0, ly.1);
                }
                b'Q' | b'S' if toks.len() >= 4 && toks.len().is_multiple_of(4) => {
                    let lx = toks[toks.len() - 2];
                    let ly = toks[toks.len() - 1];
                    dec_x.set_abs(lx.0, lx.1);
                    dec_y.set_abs(ly.0, ly.1);
                }
                b'C' if toks.len() >= 6 && toks.len().is_multiple_of(6) => {
                    let lx = toks[toks.len() - 2];
                    let ly = toks[toks.len() - 1];
                    dec_x.set_abs(lx.0, lx.1);
                    dec_y.set_abs(ly.0, ly.1);
                }
                _ => {
                    dec_valid = false;
                }
            }
        }
        if gone
            && keep
                .iter()
                .any(|c| !matches!(c.as_bytes()[0], b'M' | b'Z' | b'z'))
        {
            for s in keep {
                out.push_str(s);
            }
        } else {
            out.push_str(sub);
        }
        true
    });
    out
}

fn parse_number_tokens(s: &str) -> Vec<(&str, f64)> {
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
            let tok = &s[start..i];
            if let Ok(v) = tok.parse::<f64>() {
                out.push((tok, v));
                continue;
            }
        }
        i += 1;
    }
    out
}

fn sub_has_lossy_token(sub: &str, emit_exact: bool) -> bool {
    let mut formatted = String::with_capacity(32);
    for (tok, v) in parse_number_tokens(sub) {
        if !v.is_finite() {
            return true;
        }
        formatted.clear();
        if emit_exact {
            push_exact_num(&mut formatted, v);
        } else {
            push_num(&mut formatted, v);
        }
        if tok != formatted {
            let mut ac = crate::svg_path::AxisCoord::default();
            ac.move_abs(tok, v);
            let f_val = formatted.parse::<f64>().unwrap_or(f64::NAN);
            if ac.exact_dec_eq(&formatted, f_val) != Some(true) {
                return true;
            }
        }
    }
    false
}

/// Direct port of `kit.mjs::cutPoints`.
fn cut_points(d: &str, point_deg: f64, preserve_exact: bool, has_geo_scale: bool) -> String {
    if d.is_empty() || !(point_deg > 0.0) {
        return d.to_string();
    }
    let cos_lim = ((point_deg * PI) / 180.0).cos();
    let cusp_lim = ((CUSP_DEG * PI) / 180.0).cos();
    let mut result = String::with_capacity(d.len() + 32);

    crate::svg_path::for_each_subpath_abs(d, false, |sub_slice| {
        let sub = sub_slice.raw;
        if sub_slice.is_rel_m
            || sub_slice.is_implicit_after_z
            || !sub.starts_with('M')
            || sub
                .bytes()
                .any(|b| b.is_ascii_lowercase() && b != b'z' && b != b'e')
        {
            result.push_str(sub);
            return true;
        }
        let sub_has_sub_milli = path_has_sub_milli_precision(sub);
        let emit_exact = preserve_exact || sub_has_sub_milli;
        if sub_has_lossy_token(sub, emit_exact) {
            result.push_str(sub);
            return true;
        }
        let sub_preserve_short_l =
            preserve_exact || sub.as_bytes().contains(&b'A') || sub_has_sub_milli;
        let cmds = parse_path(sub);
        if cmds.is_empty()
            || cmds[..cmds.len().saturating_sub(1)]
                .iter()
                .any(|c| c.c == b'Z')
        {
            result.push_str(sub);
            return true;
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
        let mut preserve_zero_l = false;
        for cmd in &cmds[1..] {
            if cmd.c == b'A' {
                let a = cmd.args();
                match crate::svg_path::kurbo_arc_step(
                    at[0],
                    at[1],
                    a[0],
                    a[1],
                    a[2],
                    a[3] != 0.0,
                    a[4] != 0.0,
                    a[5],
                    a[6],
                ) {
                    crate::svg_path::KurboArcStep::KeepAdvance(end)
                        if (end[0] - a[5]).abs() <= 1e-9 && (end[1] - a[6]).abs() <= 1e-9 => {}
                    _ => {
                        bail = true;
                        break;
                    }
                }
            }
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
                preserve_zero_l =
                    has_geo_scale && cmd.c == b'A' && cmd.a[0] != 0.0 && cmd.a[1] != 0.0;
            } else if cmd.c != b'Z' && (cmd.c != b'L' || preserve_zero_l || sub_preserve_short_l) {
                bail = true;
                break;
            }
            at = to;
        }
        if bail || segs.is_empty() {
            result.push_str(sub);
            return true;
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
            return true;
        }
        let emit_coord = |out: &mut String, v: f64| {
            if emit_exact {
                push_exact_num(out, v);
            } else {
                push_num(out, v);
            }
        };
        result.push('M');
        emit_coord(&mut result, cmds[0].a[0]);
        result.push(' ');
        emit_coord(&mut result, cmds[0].a[1]);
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
                    emit_coord(&mut result, val);
                }
            }
            if let Some(vv) = v
                && !last
            {
                result.push('L');
                emit_coord(&mut result, p.to[0] + vv[0]);
                result.push(' ');
                emit_coord(&mut result, p.to[1] + vv[1]);
            }
        }
        if shut {
            result.push('Z');
        }
        true
    });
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
    flat_ends_with_scale(d, free, reach, more, box_opt, None)
}

fn flat_end_ext(
    f: EndState,
    p: [f64; 2],
    u: [f64; 2],
    reach: f64,
    more: f64,
    box_opt: Option<[f64; 4]>,
) -> f64 {
    let part = || -> f64 {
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
    let fits_box = |f_val: f64| -> bool {
        let Some(b) = box_opt else {
            return true;
        };
        [-1.0, 1.0].into_iter().all(|k| {
            let cx = p[0] + u[0] * reach * f_val - k * u[1] * reach;
            let cy = p[1] + u[1] * reach * f_val + k * u[0] * reach;
            cx >= b[0] - 0.05 && cy >= b[1] - 0.05 && cx <= b[2] + 0.05 && cy <= b[3] + 0.05
        })
    };
    match f {
        EndState::Level => {
            let min_u = u[0].abs().min(u[1].abs());
            let max_u = u[0].abs().max(u[1].abs()).max(1e-12);
            ((reach + more) * (1.0 + min_u)) / max_u + 0.05
        }
        EndState::Corner(f_val) => {
            if fits_box(f_val) {
                (reach + more) * f_val
            } else {
                more
            }
        }
        EndState::Free => reach * part() + more,
        EndState::Hold(k_val) => reach * part().min(k_val) + more,
        EndState::Joined => more * 0.5,
    }
}

/// Computes per-subpath Flat endcap coordinates for scaled emission, sharing
/// `FlatRelState` across subpaths so `scale_path_with_arcs_and_caps` can
/// inject caps directly on unmutated `d0`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn flat_end_caps_for_scale(
    d: &str,
    free: &[[EndState; 2]],
    reach: f64,
    more: f64,
    box_opt: Option<[f64; 4]>,
    scale: (f64, f64, [f64; 2]),
) -> Vec<crate::svg_path::SubpathCapPlan> {
    if d.is_empty() {
        return Vec::new();
    }
    let round_pt = |x: f64, y: f64| -> [f64; 2] {
        [
            crate::svg_path::round_svg_num(x),
            crate::svg_path::round_svg_num(y),
        ]
    };
    let fmt_cap_pt = |p: [f64; 2], dir: [f64; 2], e: f64| -> Option<[f64; 2]> {
        if e <= 0.0 || e.is_nan() {
            return None;
        }
        Some(round_pt(p[0] + dir[0] * e, p[1] + dir[1] * e))
    };

    let mut rel_state = crate::svg_path::FlatRelState::new(Some(scale));
    let mut plans = Vec::new();
    let mut i = 0usize;

    crate::svg_path::for_each_subpath_abs(d, true, |sub| {
        let cur_i = i;
        i += 1;
        if ends_with_z(&sub.abs) {
            if let Some(st) = rel_state.as_mut() {
                st.advance_only(sub.raw);
            }
            plans.push(crate::svg_path::SubpathCapPlan::default());
            return true;
        }
        let fp = flatten(&sub.abs);
        let Some(pts) = fp.first() else {
            if let Some(st) = rel_state.as_mut() {
                st.advance_only(sub.raw);
            }
            plans.push(crate::svg_path::SubpathCapPlan::default());
            return true;
        };
        if pts.is_empty() || pts.iter().any(|q| !q[0].is_finite() || !q[1].is_finite()) {
            if let Some(st) = rel_state.as_mut() {
                st.advance_only(sub.raw);
            }
            plans.push(crate::svg_path::SubpathCapPlan::default());
            return true;
        }
        let a = pts[0];
        let b = *pts.last().unwrap();
        let Some([u, v]) =
            away_from_with_start_dec(&sub.abs, sub.start_dec.as_ref().map(|(x, y)| (x, y)))
        else {
            let e = reach + more;
            let is_dot = is_dot_subpath_with_start_dec(
                &sub.abs,
                sub.start_dec.as_ref().map(|(x, y)| (x, y)),
                pts,
            );
            let dot_ok = rel_state
                .as_mut()
                .is_some_and(|st| st.eval_dot_subpath(sub.raw));
            if e > 0.0 && is_dot && dot_ok {
                plans.push(crate::svg_path::SubpathCapPlan {
                    start_cap: None,
                    end_cap: None,
                    dot_span: Some((round_pt(a[0] - e, a[1]), round_pt(a[0] + e, a[1]))),
                });
            } else {
                plans.push(crate::svg_path::SubpathCapPlan::default());
            }
            return true;
        };
        let [f0, f1] = free
            .get(cur_i)
            .copied()
            .unwrap_or([EndState::Free, EndState::Free]);
        let e0_raw = flat_end_ext(f0, a, u, reach, more, box_opt);
        let e1_raw = flat_end_ext(f1, b, v, reach, more, box_opt);
        let cap0 = fmt_cap_pt(a, u, e0_raw);
        let cap1 = fmt_cap_pt(b, v, e1_raw);
        let [start_ok, end_ok] = match rel_state.as_mut() {
            Some(st) => st.eval_subpath(sub.raw, u, v, cap0, cap1),
            None => [false, false],
        };
        plans.push(crate::svg_path::SubpathCapPlan {
            start_cap: start_ok.then_some(cap0).flatten(),
            end_cap: end_ok.then_some(cap1).flatten(),
            dot_span: None,
        });
        true
    });
    plans
}

/// Evaluates Flat free-endcap extensions with optional active geometric scale
/// `(gx, gy, [ox, oy])` so arcs whose consumer classification flips across
/// animation frames (e.g. zero-segment <-> degraded line) recompute endpoint
/// reliability for that frame while preserving the exact pre-bend extension geometry.
pub(crate) fn flat_ends_with_scale(
    d: &str,
    free: &[[EndState; 2]],
    reach: f64,
    more: f64,
    box_opt: Option<[f64; 4]>,
    scale: Option<(f64, f64, [f64; 2])>,
) -> String {
    if d.is_empty() {
        return String::new();
    }
    let ext = |f: EndState, p: [f64; 2], u: [f64; 2]| flat_end_ext(f, p, u, reach, more, box_opt);

    let mut rel_state = crate::svg_path::FlatRelState::new(scale);
    let mut prev_added_end_cap = false;

    let mut out = String::with_capacity(d.len() + 32);
    let mut i = 0usize;
    crate::svg_path::for_each_subpath_abs(d, true, |sub| {
        let cur_i = i;
        i += 1;
        let pre_m_pos = if sub.is_rel_m || sub.is_implicit_after_z {
            rel_state
                .as_ref()
                .map(crate::svg_path::FlatRelState::eff_raw_pos)
        } else {
            None
        };
        let abs_for_emit = || -> std::borrow::Cow<'_, str> {
            if let Some(pos) = pre_m_pos {
                if sub.is_rel_m
                    && let Some(mat) = crate::svg_path::materialize_rel_m_at(sub.raw, pos)
                {
                    return std::borrow::Cow::Owned(mat);
                }
                if sub.is_implicit_after_z && pos[0].is_finite() && pos[1].is_finite() {
                    let mut mat = String::with_capacity(sub.raw.len() + 24);
                    mat.push('M');
                    crate::svg_path::push_exact_num(&mut mat, pos[0]);
                    mat.push(' ');
                    crate::svg_path::push_exact_num(&mut mat, pos[1]);
                    mat.push_str(sub.raw);
                    return std::borrow::Cow::Owned(mat);
                }
            }
            std::borrow::Cow::Borrowed(sub.abs.as_ref())
        };
        let emit_piece = |prev_cap: bool| -> std::borrow::Cow<'_, str> {
            if prev_cap && sub.is_rel_m {
                abs_for_emit()
            } else {
                std::borrow::Cow::Borrowed(sub.raw)
            }
        };
        if ends_with_z(&sub.abs) {
            if let Some(st) = rel_state.as_mut() {
                st.advance_only(sub.raw);
            }
            out.push_str(&emit_piece(prev_added_end_cap));
            prev_added_end_cap = false;
            return true;
        }
        let fp = flatten(&sub.abs);
        let Some(pts) = fp.first() else {
            if let Some(st) = rel_state.as_mut() {
                st.advance_only(sub.raw);
            }
            out.push_str(&emit_piece(prev_added_end_cap));
            prev_added_end_cap = false;
            return true;
        };
        if pts.is_empty() || pts.iter().any(|q| !q[0].is_finite() || !q[1].is_finite()) {
            if let Some(st) = rel_state.as_mut() {
                st.advance_only(sub.raw);
            }
            out.push_str(&emit_piece(prev_added_end_cap));
            prev_added_end_cap = false;
            return true;
        }
        let a = pts[0];
        let b = *pts.last().unwrap();
        let Some([u, v]) =
            away_from_with_start_dec(&sub.abs, sub.start_dec.as_ref().map(|(x, y)| (x, y)))
        else {
            let e = reach + more;
            let is_dot = is_dot_subpath_with_start_dec(
                &sub.abs,
                sub.start_dec.as_ref().map(|(x, y)| (x, y)),
                pts,
            );
            let dot_ok = rel_state
                .as_mut()
                .is_some_and(|st| st.eval_dot_subpath(sub.raw));
            if e > 0.0 && is_dot && dot_ok {
                out.push('M');
                push_pt(&mut out, a[0] - e, a[1]);
                out.push('L');
                push_pt(&mut out, a[0] + e, a[1]);
                prev_added_end_cap = true;
            } else {
                out.push_str(&emit_piece(prev_added_end_cap));
                prev_added_end_cap = false;
            }
            return true;
        };
        let [f0, f1] = free
            .get(cur_i)
            .copied()
            .unwrap_or([EndState::Free, EndState::Free]);
        let e0_raw = ext(f0, a, u);
        let e1_raw = ext(f1, b, v);
        let fmt_cap = |p: [f64; 2], dir: [f64; 2], e: f64| -> Option<(String, [f64; 2])> {
            if e <= 0.0 || e.is_nan() {
                return None;
            }
            let rx = crate::svg_path::round_svg_num(p[0] + dir[0] * e);
            let ry = crate::svg_path::round_svg_num(p[1] + dir[1] * e);
            let mut sx = String::with_capacity(24);
            crate::svg_path::push_num(&mut sx, rx);
            sx.push(' ');
            crate::svg_path::push_num(&mut sx, ry);
            Some((sx, [rx, ry]))
        };
        let cap0 = fmt_cap(a, u, e0_raw);
        let cap1 = fmt_cap(b, v, e1_raw);
        let [start_ok, end_ok] = match rel_state.as_mut() {
            Some(st) => st.eval_subpath(
                sub.raw,
                u,
                v,
                cap0.as_ref().map(|(_, pt)| *pt),
                cap1.as_ref().map(|(_, pt)| *pt),
            ),
            None => [false, false],
        };
        let mut emitted_start = false;
        if start_ok && let Some((ref cap_s, _)) = cap0 {
            let mark = out.len();
            out.push('M');
            out.push_str(cap_s);
            let start_sub = abs_for_emit();
            if crate::svg_path::push_subpath_after_start_cap(&mut out, &start_sub) {
                emitted_start = true;
            } else {
                out.truncate(mark);
            }
        }
        if !emitted_start {
            out.push_str(&emit_piece(prev_added_end_cap));
        }
        if end_ok && let Some((ref cap_s, _)) = cap1 {
            out.push('L');
            out.push_str(cap_s);
            prev_added_end_cap = true;
        } else {
            prev_added_end_cap = false;
        }
        true
    });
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
            g.iter()
                .all(|o| (0..2).any(|k| o.box2[k][1] < box2[k][0] || box2[k][1] < o.box2[k][0]))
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
        let raw_pts = [[q.line, b0], [out_line, b0], [out_line, b1], [q.line, b1]];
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
                (l.k == "shell" && l.n.as_ref().is_some_and(|n| explicit.contains(n))).then_some(i)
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

const MAX_GRID_NEAR_CELL_INSERTIONS: usize = 16_384;
const GRID_NEAR_COORD_LIMIT: f64 = 1_000_000.0;
const GRID_BLOCK_SEGMENTS: usize = 32;

#[derive(Clone, Copy)]
struct PolyBlock {
    start: u32,
    end: u32,
    bbox: [f64; 4],
}

#[derive(Clone, Copy)]
struct BlockBvhNode {
    bbox: [f64; 4],
    left: u32,
    right: u32,
    is_leaf: bool,
}

enum GridNear {
    Dense {
        min_i: i32,
        min_j: i32,
        w: usize,
        h: usize,
        cells: Vec<Vec<[f64; 4]>>,
    },
    Cells(HashMap<(i32, i32), Vec<[f64; 4]>>),
    Blocks {
        segs: Vec<[f64; 4]>,
        blocks: Vec<PolyBlock>,
        nodes: Vec<BlockBvhNode>,
        last_hit: std::cell::Cell<usize>,
    },
}

#[inline]
fn block_near_pad(px: f64, py: f64, bbox: [f64; 4], thr: f64) -> f64 {
    let bx = bbox[0].abs().max(bbox[2].abs());
    let by = bbox[1].abs().max(bbox[3].abs());
    thr + 8.0 * f64::EPSILON * (1.0 + px.abs() + py.abs() + 3.0 * (bx + by) + thr)
}

#[inline]
fn segment_within_threshold(&[ax, ay, bx, by]: &[f64; 4], px: f64, py: f64, thr: f64) -> bool {
    let pad = thr + 1e-9 * (1.0 + thr);
    if ax.max(bx) < px - pad
        || ax.min(bx) > px + pad
        || ay.max(by) < py - pad
        || ay.min(by) > py + pad
    {
        return false;
    }
    let dx = bx - ax;
    let dy = by - ay;
    let ll = dx * dx + dy * dy;
    let denom = if ll != 0.0 { ll } else { 1.0 };
    let t = (((px - ax) * dx + (py - ay) * dy) / denom).clamp(0.0, 1.0);
    let ex = px - ax - t * dx;
    let ey = py - ay - t * dy;
    let d2 = ex * ex + ey * ey;
    let thr2 = thr * thr;
    if (d2 - thr2).abs() <= 1e-11 * (1.0 + thr2) {
        ex.hypot(ey) <= thr
    } else {
        d2 <= thr2
    }
}

fn build_block_bvh(
    blocks: &[PolyBlock],
    lo: usize,
    hi: usize,
    nodes: &mut Vec<BlockBvhNode>,
) -> u32 {
    let idx = nodes.len() as u32;
    if hi - lo <= 8 {
        let mut bbox = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for b in &blocks[lo..hi] {
            bbox[0] = bbox[0].min(b.bbox[0]);
            bbox[1] = bbox[1].min(b.bbox[1]);
            bbox[2] = bbox[2].max(b.bbox[2]);
            bbox[3] = bbox[3].max(b.bbox[3]);
        }
        nodes.push(BlockBvhNode {
            bbox,
            left: lo as u32,
            right: hi as u32,
            is_leaf: true,
        });
        return idx;
    }
    nodes.push(BlockBvhNode {
        bbox: [0.0; 4],
        left: 0,
        right: 0,
        is_leaf: false,
    });
    let mid = lo + (hi - lo) / 2;
    let l = build_block_bvh(blocks, lo, mid, nodes);
    let r = build_block_bvh(blocks, mid, hi, nodes);
    let lb = nodes[l as usize].bbox;
    let rb = nodes[r as usize].bbox;
    nodes[idx as usize] = BlockBvhNode {
        bbox: [
            lb[0].min(rb[0]),
            lb[1].min(rb[1]),
            lb[2].max(rb[2]),
            lb[3].max(rb[3]),
        ],
        left: l,
        right: r,
        is_leaf: false,
    };
    idx
}

impl GridNear {
    fn new(polys: &[Vec<[f64; 2]>]) -> Self {
        let mut total_cells = 0usize;
        let mut use_grid = true;
        let mut min_i = i64::MAX;
        let mut max_i = i64::MIN;
        let mut min_j = i64::MAX;
        let mut max_j = i64::MIN;
        'scan: for q in polys {
            for k in 1..q.len() {
                let [ax, ay] = q[k - 1];
                let [bx, by] = q[k];
                if !ax.is_finite()
                    || !ay.is_finite()
                    || !bx.is_finite()
                    || !by.is_finite()
                    || ax.abs() > GRID_NEAR_COORD_LIMIT
                    || ay.abs() > GRID_NEAR_COORD_LIMIT
                    || bx.abs() > GRID_NEAR_COORD_LIMIT
                    || by.abs() > GRID_NEAR_COORD_LIMIT
                {
                    use_grid = false;
                    break 'scan;
                }
                let i0 = ax.min(bx).floor() as i64;
                let i1 = ax.max(bx).floor() as i64;
                let j0 = ay.min(by).floor() as i64;
                let j1 = ay.max(by).floor() as i64;
                min_i = min_i.min(i0);
                max_i = max_i.max(i1);
                min_j = min_j.min(j0);
                max_j = max_j.max(j1);
                let nx = (i1 - i0 + 1) as usize;
                let ny = (j1 - j0 + 1) as usize;
                let Some(span) = nx.checked_mul(ny) else {
                    use_grid = false;
                    break 'scan;
                };
                let Some(next) = total_cells.checked_add(span) else {
                    use_grid = false;
                    break 'scan;
                };
                if next > MAX_GRID_NEAR_CELL_INSERTIONS {
                    use_grid = false;
                    break 'scan;
                }
                total_cells = next;
            }
        }
        if use_grid {
            if min_i <= max_i && min_j <= max_j {
                let w = (max_i - min_i + 1) as usize;
                let h = (max_j - min_j + 1) as usize;
                if w.saturating_mul(h) <= 4096 {
                    let mut cells = vec![Vec::<[f64; 4]>::new(); w * h];
                    let oi = min_i as i32;
                    let oj = min_j as i32;
                    for q in polys {
                        for k in 1..q.len() {
                            let [ax, ay] = q[k - 1];
                            let [bx, by] = q[k];
                            let sg = [ax, ay, bx, by];
                            let i0 = ax.min(bx).floor() as i32;
                            let i1 = ax.max(bx).floor() as i32;
                            let j0 = ay.min(by).floor() as i32;
                            let j1 = ay.max(by).floor() as i32;
                            for j in j0..=j1 {
                                let row = (j - oj) as usize * w;
                                for i in i0..=i1 {
                                    cells[row + (i - oi) as usize].push(sg);
                                }
                            }
                        }
                    }
                    return Self::Dense {
                        min_i: oi,
                        min_j: oj,
                        w,
                        h,
                        cells,
                    };
                }
            }
            let mut cells = HashMap::<(i32, i32), Vec<[f64; 4]>>::new();
            for q in polys {
                for k in 1..q.len() {
                    let [ax, ay] = q[k - 1];
                    let [bx, by] = q[k];
                    let sg = [ax, ay, bx, by];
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
            Self::Cells(cells)
        } else {
            const MAX_DEDUP_KEYS: usize = 262_144;
            let canon = |v: f64| -> u64 {
                if v == 0.0 {
                    0.0_f64.to_bits()
                } else {
                    v.to_bits()
                }
            };
            let mut seen = HashSet::<[u64; 4]>::new();
            let mut segs = Vec::<[f64; 4]>::new();
            for q in polys {
                for k in 1..q.len() {
                    let [ax, ay] = q[k - 1];
                    let [bx, by] = q[k];
                    if !(ax.is_finite() && ay.is_finite() && bx.is_finite() && by.is_finite()) {
                        continue;
                    }
                    let key = [canon(ax), canon(ay), canon(bx), canon(by)];
                    if seen.len() < MAX_DEDUP_KEYS {
                        if !seen.insert(key) {
                            continue;
                        }
                    } else if seen.contains(&key) {
                        continue;
                    }
                    segs.push([ax, ay, bx, by]);
                }
            }
            drop(seen);
            let mut blocks = Vec::<PolyBlock>::new();
            let mut idx = 0usize;
            while idx < segs.len() {
                let end = (idx + GRID_BLOCK_SEGMENTS).min(segs.len());
                let mut bbox = [
                    f64::INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                ];
                for &[ax, ay, bx, by] in &segs[idx..end] {
                    bbox[0] = bbox[0].min(ax.min(bx));
                    bbox[1] = bbox[1].min(ay.min(by));
                    bbox[2] = bbox[2].max(ax.max(bx));
                    bbox[3] = bbox[3].max(ay.max(by));
                }
                if bbox[0] <= bbox[2] && end <= u32::MAX as usize {
                    blocks.push(PolyBlock {
                        start: idx as u32,
                        end: end as u32,
                        bbox,
                    });
                }
                idx = end;
            }
            let mut nodes = Vec::new();
            if !blocks.is_empty() {
                nodes.reserve((blocks.len() / 4).max(1));
                build_block_bvh(&blocks, 0, blocks.len(), &mut nodes);
            }
            Self::Blocks {
                segs,
                blocks,
                nodes,
                last_hit: std::cell::Cell::new(0),
            }
        }
    }

    fn is_near(&self, [px, py]: [f64; 2], thr: f64) -> bool {
        if !(px.is_finite() && py.is_finite() && thr.is_finite() && thr >= 0.0) {
            return false;
        }
        match self {
            Self::Dense {
                min_i,
                min_j,
                w,
                h,
                cells,
            } => {
                let max_i = *min_i + *w as i32 - 1;
                let max_j = *min_j + *h as i32 - 1;
                let i0 = ((px - thr).floor() as i64).clamp(*min_i as i64, max_i as i64 + 1) as i32;
                let i1 = ((px + thr).floor() as i64).clamp(*min_i as i64 - 1, max_i as i64) as i32;
                if i0 > i1 {
                    return false;
                }
                let j0 = ((py - thr).floor() as i64).clamp(*min_j as i64, max_j as i64 + 1) as i32;
                let j1 = ((py + thr).floor() as i64).clamp(*min_j as i64 - 1, max_j as i64) as i32;
                if j0 > j1 {
                    return false;
                }
                for j in j0..=j1 {
                    let row = (j - *min_j) as usize * *w;
                    for i in i0..=i1 {
                        let list = &cells[row + (i - *min_i) as usize];
                        if !list.is_empty()
                            && list
                                .iter()
                                .any(|sg| segment_within_threshold(sg, px, py, thr))
                        {
                            return true;
                        }
                    }
                }
                false
            }
            Self::Cells(cells) => {
                if cells.is_empty() {
                    return false;
                }
                let min_x = px - thr;
                let max_x = px + thr;
                let min_y = py - thr;
                let max_y = py + thr;
                let use_window = min_x >= -GRID_NEAR_COORD_LIMIT
                    && max_x <= GRID_NEAR_COORD_LIMIT
                    && min_y >= -GRID_NEAR_COORD_LIMIT
                    && max_y <= GRID_NEAR_COORD_LIMIT
                    && {
                        let i0 = min_x.floor() as i64;
                        let i1 = max_x.floor() as i64;
                        let j0 = min_y.floor() as i64;
                        let j1 = max_y.floor() as i64;
                        let probes = ((i1 - i0 + 1) as u64).saturating_mul((j1 - j0 + 1) as u64);
                        probes <= cells.len() as u64
                    };
                if use_window {
                    let i0 = min_x.floor() as i32;
                    let i1 = max_x.floor() as i32;
                    let j0 = min_y.floor() as i32;
                    let j1 = max_y.floor() as i32;
                    for i in i0..=i1 {
                        for j in j0..=j1 {
                            if let Some(list) = cells.get(&(i, j))
                                && list
                                    .iter()
                                    .any(|sg| segment_within_threshold(sg, px, py, thr))
                            {
                                return true;
                            }
                        }
                    }
                    false
                } else {
                    cells.values().any(|list| {
                        list.iter()
                            .any(|sg| segment_within_threshold(sg, px, py, thr))
                    })
                }
            }
            Self::Blocks {
                segs,
                blocks,
                nodes,
                last_hit,
            } => {
                if nodes.is_empty() {
                    return false;
                }
                let hint = last_hit.get();
                if let Some(sg) = segs.get(hint)
                    && segment_within_threshold(sg, px, py, thr)
                {
                    return true;
                }
                let mut stack = [0u32; 64];
                let mut sp = 1usize;
                while sp > 0 {
                    sp -= 1;
                    let node = nodes[stack[sp] as usize];
                    let node_pad = block_near_pad(px, py, node.bbox, thr);
                    if px < node.bbox[0] - node_pad
                        || px > node.bbox[2] + node_pad
                        || py < node.bbox[1] - node_pad
                        || py > node.bbox[3] + node_pad
                    {
                        continue;
                    }
                    if node.is_leaf {
                        for blk in &blocks[node.left as usize..node.right as usize] {
                            let blk_pad = block_near_pad(px, py, blk.bbox, thr);
                            if px < blk.bbox[0] - blk_pad
                                || px > blk.bbox[2] + blk_pad
                                || py < blk.bbox[1] - blk_pad
                                || py > blk.bbox[3] + blk_pad
                            {
                                continue;
                            }
                            for (off, sg) in segs[blk.start as usize..blk.end as usize]
                                .iter()
                                .enumerate()
                            {
                                if segment_within_threshold(sg, px, py, thr) {
                                    last_hit.set(blk.start as usize + off);
                                    return true;
                                }
                            }
                        }
                    } else if sp + 2 <= stack.len() {
                        stack[sp] = node.right;
                        stack[sp + 1] = node.left;
                        sp += 2;
                    }
                }
                false
            }
        }
    }
}

#[inline]
fn point_to_seg_dist([px, py]: [f64; 2], [cx, cy]: [f64; 2], [dx, dy]: [f64; 2]) -> f64 {
    let ux = dx - cx;
    let uy = dy - cy;
    let ll = ux * ux + uy * uy;
    let denom = if ll != 0.0 { ll } else { 1.0 };
    let u = (((px - cx) * ux + (py - cy) * uy) / denom).clamp(0.0, 1.0);
    (px - cx - u * ux).hypot(py - cy - u * uy)
}

/// Minimum Euclidean distance between segment `a -> b` and segment `c -> d`.
fn seg_to_seg_dist(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> f64 {
    let d1x = b[0] - a[0];
    let d1y = b[1] - a[1];
    let d2x = d[0] - c[0];
    let d2y = d[1] - c[1];
    let len1 = d1x.hypot(d1y);
    let len2 = d2x.hypot(d2y);
    let (u1x, u1y) = if len1 > 0.0 {
        (d1x / len1, d1y / len1)
    } else {
        (0.0, 0.0)
    };
    let proj_ab = |p: [f64; 2]| -> f64 {
        if len1 > 0.0 {
            (((p[0] - a[0]) * u1x + (p[1] - a[1]) * u1y) / len1).clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    let mut cands = [0.0_f64, 1.0, proj_ab(c), proj_ab(d), 0.5];
    if len1 > 0.0 && len2 > 0.0 {
        let u2x = d2x / len2;
        let u2y = d2y / len2;
        let cross = u1x * u2y - u1y * u2x;
        if cross != 0.0 {
            let rx = c[0] - a[0];
            let ry = c[1] - a[1];
            let t = (rx * u2y - ry * u2x) / (cross * len1);
            if t.is_finite() {
                cands[4] = t.clamp(0.0, 1.0);
            }
        }
    }
    let mut best = f64::INFINITY;
    for t in cands {
        let dist = point_to_seg_dist([a[0] + d1x * t, a[1] + d1y * t], c, d);
        if dist < best {
            best = dist;
        }
    }
    best
}

#[inline]
fn lerp_pt(a: [f64; 2], b: [f64; 2], t: f64) -> [f64; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn clip_seg_to_box(a: [f64; 2], b: [f64; 2], bbox: [f64; 4]) -> Option<[f64; 2]> {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let mut t0 = 0.0_f64;
    let mut t1 = 1.0_f64;
    for (p, q) in [
        (-dx, a[0] - bbox[0]),
        (dx, bbox[2] - a[0]),
        (-dy, a[1] - bbox[1]),
        (dy, bbox[3] - a[1]),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 {
                    return None;
                }
                if r > t0 {
                    t0 = r;
                }
            } else {
                if r < t0 {
                    return None;
                }
                if r < t1 {
                    t1 = r;
                }
            }
        }
    }
    (t0 <= t1).then_some([t0, t1])
}

/// Maximum absolute coordinate (in SVG user units, where icons live in a `24×24` viewBox) and
/// maximum discrete fine-grid sampling steps allowed per layer in `eval_lit_clips`.
///
/// Layers outside these bounds are skipped uniformly by both `compute_lit_clips` (rendering) and
/// `has_any_lit_clip` (mask probing) so untrusted huge-coordinate JSON cannot cause unbounded CPU
/// or memory consumption, while every in-bounds layer is evaluated with exact `O(1)`-memory
/// streaming discrete-grid semantics (zero heuristic sampling).
const MAX_LIT_CLIP_COORD: f64 = 16_384.0;
const MAX_LIT_CLIP_LAYER_STEPS: usize = 65_536;

fn polys_within_lit_clip_bounds(polys: &[Vec<[f64; 2]>], step_e: f64) -> bool {
    if !(step_e.is_finite() && step_e > 0.0) {
        return false;
    }
    let mut total_steps = 0usize;
    for poly in polys {
        for (k, &[x, y]) in poly.iter().enumerate() {
            if !(x.is_finite()
                && y.is_finite()
                && x.abs() <= MAX_LIT_CLIP_COORD
                && y.abs() <= MAX_LIT_CLIP_COORD)
            {
                return false;
            }
            if k == 0 {
                total_steps = total_steps.saturating_add(1);
            } else {
                let a = poly[k - 1];
                let len = (x - a[0]).hypot(y - a[1]);
                if !len.is_finite() {
                    return false;
                }
                let m_f = (len / step_e).ceil().max(1.0);
                if m_f > MAX_LIT_CLIP_LAYER_STEPS as f64 {
                    return false;
                }
                total_steps = total_steps.saturating_add(m_f as usize);
            }
            if total_steps > MAX_LIT_CLIP_LAYER_STEPS {
                return false;
            }
        }
    }
    true
}

fn any_fine_grid_near(
    polys: &[Vec<[f64; 2]>],
    e: f64,
    ref_polys: &[Vec<[f64; 2]>],
    grid: &GridNear,
    thr: f64,
) -> bool {
    if !(e.is_finite() && e > 0.0 && thr.is_finite() && thr >= 0.0) {
        return false;
    }
    let mut r_box = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for rp in ref_polys {
        for &[x, y] in rp {
            if x.is_finite() && y.is_finite() {
                r_box[0] = r_box[0].min(x);
                r_box[1] = r_box[1].min(y);
                r_box[2] = r_box[2].max(x);
                r_box[3] = r_box[3].max(y);
            }
        }
    }
    if r_box[0] > r_box[2] {
        return false;
    }
    let ref_span = 3.0 * (r_box[0].abs().max(r_box[2].abs()) + r_box[1].abs().max(r_box[3].abs()));
    for p in polys {
        if p.is_empty() {
            continue;
        }
        if grid.is_near(p[0], thr) {
            return true;
        }
        for k in 1..p.len() {
            let a = p[k - 1];
            let b = p[k];
            if !(a[0].is_finite() && a[1].is_finite() && b[0].is_finite() && b[1].is_finite()) {
                continue;
            }
            let pad = thr
                + 1e-6
                + 32.0
                    * f64::EPSILON
                    * (1.0
                        + a[0].abs().max(b[0].abs())
                        + a[1].abs().max(b[1].abs())
                        + ref_span
                        + thr);
            let padded_box = [
                r_box[0] - pad,
                r_box[1] - pad,
                r_box[2] + pad,
                r_box[3] + pad,
            ];
            let Some([t0, t1]) = clip_seg_to_box(a, b, padded_box) else {
                continue;
            };
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            if !len.is_finite() {
                continue;
            }
            let m = (len / e).ceil().max(1.0) as usize;
            let m_f = m as f64;
            let j_lo = ((t0 * m_f).floor() as i64 - 1).clamp(1, m as i64) as usize;
            let j_hi = ((t1 * m_f).ceil() as i64 + 1).clamp(1, m as i64) as usize;
            for j in j_lo..=j_hi {
                if grid.is_near(lerp_pt(a, b, j as f64 / m_f), thr) {
                    return true;
                }
            }
        }
    }
    false
}

#[derive(Clone, Copy)]
struct OpenSeg {
    ax: f64,
    ay: f64,
    dx: f64,
    dy: f64,
    flags: u8,
}

impl OpenSeg {
    #[inline]
    fn end_pt(&self) -> [f64; 2] {
        [self.ax + self.dx, self.ay + self.dy]
    }

    #[inline]
    fn bbox(&self) -> [f64; 4] {
        let [bx, by] = self.end_pt();
        [
            self.ax.min(bx),
            self.ay.min(by),
            self.ax.max(bx),
            self.ay.max(by),
        ]
    }

    #[inline]
    fn dist_at(&self, [px, py]: [f64; 2]) -> f64 {
        let ll = self.dx * self.dx + self.dy * self.dy;
        let denom = if ll != 0.0 { ll } else { 1.0 };
        let tc = (((px - self.ax) * self.dx + (py - self.ay) * self.dy) / denom).clamp(0.0, 1.0);
        (px - self.ax - tc * self.dx).hypot(py - self.ay - tc * self.dy)
    }

    #[inline]
    fn eval(&self, [px, py]: [f64; 2]) -> (f64, i8) {
        let ll = self.dx * self.dx + self.dy * self.dy;
        let denom = if ll != 0.0 { ll } else { 1.0 };
        let t = ((px - self.ax) * self.dx + (py - self.ay) * self.dy) / denom;
        let tc = t.clamp(0.0, 1.0);
        let dist = (px - self.ax - tc * self.dx).hypot(py - self.ay - tc * self.dy);
        let at_end = (t < 0.0 && (self.flags & 1) != 0) || (t > 1.0 && (self.flags & 2) != 0);
        let cross = self.dx * (py - self.ay) - self.dy * (px - self.ax);
        let sg = if at_end || cross == 0.0 {
            0
        } else if cross > 0.0 {
            1
        } else {
            -1
        };
        (dist, sg)
    }
}

#[derive(Clone, Copy)]
struct OpenBvhNode {
    bbox: [f64; 4],
    max_span: f64,
    left: u32,
    right: u32,
    is_leaf: bool,
}

#[inline]
fn point_to_aabb_dist([px, py]: [f64; 2], bbox: [f64; 4]) -> f64 {
    let dx = if px < bbox[0] {
        bbox[0] - px
    } else if px > bbox[2] {
        px - bbox[2]
    } else {
        0.0
    };
    let dy = if py < bbox[1] {
        bbox[1] - py
    } else if py > bbox[3] {
        py - bbox[3]
    } else {
        0.0
    };
    dx.hypot(dy)
}

/// Conservative lower bound on `OpenSeg::dist_at(pt)` across every segment stored in `node`,
/// subtracting the worst-case `f64` two-step evaluation error (`(px - ax - tc * dx)`) so BVH
/// pruning never drops a clamped large-span segment whose rounded distance is smaller than its
/// geometric AABB distance.
#[inline]
fn point_to_aabb_dist_lb(pt: [f64; 2], node: OpenBvhNode) -> f64 {
    let d_box = point_to_aabb_dist(pt, node.bbox);
    let err = 8.0 * f64::EPSILON * (1.0 + pt[0].abs() + pt[1].abs() + node.max_span + d_box);
    (d_box - err).max(0.0)
}

struct OpenSideIndex {
    segs: Vec<OpenSeg>,
    perm: Vec<u32>,
    nodes: Vec<OpenBvhNode>,
}

impl OpenSideIndex {
    fn new(mm: &[Vec<[f64; 2]>]) -> Self {
        const MAX_DEDUP_KEYS: usize = 262_144;
        let canon = |v: f64| -> u64 {
            if v == 0.0 {
                0.0_f64.to_bits()
            } else {
                v.to_bits()
            }
        };
        let mut seen = HashSet::<([u64; 4], u8)>::new();
        let mut segs = Vec::<OpenSeg>::new();
        for q in mm {
            if q.len() < 2 {
                continue;
            }
            let open_poly = (q[0][0] - q[q.len() - 1][0]).hypot(q[0][1] - q[q.len() - 1][1]) > 1e-6;
            for k in 1..q.len() {
                let [ax, ay] = q[k - 1];
                let [bx, by] = q[k];
                if !(ax.is_finite() && ay.is_finite() && bx.is_finite() && by.is_finite()) {
                    continue;
                }
                let mut flags = 0u8;
                if open_poly && k == 1 {
                    flags |= 1;
                }
                if open_poly && k + 1 == q.len() {
                    flags |= 2;
                }
                let key = ([canon(ax), canon(ay), canon(bx), canon(by)], flags);
                if seen.len() < MAX_DEDUP_KEYS {
                    if !seen.insert(key) {
                        continue;
                    }
                } else if seen.contains(&key) {
                    continue;
                }
                segs.push(OpenSeg {
                    ax,
                    ay,
                    dx: bx - ax,
                    dy: by - ay,
                    flags,
                });
            }
        }
        drop(seen);

        let mut perm: Vec<u32> = (0..segs.len() as u32).collect();
        let mut nodes = Vec::<OpenBvhNode>::new();
        if segs.len() > 32 {
            nodes.reserve((segs.len() / 8).max(1));
            Self::build_bvh(&segs, &mut perm, 0, segs.len(), &mut nodes);
        }
        Self { segs, perm, nodes }
    }

    fn build_bvh(
        segs: &[OpenSeg],
        perm: &mut [u32],
        lo: usize,
        hi: usize,
        nodes: &mut Vec<OpenBvhNode>,
    ) -> u32 {
        let idx = nodes.len() as u32;
        let mut bbox = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        let mut max_span = 0.0_f64;
        for &si in &perm[lo..hi] {
            let s = &segs[si as usize];
            let sb = s.bbox();
            bbox[0] = bbox[0].min(sb[0]);
            bbox[1] = bbox[1].min(sb[1]);
            bbox[2] = bbox[2].max(sb[2]);
            bbox[3] = bbox[3].max(sb[3]);
            max_span = max_span.max(s.ax.abs() + s.ay.abs() + s.dx.abs() + s.dy.abs());
        }
        if hi - lo <= 16 {
            perm[lo..hi].sort_unstable();
            nodes.push(OpenBvhNode {
                bbox,
                max_span,
                left: lo as u32,
                right: hi as u32,
                is_leaf: true,
            });
            return idx;
        }
        nodes.push(OpenBvhNode {
            bbox,
            max_span,
            left: 0,
            right: 0,
            is_leaf: false,
        });
        let axis = usize::from((bbox[3] - bbox[1]) > (bbox[2] - bbox[0]));
        let mid = lo + (hi - lo) / 2;
        perm[lo..hi].select_nth_unstable_by(mid - lo, |&u, &v| {
            let su = &segs[u as usize];
            let sv = &segs[v as usize];
            let cu = if axis == 0 {
                2.0 * su.ax + su.dx
            } else {
                2.0 * su.ay + su.dy
            };
            let cv = if axis == 0 {
                2.0 * sv.ax + sv.dx
            } else {
                2.0 * sv.ay + sv.dy
            };
            cu.total_cmp(&cv)
        });
        let l = Self::build_bvh(segs, perm, lo, mid, nodes);
        let r = Self::build_bvh(segs, perm, mid, hi, nodes);
        nodes[idx as usize].left = l;
        nodes[idx as usize].right = r;
        idx
    }

    fn min_dist(&self, pt: [f64; 2]) -> f64 {
        if self.segs.is_empty() {
            return f64::INFINITY;
        }
        if self.nodes.is_empty() {
            return self
                .segs
                .iter()
                .map(|s| s.dist_at(pt))
                .fold(f64::INFINITY, f64::min);
        }
        let mut best = f64::INFINITY;
        let mut stack = [0u32; 64];
        let mut sp = 1usize;
        while sp > 0 {
            sp -= 1;
            let node = self.nodes[stack[sp] as usize];
            if point_to_aabb_dist_lb(pt, node) > best {
                continue;
            }
            if node.is_leaf {
                for &si in &self.perm[node.left as usize..node.right as usize] {
                    let d = self.segs[si as usize].dist_at(pt);
                    if d < best {
                        best = d;
                    }
                }
            } else if sp + 2 <= stack.len() {
                let dl = point_to_aabb_dist_lb(pt, self.nodes[node.left as usize]);
                let dr = point_to_aabb_dist_lb(pt, self.nodes[node.right as usize]);
                if dl <= dr {
                    if dr <= best {
                        stack[sp] = node.right;
                        sp += 1;
                    }
                    if dl <= best {
                        stack[sp] = node.left;
                        sp += 1;
                    }
                } else {
                    if dl <= best {
                        stack[sp] = node.left;
                        sp += 1;
                    }
                    if dr <= best {
                        stack[sp] = node.right;
                        sp += 1;
                    }
                }
            }
        }
        best
    }

    fn side_at_linear(&self, pt: [f64; 2]) -> i8 {
        let mut best = f64::INFINITY;
        let mut sg = 0i8;
        for s in &self.segs {
            let (e, v) = s.eval(pt);
            if e < best - 1e-9 {
                best = e;
                sg = v;
            }
        }
        sg
    }

    fn side_at(&self, pt: [f64; 2]) -> i8 {
        if self.segs.is_empty() {
            return 0;
        }
        if self.nodes.is_empty() {
            return self.side_at_linear(pt);
        }
        let d_min = self.min_dist(pt);
        if !d_min.is_finite() {
            return 0;
        }
        // Any final winner of `side_at_linear` must lie within `d_min + 2e-9` (otherwise the
        // segment achieving `d_min` unconditionally beats it). When all segments in that radius
        // agree on sign, that sign is exact; when multiple signs compete within `2e-9`, fall back
        // to exact linear order so non-transitive `1e-9` tie chains are preserved bit-for-bit.
        let rad = d_min + 2e-9;
        let mut unique_sg: Option<i8> = None;
        let mut stack = [0u32; 64];
        let mut sp = 1usize;
        while sp > 0 {
            sp -= 1;
            let node = self.nodes[stack[sp] as usize];
            if point_to_aabb_dist_lb(pt, node) > rad {
                continue;
            }
            if node.is_leaf {
                for &si in &self.perm[node.left as usize..node.right as usize] {
                    let (e, v) = self.segs[si as usize].eval(pt);
                    if e <= rad {
                        match unique_sg {
                            None => unique_sg = Some(v),
                            Some(prev) if prev == v => {}
                            Some(_) => return self.side_at_linear(pt),
                        }
                    }
                }
            } else if sp + 2 <= stack.len() {
                stack[sp] = node.right;
                stack[sp + 1] = node.left;
                sp += 2;
            }
        }
        unique_sg.unwrap_or(0)
    }
}

#[inline]
fn next_grid_f64(j: f64) -> f64 {
    let next = j + 1.0;
    if next > j { next } else { j.next_up() }
}

#[inline]
fn prev_grid_f64(j: f64) -> f64 {
    let prev = j - 1.0;
    if prev < j { prev } else { j.next_down() }
}

fn eval_side_on_posed_fine_grid(
    polys: &[Vec<[f64; 2]>],
    e: f64,
    pose: Option<(LinePose, Option<FitTransform>)>,
    mm: &[Vec<[f64; 2]>],
    h: f64,
    shut: bool,
) -> HashSet<i8> {
    let mut set = HashSet::new();
    if !(e.is_finite() && e > 0.0 && h.is_finite()) {
        return set;
    }
    let thr = h + 0.05;
    let dm_grid = GridNear::new(mm);
    let accel = shut.then(|| AccelPolys::new(mm));
    let open_idx = (!shut).then(|| OpenSideIndex::new(mm));
    let map_pt = |pt: [f64; 2]| -> [f64; 2] {
        match pose {
            Some((qp, fit)) => qp.transform_point(pt, fit),
            None => pt,
        }
    };
    let record_pt = |set: &mut HashSet<i8>, pt: [f64; 2]| -> bool {
        if !(pt[0].is_finite() && pt[1].is_finite()) || dm_grid.is_near(pt, thr) {
            return false;
        }
        let v = if let Some(ref a) = accel {
            if a.inside(pt) { 1 } else { -1 }
        } else {
            open_idx.as_ref().map_or(0, |idx| idx.side_at(pt))
        };
        if v != 0 {
            set.insert(v);
        }
        set.len() >= 2
    };

    for p in polys {
        if p.is_empty() {
            continue;
        }
        if record_pt(&mut set, map_pt(p[0])) {
            return set;
        }
        for k in 1..p.len() {
            let a_raw = p[k - 1];
            let b_raw = p[k];
            if !(a_raw[0].is_finite()
                && a_raw[1].is_finite()
                && b_raw[0].is_finite()
                && b_raw[1].is_finite())
            {
                continue;
            }
            let raw_len = (b_raw[0] - a_raw[0]).hypot(b_raw[1] - a_raw[1]);
            if !raw_len.is_finite() {
                continue;
            }
            let m = (raw_len / e).ceil().max(1.0) as usize;
            let m_f = m as f64;
            for j in 1..=m {
                if record_pt(&mut set, map_pt(lerp_pt(a_raw, b_raw, j as f64 / m_f))) {
                    return set;
                }
            }
        }
    }
    set
}

/// Exact on-demand query structure over `flat_map(|p| fine_poly(p, e))` for one `M`-group of
/// polylines, storing only `O(original_vertices)` parent segments instead of materializing
/// `O(discrete_samples)` subdivided points or grid cells.
struct FineParentSeg {
    prev_end: [f64; 2],
    a: [f64; 2],
    b: [f64; 2],
    m: usize,
    is_bridge: bool,
}

impl FineParentSeg {
    #[inline]
    fn bbox(&self) -> [f64; 4] {
        let end = if self.is_bridge {
            self.b
        } else {
            lerp_pt(self.a, self.b, 1.0)
        };
        [
            self.prev_end[0].min(self.a[0]).min(self.b[0]).min(end[0]),
            self.prev_end[1].min(self.a[1]).min(self.b[1]).min(end[1]),
            self.prev_end[0].max(self.a[0]).max(self.b[0]).max(end[0]),
            self.prev_end[1].max(self.a[1]).max(self.b[1]).max(end[1]),
        ]
    }

    #[inline]
    fn is_near(&self, px: f64, py: f64, thr: f64) -> bool {
        if self.is_bridge {
            let sg = [self.prev_end[0], self.prev_end[1], self.b[0], self.b[1]];
            return segment_within_threshold(&sg, px, py, thr);
        }
        if self.m <= 1 {
            let p1 = lerp_pt(self.a, self.b, 1.0);
            let sg = [self.prev_end[0], self.prev_end[1], p1[0], p1[1]];
            return segment_within_threshold(&sg, px, py, thr);
        }
        let dx = self.b[0] - self.a[0];
        let dy = self.b[1] - self.a[1];
        let ll = dx * dx + dy * dy;
        let t_proj = if ll > 0.0 {
            (((px - self.a[0]) * dx + (py - self.a[1]) * dy) / ll).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let m_f = self.m as f64;
        let j_center = (t_proj * m_f).round() as i64;
        let j_lo = (j_center - 4).max(1) as usize;
        let j_hi = (j_center + 4).min(self.m as i64) as usize;
        for j in j_lo..=j_hi {
            let p0 = if j == 1 {
                self.prev_end
            } else {
                lerp_pt(self.a, self.b, (j - 1) as f64 / m_f)
            };
            let p1 = lerp_pt(self.a, self.b, j as f64 / m_f);
            let sg = [p0[0], p0[1], p1[0], p1[1]];
            if segment_within_threshold(&sg, px, py, thr) {
                return true;
            }
        }
        false
    }
}

struct FineQGroup {
    segs: Vec<FineParentSeg>,
    blocks: Vec<PolyBlock>,
    nodes: Vec<BlockBvhNode>,
    bbox: [f64; 4],
    last_hit: std::cell::Cell<usize>,
}

impl FineQGroup {
    fn new(q_polys: &[Vec<[f64; 2]>], e: f64) -> Self {
        let mut segs = Vec::<FineParentSeg>::new();
        let mut bbox = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        let mut prev_poly_end: Option<[f64; 2]> = None;
        for p in q_polys {
            if p.is_empty() {
                continue;
            }
            if let Some(last) = prev_poly_end {
                let b_seg = FineParentSeg {
                    prev_end: last,
                    a: last,
                    b: p[0],
                    m: 1,
                    is_bridge: true,
                };
                let sb = b_seg.bbox();
                bbox[0] = bbox[0].min(sb[0]);
                bbox[1] = bbox[1].min(sb[1]);
                bbox[2] = bbox[2].max(sb[2]);
                bbox[3] = bbox[3].max(sb[3]);
                segs.push(b_seg);
            }
            let mut prev_seg_end = p[0];
            for k in 1..p.len() {
                let a = p[k - 1];
                let b = p[k];
                let len = (b[0] - a[0]).hypot(b[1] - a[1]);
                let m = (len / e).ceil().max(1.0) as usize;
                let seg = FineParentSeg {
                    prev_end: prev_seg_end,
                    a,
                    b,
                    m,
                    is_bridge: false,
                };
                let sb = seg.bbox();
                bbox[0] = bbox[0].min(sb[0]);
                bbox[1] = bbox[1].min(sb[1]);
                bbox[2] = bbox[2].max(sb[2]);
                bbox[3] = bbox[3].max(sb[3]);
                prev_seg_end = lerp_pt(a, b, 1.0);
                segs.push(seg);
            }
            prev_poly_end = Some(prev_seg_end);
        }
        let mut blocks = Vec::<PolyBlock>::new();
        let mut idx = 0usize;
        while idx < segs.len() {
            let end = (idx + GRID_BLOCK_SEGMENTS).min(segs.len());
            let mut bb = [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ];
            for s in &segs[idx..end] {
                let sb = s.bbox();
                bb[0] = bb[0].min(sb[0]);
                bb[1] = bb[1].min(sb[1]);
                bb[2] = bb[2].max(sb[2]);
                bb[3] = bb[3].max(sb[3]);
            }
            if bb[0] <= bb[2] && end <= u32::MAX as usize {
                blocks.push(PolyBlock {
                    start: idx as u32,
                    end: end as u32,
                    bbox: bb,
                });
            }
            idx = end;
        }
        let mut nodes = Vec::new();
        if !blocks.is_empty() {
            nodes.reserve((blocks.len() / 4).max(1));
            build_block_bvh(&blocks, 0, blocks.len(), &mut nodes);
        }
        Self {
            segs,
            blocks,
            nodes,
            bbox,
            last_hit: std::cell::Cell::new(0),
        }
    }

    fn is_near(&self, [px, py]: [f64; 2], thr: f64) -> bool {
        if self.nodes.is_empty()
            || !(px.is_finite() && py.is_finite() && thr.is_finite() && thr >= 0.0)
        {
            return false;
        }
        let hint = self.last_hit.get();
        if let Some(seg) = self.segs.get(hint)
            && seg.is_near(px, py, thr)
        {
            return true;
        }
        let mut stack = [0u32; 64];
        let mut sp = 1usize;
        while sp > 0 {
            sp -= 1;
            let node = self.nodes[stack[sp] as usize];
            let node_pad = block_near_pad(px, py, node.bbox, thr);
            if px < node.bbox[0] - node_pad
                || px > node.bbox[2] + node_pad
                || py < node.bbox[1] - node_pad
                || py > node.bbox[3] + node_pad
            {
                continue;
            }
            if node.is_leaf {
                for blk in &self.blocks[node.left as usize..node.right as usize] {
                    let blk_pad = block_near_pad(px, py, blk.bbox, thr);
                    if px < blk.bbox[0] - blk_pad
                        || px > blk.bbox[2] + blk_pad
                        || py < blk.bbox[1] - blk_pad
                        || py > blk.bbox[3] + blk_pad
                    {
                        continue;
                    }
                    for (off, seg) in self.segs[blk.start as usize..blk.end as usize]
                        .iter()
                        .enumerate()
                    {
                        if seg.is_near(px, py, thr) {
                            self.last_hit.set(blk.start as usize + off);
                            return true;
                        }
                    }
                }
            } else if sp + 2 <= stack.len() {
                stack[sp] = node.right;
                stack[sp + 1] = node.left;
                sp += 2;
            }
        }
        false
    }
}

/// Zero-allocation indexed view of one contiguous strip run `d_fine[start_idx..=end_idx]` and its
/// offset polygon, storing only `O(raw.len())` segment index offsets instead of materializing
/// `run_pts`, `off`, `poly_pts`, `ring_closed`, `ring_accel`, or `ring_grid`.
struct StripRunView<'a> {
    raw: &'a [[f64; 2]],
    seg_ends: &'a [usize],
    start_idx: usize,
    run_len: usize,
    v: f64,
    w_strip: f64,
    rev: bool,
    ring_box: [f64; 4],
}

impl<'a> StripRunView<'a> {
    fn new(
        raw: &'a [[f64; 2]],
        seg_ends: &'a [usize],
        start_idx: usize,
        end_idx: usize,
        v: i8,
        w_strip: f64,
    ) -> Self {
        let run_len = end_idx - start_idx + 1;
        let mut view = Self {
            raw,
            seg_ends,
            start_idx,
            run_len,
            v: v as f64,
            w_strip,
            rev: false,
            ring_box: [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
        };
        let mut area = 0.0_f64;
        if run_len >= 2 {
            for r in 0..(run_len - 1) {
                let q0 = view.run_pt(r);
                let r0 = view.run_pt(r + 1);
                area += q0[0] * r0[1] - r0[0] * q0[1];
            }
            let r_last = view.run_pt(run_len - 1);
            let o_last = view.off_pt(run_len - 1);
            area += r_last[0] * o_last[1] - o_last[0] * r_last[1];
            for r in (0..(run_len - 1)).rev() {
                let q0 = view.off_pt(r + 1);
                let r0 = view.off_pt(r);
                area += q0[0] * r0[1] - r0[0] * q0[1];
            }
            let o0 = view.off_pt(0);
            let r0 = view.run_pt(0);
            area += o0[0] * r0[1] - r0[0] * o0[1];
        }
        view.rev = area < 0.0;
        let mut bb = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        let mut include = |p: [f64; 2]| {
            if p[0].is_finite() && p[1].is_finite() {
                bb[0] = bb[0].min(p[0]);
                bb[1] = bb[1].min(p[1]);
                bb[2] = bb[2].max(p[0]);
                bb[3] = bb[3].max(p[1]);
            }
        };
        for (r_lo, r_hi) in view.seg_slices() {
            include(view.run_pt(r_lo));
            include(view.run_pt(r_hi));
            for d in 0..=2usize {
                if r_lo + d <= r_hi {
                    include(view.off_pt(r_lo + d));
                }
                if r_hi >= r_lo + d {
                    include(view.off_pt(r_hi - d));
                }
            }
        }
        if bb[0] <= bb[2] {
            let pad = 1e-4;
            view.ring_box = [bb[0] - pad, bb[1] - pad, bb[2] + pad, bb[3] + pad];
        }
        view
    }

    #[inline]
    fn d_fine_pt(&self, idx: usize) -> [f64; 2] {
        if idx == 0 {
            return self.raw[0];
        }
        let k = self.seg_ends.partition_point(|&end| end < idx);
        let seg_start = self.seg_ends[k - 1];
        let m = self.seg_ends[k] - seg_start;
        let j = idx - seg_start;
        lerp_pt(self.raw[k - 1], self.raw[k], j as f64 / m as f64)
    }

    #[inline]
    fn run_pt(&self, r: usize) -> [f64; 2] {
        self.d_fine_pt(self.start_idx + r)
    }

    #[inline]
    fn off_pt(&self, r: usize) -> [f64; 2] {
        let p0 = self.run_pt(r.saturating_sub(1));
        let p = self.run_pt(r);
        let p1 = self.run_pt((self.run_len - 1).min(r + 1));
        let tl = (p1[0] - p0[0]).hypot(p1[1] - p0[1]).max(1e-12);
        [
            p[0] - ((-(p1[1] - p0[1]) / tl) * self.v * self.w_strip),
            p[1] - (((p1[0] - p0[0]) / tl) * self.v * self.w_strip),
        ]
    }

    fn seg_slices(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        let start = self.start_idx;
        let end = self.start_idx + self.run_len - 1;
        let k_first = self.seg_ends.partition_point(|&e| e <= start).max(1);
        let k_last = self
            .seg_ends
            .partition_point(|&e| e < end)
            .min(self.seg_ends.len().saturating_sub(1));
        (k_first..=k_last).filter_map(move |k| {
            let s_lo = self.seg_ends[k - 1];
            let s_hi = self.seg_ends[k];
            let lo = s_lo.max(start);
            let hi = s_hi.min(end);
            (hi > lo).then_some((lo - start, hi - start))
        })
    }

    #[inline]
    fn orient(&self, p0: [f64; 2], p1: [f64; 2]) -> ([f64; 2], [f64; 2]) {
        if self.rev { (p1, p0) } else { (p0, p1) }
    }

    #[inline]
    fn edge_near(&self, p0: [f64; 2], p1: [f64; 2], px: f64, py: f64, thr: f64) -> bool {
        let (a, b) = self.orient(p0, p1);
        let sg = [a[0], a[1], b[0], b[1]];
        segment_within_threshold(&sg, px, py, thr)
    }

    #[inline]
    fn edge_ray(&self, p0: [f64; 2], p1: [f64; 2], px: f64, py: f64) -> bool {
        let ([ax, ay], [bx, by]) = self.orient(p0, p1);
        (ay > py) != (by > py) && px < ax + ((py - ay) * (bx - ax)) / (by - ay)
    }

    fn ring_is_near(&self, [px, py]: [f64; 2], thr: f64) -> bool {
        if self.run_len < 2 {
            return false;
        }
        let r_last = self.run_len - 1;
        if self.edge_near(self.run_pt(r_last), self.off_pt(r_last), px, py, thr)
            || self.edge_near(self.off_pt(0), self.run_pt(0), px, py, thr)
        {
            return true;
        }
        let check_interior_near = |i_lo: usize, i_hi: usize, is_off: bool| -> bool {
            let eval = |r: usize| {
                if is_off {
                    self.off_pt(r)
                } else {
                    self.run_pt(r)
                }
            };
            let p_lo = eval(i_lo);
            let p_hi = eval(i_hi);
            let span = (i_hi - i_lo) as f64;
            let bb = [
                p_lo[0].min(p_hi[0]),
                p_lo[1].min(p_hi[1]),
                p_lo[0].max(p_hi[0]),
                p_lo[1].max(p_hi[1]),
            ];
            let pad = thr + 1e-4 + block_near_pad(px, py, bb, thr);
            if px < bb[0] - pad || px > bb[2] + pad || py < bb[1] - pad || py > bb[3] + pad {
                return false;
            }
            let dx = p_hi[0] - p_lo[0];
            let dy = p_hi[1] - p_lo[1];
            let ll = dx * dx + dy * dy;
            let t_proj = if ll > 0.0 {
                (((px - p_lo[0]) * dx + (py - p_lo[1]) * dy) / ll).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let r_center = i_lo as i64 + (t_proj * span).round() as i64;
            let w_lo = (r_center - 4).max(i_lo as i64) as usize;
            let w_hi = (r_center + 4).min(i_hi as i64) as usize;
            for r in w_lo..w_hi {
                let hit = if is_off {
                    self.edge_near(self.off_pt(r + 1), self.off_pt(r), px, py, thr)
                } else {
                    self.edge_near(self.run_pt(r), self.run_pt(r + 1), px, py, thr)
                };
                if hit {
                    return true;
                }
            }
            false
        };
        for (r_lo, r_hi) in self.seg_slices() {
            if r_hi - r_lo <= 10 {
                for r in r_lo..r_hi {
                    if self.edge_near(self.run_pt(r), self.run_pt(r + 1), px, py, thr)
                        || self.edge_near(self.off_pt(r + 1), self.off_pt(r), px, py, thr)
                    {
                        return true;
                    }
                }
                continue;
            }
            // Boundary edges where tangent or previous segment endpoint may differ.
            for r in [r_lo, r_lo + 1, r_hi - 2, r_hi - 1] {
                if self.edge_near(self.run_pt(r), self.run_pt(r + 1), px, py, thr)
                    || self.edge_near(self.off_pt(r + 1), self.off_pt(r), px, py, thr)
                {
                    return true;
                }
            }
            let i_lo = r_lo + 2;
            let i_hi = r_hi - 2;
            if i_hi > i_lo
                && (check_interior_near(i_lo, i_hi, false) || check_interior_near(i_lo, i_hi, true))
            {
                return true;
            }
        }
        false
    }

    fn ring_inside(&self, [px, py]: [f64; 2]) -> bool {
        if self.run_len < 2
            || px < self.ring_box[0]
            || px > self.ring_box[2]
            || py < self.ring_box[1]
            || py > self.ring_box[3]
        {
            return false;
        }
        let r_last = self.run_len - 1;
        let mut inside = self.edge_ray(self.run_pt(r_last), self.off_pt(r_last), px, py)
            ^ self.edge_ray(self.off_pt(0), self.run_pt(0), px, py);
        let xor_interior = |i_lo: usize, i_hi: usize, is_off: bool| -> bool {
            let eval = |r: usize| {
                if is_off {
                    self.off_pt(r)
                } else {
                    self.run_pt(r)
                }
            };
            let p_lo = eval(i_lo);
            let p_hi = eval(i_hi);
            let pad = 1e-4;
            let x_min = p_lo[0].min(p_hi[0]);
            let x_max = p_lo[0].max(p_hi[0]);
            let y_min = p_lo[1].min(p_hi[1]);
            let y_max = p_lo[1].max(p_hi[1]);
            if px > x_max + pad || py < y_min - pad || py > y_max + pad {
                return false;
            }
            if px < x_min - pad {
                // Entire slice lies strictly to the right of `px`: XOR parity telescopes exactly.
                return (p_lo[1] > py) != (p_hi[1] > py);
            }
            let span = (i_hi - i_lo) as f64;
            let y_step = (y_max - y_min) / span;
            if y_step > 1e-12 {
                let lo_above = p_lo[1] > py;
                let hi_above = p_hi[1] > py;
                if lo_above == hi_above {
                    return false;
                }
                let mut lo = i_lo;
                let mut hi = i_hi;
                while hi - lo > 1 {
                    let mid = lo + (hi - lo) / 2;
                    if (eval(mid)[1] > py) == lo_above {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                let w_lo = lo.saturating_sub(4).max(i_lo);
                let w_hi = (hi + 4).min(i_hi);
                let mut acc = false;
                for r in w_lo..w_hi {
                    acc ^= if is_off {
                        self.edge_ray(self.off_pt(r + 1), self.off_pt(r), px, py)
                    } else {
                        self.edge_ray(self.run_pt(r), self.run_pt(r + 1), px, py)
                    };
                }
                return acc;
            }
            let mut acc = false;
            for r in i_lo..i_hi {
                acc ^= if is_off {
                    self.edge_ray(self.off_pt(r + 1), self.off_pt(r), px, py)
                } else {
                    self.edge_ray(self.run_pt(r), self.run_pt(r + 1), px, py)
                };
            }
            acc
        };
        for (r_lo, r_hi) in self.seg_slices() {
            if r_hi - r_lo <= 10 {
                for r in r_lo..r_hi {
                    inside ^= self.edge_ray(self.run_pt(r), self.run_pt(r + 1), px, py);
                    inside ^= self.edge_ray(self.off_pt(r + 1), self.off_pt(r), px, py);
                }
                continue;
            }
            for r in [r_lo, r_lo + 1, r_hi - 2, r_hi - 1] {
                inside ^= self.edge_ray(self.run_pt(r), self.run_pt(r + 1), px, py);
                inside ^= self.edge_ray(self.off_pt(r + 1), self.off_pt(r), px, py);
            }
            let i_lo = r_lo + 2;
            let i_hi = r_hi - 2;
            if i_hi > i_lo {
                inside ^= xor_interior(i_lo, i_hi, false);
                inside ^= xor_interior(i_lo, i_hi, true);
            }
        }
        inside
    }

    fn write_svg_ring(&self, out: &mut String) {
        let mut first = true;
        let mut emit = |[px, py]: [f64; 2]| {
            out.push(if first { 'M' } else { 'L' });
            first = false;
            push_pt(out, px, py);
        };
        if !self.rev {
            for r in 0..self.run_len {
                emit(self.run_pt(r));
            }
            for r in (0..self.run_len).rev() {
                emit(self.off_pt(r));
            }
        } else {
            for r in 0..self.run_len {
                emit(self.off_pt(r));
            }
            for r in (0..self.run_len).rev() {
                emit(self.run_pt(r));
            }
        }
        out.push('Z');
    }
}

fn for_each_strip_run(
    raw: &[[f64; 2]],
    e: f64,
    q_group: &FineQGroup,
    hit_thr: f64,
    mut on_run: impl FnMut(&[usize], usize, usize) -> bool,
) -> bool {
    if raw.len() < 2
        || !(e.is_finite() && e > 0.0 && hit_thr.is_finite() && hit_thr >= 0.0)
        || q_group.bbox[0] > q_group.bbox[2]
    {
        return false;
    }
    let mut seg_ends = Vec::<usize>::with_capacity(raw.len());
    seg_ends.push(0);
    let mut total_steps = 0usize;
    for k in 1..raw.len() {
        let a = raw[k - 1];
        let b = raw[k];
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let m = (len / e).ceil().max(1.0) as usize;
        total_steps += m;
        seg_ends.push(total_steps);
    }

    let q_box = q_group.bbox;
    let q_span = 3.0 * (q_box[0].abs().max(q_box[2].abs()) + q_box[1].abs().max(q_box[3].abs()));
    let mut prev1 = raw[0];
    let mut in_run = false;
    let mut run_start = 0usize;

    for k in 1..raw.len() {
        let a = raw[k - 1];
        let b = raw[k];
        let seg_start = seg_ends[k - 1];
        let seg_end = seg_ends[k];
        let m = seg_end - seg_start;
        let m_f = m as f64;

        let q_pad = hit_thr
            + 1e-6
            + 32.0
                * f64::EPSILON
                * (1.0
                    + a[0].abs().max(b[0].abs())
                    + a[1].abs().max(b[1].abs())
                    + q_span
                    + hit_thr);
        let seg_disjoint = a[0].max(b[0]) < q_box[0] - q_pad
            || a[0].min(b[0]) > q_box[2] + q_pad
            || a[1].max(b[1]) < q_box[1] - q_pad
            || a[1].min(b[1]) > q_box[3] + q_pad;
        if seg_disjoint {
            if in_run {
                in_run = false;
                if on_run(&seg_ends, run_start, seg_start + 1) {
                    return true;
                }
            }
            prev1 = lerp_pt(a, b, 1.0);
            continue;
        }

        for j in 1..=m {
            let idx = seg_start + j;
            let pt = lerp_pt(a, b, j as f64 / m_f);
            let mid = [0.5 * (prev1[0] + pt[0]), 0.5 * (prev1[1] + pt[1])];
            let is_hit = q_group.is_near(mid, hit_thr);
            if !in_run {
                if is_hit {
                    run_start = idx.saturating_sub(2);
                    in_run = true;
                }
            } else if !is_hit {
                in_run = false;
                if on_run(&seg_ends, run_start, idx) {
                    return true;
                }
            }
            prev1 = pt;
        }
    }
    if in_run && on_run(&seg_ends, run_start, total_steps) {
        return true;
    }
    false
}

fn any_fine_grid_overlaps_strip_run(
    polys: &[Vec<[f64; 2]>],
    e: f64,
    r1_grid: &GridNear,
    h: f64,
    ring: &StripRunView<'_>,
) -> bool {
    if !(e.is_finite() && e > 0.0 && h.is_finite()) || ring.ring_box[0] > ring.ring_box[2] {
        return false;
    }
    let ring_box = ring.ring_box;
    let ring_span =
        3.0 * (ring_box[0].abs().max(ring_box[2].abs()) + ring_box[1].abs().max(ring_box[3].abs()));
    let h_near = h.max(0.0);
    let r1_thr = h + 0.05;
    let test_pt = |pt: [f64; 2]| -> bool {
        pt[0].is_finite()
            && pt[1].is_finite()
            && !r1_grid.is_near(pt, r1_thr)
            && (ring.ring_inside(pt) || ring.ring_is_near(pt, h_near))
    };

    for p in polys {
        if p.is_empty() {
            continue;
        }
        if test_pt(p[0]) {
            return true;
        }
        for k in 1..p.len() {
            let a = p[k - 1];
            let b = p[k];
            if !(a[0].is_finite() && a[1].is_finite() && b[0].is_finite() && b[1].is_finite()) {
                continue;
            }
            let pad = h_near
                + 1e-6
                + 32.0
                    * f64::EPSILON
                    * (1.0
                        + a[0].abs().max(b[0].abs())
                        + a[1].abs().max(b[1].abs())
                        + ring_span
                        + h_near);
            let padded_box = [
                ring_box[0] - pad,
                ring_box[1] - pad,
                ring_box[2] + pad,
                ring_box[3] + pad,
            ];
            let Some([t0, t1]) = clip_seg_to_box(a, b, padded_box) else {
                continue;
            };
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            if !len.is_finite() {
                continue;
            }
            let m = (len / e).ceil().max(1.0) as usize;
            let m_f = m as f64;
            let j_lo = ((t0 * m_f).floor() as i64 - 1).clamp(1, m as i64) as usize;
            let j_hi = ((t1 * m_f).ceil() as i64 + 1).clamp(1, m as i64) as usize;
            for j in j_lo..=j_hi {
                if test_pt(lerp_pt(a, b, j as f64 / m_f)) {
                    return true;
                }
            }
        }
    }
    false
}

fn eval_lit_clips(
    layers: &[RawLayer],
    keys: &[String],
    lit: &HashSet<usize>,
    s_at: f64,
    fx: &[LineFx],
    stop_on_first: bool,
) -> (bool, HashMap<usize, Vec<[String; 3]>>) {
    let mut out = HashMap::<usize, Vec<[String; 3]>>::new();
    let dark_indices: Vec<usize> = layers
        .iter()
        .enumerate()
        .filter_map(|(i, m)| (!lit.contains(&i) && !m.ghost && m.k != "solid").then_some(i))
        .collect();
    if lit.is_empty() || dark_indices.is_empty() {
        return (false, out);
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

    let side_through = |p_polys: &[Vec<[f64; 2]>],
                        m_polys: &[Vec<[f64; 2]>],
                        h: f64,
                        li: usize,
                        mi: usize,
                        shut: bool|
     -> Option<i8> {
        let side = eval_side_on_posed_fine_grid(p_polys, 0.1, None, m_polys, h, shut);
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
            let m_moved: Vec<Vec<[f64; 2]>> = m_polys
                .iter()
                .map(|q| q.iter().map(|&p| qm.transform_point(p, m_fit)).collect())
                .collect();
            let now =
                eval_side_on_posed_fine_grid(p_polys, 0.1, Some((ql, l_fit)), &m_moved, h, shut);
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
    let bboxes_overlap = |lb: [f64; 4], mb: [f64; 4], pad: f64| -> bool {
        if !pad.is_finite() {
            return true;
        }
        !(lb[0] > mb[2] + pad || mb[0] > lb[2] + pad || lb[1] > mb[3] + pad || mb[1] > lb[3] + pad)
    };

    let mut sorted_lit: Vec<usize> = lit
        .iter()
        .copied()
        .filter(|&li| {
            let l = &layers[li];
            l.k != "solid" && !l.d.is_empty()
        })
        .collect();
    if sorted_lit.is_empty() {
        return (false, out);
    }
    sorted_lit.sort_unstable();

    const MAX_CACHED_LIT_VERTICES: usize = 32_768;
    struct PreparedLitMeta<'a> {
        li: usize,
        tf: &'a str,
        h: f64,
        lb: [f64; 4],
        cached_polys: Option<(Vec<Vec<[f64; 2]>>, Vec<std::ops::Range<usize>>)>,
    }

    let mut lit_tfs = HashSet::<&str>::new();
    let mut cached_lit_verts = 0usize;
    let prepared_lit: Vec<PreparedLitMeta<'_>> = sorted_lit
        .into_iter()
        .filter_map(|li| {
            let l = &layers[li];
            let (polys, m_groups) = flatten_grouped_strict(&l.d)?;
            if polys.is_empty() || !polys_within_lit_clip_bounds(&polys, 0.1) {
                return None;
            }
            let lb = poly_box(&polys);
            if lb[0] > lb[2] {
                return None;
            }
            let h = s_at / l.sc.unwrap_or(1.0) * 0.5;
            if !(h.is_finite() && h >= 0.0 && h <= MAX_LIT_CLIP_COORD) {
                return None;
            }
            let tf = l.tf.as_deref().unwrap_or("");
            lit_tfs.insert(tf);
            let verts: usize = polys.iter().map(Vec::len).sum();
            let cached_polys = if cached_lit_verts.saturating_add(verts) <= MAX_CACHED_LIT_VERTICES
            {
                cached_lit_verts += verts;
                Some((polys, m_groups))
            } else {
                None
            };
            Some(PreparedLitMeta {
                li,
                tf,
                h,
                lb,
                cached_polys,
            })
        })
        .collect();
    if prepared_lit.is_empty() {
        return (false, out);
    }

    // Stream one dark layer `mi` at a time so neither flattened dark polylines nor spatial grids
    // accumulate across dark layers, while preserving ascending `mi` clip order per light layer.
    let mut cand_lits = Vec::<usize>::new();
    for mi in dark_indices {
        let m = &layers[mi];
        if m.d.is_empty() {
            continue;
        }
        let m_tf = m.tf.as_deref().unwrap_or("");
        if !lit_tfs.contains(m_tf) {
            continue;
        }
        let w_strip = s_at / m.sc.unwrap_or(1.0) + 0.5;
        if !(w_strip.is_finite() && w_strip >= 0.0 && w_strip <= MAX_LIT_CLIP_COORD) {
            continue;
        }
        let Some((dm_polys, _)) = flatten_grouped_strict(&m.d) else {
            continue;
        };
        if dm_polys.is_empty() || !polys_within_lit_clip_bounds(&dm_polys, 0.25) {
            continue;
        }
        let mb = poly_box(&dm_polys);
        if mb[0] > mb[2] {
            continue;
        }

        cand_lits.clear();
        for (idx, pl) in prepared_lit.iter().enumerate() {
            if pl.tf == m_tf && bboxes_overlap(pl.lb, mb, pl.h + 0.05) {
                cand_lits.push(idx);
            }
        }
        if cand_lits.is_empty() {
            continue;
        }

        let dm_grid = GridNear::new(&dm_polys);
        let dm_shut = is_closed_path(&m.d);
        let dm_seg = if dm_shut { None } else { straight_seg(&m.d) };

        for &pl_idx in &cand_lits {
            let pl = &prepared_lit[pl_idx];
            let li = pl.li;
            let l = &layers[li];
            let h = pl.h;
            let owned_grouped;
            let (pl_polys, pl_groups): (&[Vec<[f64; 2]>], &[std::ops::Range<usize>]) =
                if let Some((ref cached_p, ref cached_g)) = pl.cached_polys {
                    (cached_p.as_slice(), cached_g.as_slice())
                } else {
                    let Some(g) = flatten_grouped_strict(&l.d) else {
                        continue;
                    };
                    owned_grouped = g;
                    (owned_grouped.0.as_slice(), owned_grouped.1.as_slice())
                };
            if pl_polys.is_empty()
                || !any_fine_grid_near(pl_polys, 0.1, &dm_polys, &dm_grid, h + 0.02)
            {
                continue;
            }

            if dm_shut || dm_seg.is_some() {
                if let Some(v) = side_through(pl_polys, &dm_polys, h, li, mi, dm_shut) {
                    if stop_on_first {
                        return (true, out);
                    }
                    if dm_shut {
                        out.entry(li).or_default().push([
                            keys[mi].clone(),
                            if v > 0 { "in" } else { "out" }.to_string(),
                            String::new(),
                        ]);
                        continue;
                    }
                    let [[ax, ay], [bx, by]] = dm_seg.unwrap();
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
                    out.entry(li)
                        .or_default()
                        .push([keys[mi].clone(), "side".to_string(), d_side]);
                    continue;
                }
            }

            let mut strips = String::new();
            for group in pl_groups {
                let q_polys = &pl_polys[group.clone()];
                if q_polys.is_empty()
                    || !any_fine_grid_near(q_polys, 0.1, &dm_polys, &dm_grid, h + 0.02)
                {
                    continue;
                }
                let q_group = FineQGroup::new(q_polys, 0.1);
                let strip_hit_thr = 2.0 * h + 0.3;
                for raw in &dm_polys {
                    let r1 = std::slice::from_ref(raw);
                    let r1_grid = GridNear::new(r1);
                    if !any_fine_grid_near(q_polys, 0.1, r1, &r1_grid, h + 0.02) {
                        continue;
                    }
                    let Some(v) = side_through(q_polys, r1, h, li, mi, false) else {
                        continue;
                    };
                    let hit_first =
                        for_each_strip_run(raw, 0.25, &q_group, strip_hit_thr, |seg_ends, s, e| {
                            let ring = StripRunView::new(raw, seg_ends, s, e, v, w_strip);
                            let overlaps_other =
                                any_fine_grid_overlaps_strip_run(pl_polys, 0.1, &r1_grid, h, &ring);
                            if !overlaps_other {
                                if stop_on_first {
                                    return true;
                                }
                                ring.write_svg_ring(&mut strips);
                            }
                            false
                        });
                    if hit_first {
                        return (true, out);
                    }
                }
            }
            if !strips.is_empty() {
                out.entry(li)
                    .or_default()
                    .push([keys[mi].clone(), "strip".to_string(), strips]);
            }
        }
    }
    (!out.is_empty(), out)
}

/// Direct port of `kit.mjs::litClips`.
fn compute_lit_clips(
    layers: &[RawLayer],
    keys: &[String],
    lit: &HashSet<usize>,
    s_at: f64,
    fx: &[LineFx],
) -> HashMap<usize, Vec<[String; 3]>> {
    eval_lit_clips(layers, keys, lit, s_at, fx, false).1
}

fn has_any_lit_clip(
    layers: &[RawLayer],
    keys: &[String],
    lit: &HashSet<usize>,
    s_at: f64,
    fx: &[LineFx],
) -> bool {
    eval_lit_clips(layers, keys, lit, s_at, fx, true).0
}

// ---- Top-level snapshot preparation (`kit.mjs::render`) ----------------------------------------

fn fx_has_non_unit_scale(f: &LineFx) -> bool {
    match f.t.as_str() {
        "turn" | "leaf" => true,
        "from" => {
            f.gx.as_ref()
                .and_then(|v| v.first())
                .is_some_and(|&v| v != 1.0)
                || f.gy
                    .as_ref()
                    .and_then(|v| v.first())
                    .is_some_and(|&v| v != 1.0)
        }
        "keys" => {
            f.gx.as_ref().is_some_and(|vs| vs.iter().any(|&v| v != 1.0))
                || f.gy.as_ref().is_some_and(|vs| vs.iter().any(|&v| v != 1.0))
        }
        _ => false,
    }
}

fn fx_scales_layer(fx: &[LineFx], key: &str) -> bool {
    fx.iter().any(|f| {
        if !fx_has_non_unit_scale(f) {
            return false;
        }
        match &f.on {
            None => true,
            Some(groups) => groups
                .iter()
                .flat_map(|g| g.iter())
                .any(|n| n == "all" || n == key),
        }
    })
}

#[allow(clippy::too_many_arguments)]
fn prepare_snap_with_hash(
    record_hash: Option<u64>,
    recipe: &IconRecipe,
    fx: &[LineFx],
    geo_fx: &[LineFx],
    s_stroke: f64,
    s_geo: f64,
    variant: Variant,
    shape: LineShape,
) -> PreparedSnap {
    let shape = shape.normalized();
    let style = style_at(shape);
    let style_ref = style.as_ref();
    let mut memo = PrepMemo::default();

    let whole_fit = match record_hash {
        Some(rh) => {
            let wf_key = WholeFitCacheKey {
                record_hash: rh,
                geo_bits: s_geo.to_bits(),
                shape_bits: shape.cache_bits(),
            };
            if let Some(cached) = lookup_whole_fit_cached(wf_key) {
                cached
            } else {
                let computed = fit_of_whole(recipe, s_geo, style_ref, &mut memo);
                store_whole_fit_cached(wf_key, computed);
                computed
            }
        }
        None => fit_of_whole(recipe, s_geo, style_ref, &mut memo),
    };
    let (s_eff, at_eff) = match whole_fit {
        Some(f) => (s_stroke / f.k, s_geo / f.k),
        None => (s_stroke, s_geo),
    };

    let fill = variant == Variant::Fill;
    let duo = variant == Variant::SolidTint;
    let two = variant == Variant::LineDuo;

    let base_layers = match record_hash {
        Some(rh) => {
            let bl_key = BaseLayersCacheKey {
                record_hash: rh,
                s_bits: at_eff.to_bits(),
                fill,
                shape_bits: shape.cache_bits(),
            };
            if let Some(cached) = lookup_base_layers_cached(bl_key) {
                cached
            } else {
                let computed = layers_of_unfitted(recipe, at_eff, fill, style_ref, &mut memo);
                store_base_layers_cached(bl_key, Rc::clone(&computed));
                computed
            }
        }
        None => layers_of_unfitted(recipe, at_eff, fill, style_ref, &mut memo),
    };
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
        layers_of_unfitted(recipe, at_eff, true, style_ref, &mut memo)
            .iter()
            .filter(|l| l.only.as_deref() == Some("fill") && l.k == "shell")
            .cloned()
            .collect()
    } else {
        Vec::new()
    };

    let (tinted_base, tinted_extra): (HashSet<usize>, Vec<RawLayer>) = if duo {
        let base_len = base_layers.len();
        let mut combined = Vec::with_capacity(base_len + extra_fill_shells.len());
        combined.extend(base_layers.iter().cloned());
        combined.extend(extra_fill_shells.iter().cloned());
        let all_tinted = tint_of(recipe, &combined);
        let base_set: HashSet<usize> = all_tinted
            .iter()
            .copied()
            .filter(|&idx| idx < base_len)
            .collect();
        let extra_vec: Vec<RawLayer> = extra_fill_shells
            .into_iter()
            .enumerate()
            .filter_map(|(i, l)| all_tinted.contains(&(base_len + i)).then_some(l))
            .collect();
        (base_set, extra_vec)
    } else {
        (HashSet::new(), Vec::new())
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
            base_layers
                .iter()
                .filter(|l| l.on.is_none())
                .cloned()
                .collect()
        } else {
            base_layers.to_vec()
        };
        Some(ink_box_of(&for_box, s_eff, None, None))
    } else {
        None
    };

    let gap_wide = gap_of(s_eff, style_ref);
    let has_near = style_ref.is_some_and(|st| st.space.near > 0.0);

    let solid_form = |l: &RawLayer| l.k == "solid" || (l.k == "shell" && fill);

    let d0_list: Vec<String> = base_layers
        .iter()
        .enumerate()
        .map(|(i, l)| {
            if join_miter && !l.trim {
                let has_geo_scale = fx_scales_layer(geo_fx, &keys[i]);
                cut_points(
                    &drop_empty(&l.d, l.exact_d, has_geo_scale),
                    point_deg,
                    l.exact_d,
                    has_geo_scale,
                )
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
        let flat_box = if l.tf.is_some() { None } else { ink_box_flat };
        let flat_arc_meta =
            if cap_flat && !l.cap_butt && !filled && fx_scales_layer(geo_fx, &keys[i]) {
                Some(FlatArcMeta {
                    free_ends: free_ends[i].clone(),
                    ink_box: flat_box,
                })
            } else {
                None
            };
        let d_main = if cap_flat && !l.cap_butt && !filled {
            flat_ends(d0, &free_ends[i], s_eff * 0.5 / sc, 0.0, flat_box)
        } else {
            d0.clone()
        };
        let main_level_clips = if !l.cap_butt && !filled {
            level_clips(l, s_eff, 0.0, &free_ends[i], style_ref)
        } else {
            Vec::new()
        };

        // Precompute default clear-band geometry and sparse per-back-layer overrides
        // (overrides only exist when `space < 1.0` shifts `band_gap` below `gap_wide`).
        let default_band_extra = 2.0 * gap_wide;
        let mut default_band_d = None;
        let mut default_band_clips = Vec::<String>::new();
        let mut band_overrides = HashMap::<usize, (Option<Rc<str>>, f64, Vec<String>)>::new();
        if (l.gap || l.occ) && l.cut_d.is_none() && l.cut.is_none() {
            let band_filled = if l.occ { true } else { filled };
            if cap_flat && !l.cap_butt && !band_filled {
                default_band_d = Some(flat_ends(
                    d0,
                    &free_ends[i],
                    s_eff * 0.5 / sc,
                    gap_wide / sc,
                    if l.tf.is_some() { None } else { ink_box_flat },
                ));
            }
            if !l.cap_butt && !band_filled {
                default_band_clips = level_clips(l, s_eff, gap_wide, &free_ends[i], style_ref);
            }
            if has_near && l.tf.is_none() && !l.d.is_empty() {
                let m_polys = flatten(&l.d);
                if !m_polys.is_empty() {
                    let m_accel = AccelPolys::new(&m_polys);
                    let m_shut = l.occ.then(|| {
                        m_polys
                            .iter()
                            .filter(|q| !q.is_empty())
                            .map(|q| {
                                let mut c = q.clone();
                                c.push(q[0]);
                                c
                            })
                            .collect::<Vec<Vec<[f64; 2]>>>()
                    });
                    let mut flat_by_extra = HashMap::<u64, Rc<str>>::new();
                    for back_i in 0..i {
                        if parts[back_i] == parts[i] {
                            continue;
                        }
                        let back_l = &base_layers[back_i];
                        if back_l.tf.is_some() || back_l.d.is_empty() {
                            continue;
                        }
                        let l_pts = sample_of(&back_l.d);
                        if l_pts.is_empty() {
                            continue;
                        }
                        let r = (if back_l.k == "solid" {
                            0.0
                        } else {
                            s_eff * 0.5
                        }) + (if l.k == "solid" { 0.0 } else { s_eff * 0.5 });
                        let clear = l_pts
                            .iter()
                            .map(|&p| m_accel.distance(p))
                            .fold(f64::INFINITY, f64::min)
                            - r;
                        if !(clear > 0.5 && clear < gap_wide) {
                            continue;
                        }
                        if m_shut.as_ref().is_some_and(|shut| inside(l_pts[0], shut)) {
                            continue;
                        }
                        let band_gap = clear - 0.01;
                        if (band_gap - gap_wide).abs() <= 1e-12 {
                            continue;
                        }
                        let extra = 2.0 * band_gap;
                        let d_band = if cap_flat && !l.cap_butt && !band_filled {
                            let entry = flat_by_extra.entry(extra.to_bits()).or_insert_with(|| {
                                Rc::<str>::from(flat_ends(
                                    d0,
                                    &free_ends[i],
                                    s_eff * 0.5 / sc,
                                    extra * 0.5 / sc,
                                    if l.tf.is_some() { None } else { ink_box_flat },
                                ))
                            });
                            Some(Rc::clone(entry))
                        } else {
                            None
                        };
                        let b_clips = if !l.cap_butt && !band_filled {
                            level_clips(l, s_eff, extra * 0.5, &free_ends[i], style_ref)
                        } else {
                            Vec::new()
                        };
                        band_overrides.insert(back_i, (d_band, extra, b_clips));
                    }
                }
            }
        }

        prepared_layers.push(PreparedLayer {
            raw_d: l.d.clone(),
            d0: d0.clone(),
            d: d_main,
            flat_arc_meta,
            default_band_extra,
            default_band_d,
            default_band_clips,
            band_overrides,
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
            cut: l.cut.as_ref().map(|c| {
                let inked = if cap_flat && style_ref.is_some_and(|st| st.join_miter) {
                    Some(flat_ends(d0, &free_ends[i], s_eff * 0.5, 0.0, ink_box_flat))
                } else {
                    None
                };
                drawn_cut(d0, c, inked.as_deref(), style_ref)
            }),
            fit_by: l.fit_by,
            level_clips: main_level_clips,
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
        if let Some(shift) = compute_spaced_shift_memo(recipe, at_eff, style_ref, &mut memo) {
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

/// Evaluates whether `(recipe, fx, s_stroke, s_geo, variant, shape)` emits an SVG `<mask>`
/// without constructing render-only per-layer path buffers (`d0`, `flat_ends`, `level_clips`,
/// `d_band_cache`, or `prepared_areas`).
pub(crate) fn probe_snap_uses_mask(
    recipe: &IconRecipe,
    fx: &[LineFx],
    _s_stroke: f64,
    s_geo: f64,
    variant: Variant,
    shape: LineShape,
    distinct_badge_ink: Option<bool>,
) -> bool {
    let shape = shape.normalized();
    let style = style_at(shape);
    let style_ref = style.as_ref();
    let mut memo = PrepMemo::default();

    let whole_fit = fit_of_whole(recipe, s_geo, style_ref, &mut memo);
    let at_eff = match whole_fit {
        Some(f) => s_geo / f.k,
        None => s_geo,
    };

    let fill = variant == Variant::Fill;
    let duo = variant == Variant::SolidTint;
    let two = variant == Variant::LineDuo;

    let base_layers = layers_of_unfitted(recipe, at_eff, fill, style_ref, &mut memo);
    if base_layers.len() < 2 {
        return false;
    }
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
    let by_name: HashMap<&str, usize> = keys
        .iter()
        .enumerate()
        .filter(|(_, k)| !k.bytes().all(|b| b.is_ascii_digit()))
        .map(|(i, k)| (k.as_str(), i))
        .collect();

    let raw_has_fill_depth = |j: usize, target_i: usize| -> bool {
        let mut d = 0usize;
        let mut cur = &base_layers[j];
        while let Some(on) = cur.on.as_deref() {
            if d >= 8 {
                break;
            }
            d += 1;
            let Some(&next_idx) = by_name.get(on) else {
                break;
            };
            if next_idx == target_i {
                return true;
            }
            cur = &base_layers[next_idx];
        }
        false
    };
    let is_skipped = |i: usize, l: &RawLayer| -> bool {
        fill && (l.through
            || l.on
                .as_deref()
                .and_then(|on| by_name.get(on))
                .is_some_and(|&hi| {
                    let crosses_badge = (keys[i] == "badge") != (keys[hi] == "badge");
                    if !crosses_badge {
                        true
                    } else {
                        distinct_badge_ink == Some(false)
                    }
                }))
    };

    for (i, l) in base_layers.iter().enumerate() {
        if is_skipped(i, l) {
            continue;
        }
        for (offset, m) in base_layers[i + 1..].iter().enumerate() {
            let j = i + 1 + offset;
            if fill && raw_has_fill_depth(j, i) {
                return true;
            }
            if parts[j] != parts[i] && (m.cut_d.is_some() || m.cut.is_some() || m.gap || m.occ) {
                return true;
            }
        }
    }

    if duo {
        let extra_fill_shells: Vec<RawLayer> =
            layers_of_unfitted(recipe, at_eff, true, style_ref, &mut memo)
                .iter()
                .filter(|l| l.only.as_deref() == Some("fill") && l.k == "shell")
                .cloned()
                .collect();
        let base_len = base_layers.len();
        let mut combined = Vec::with_capacity(base_len + extra_fill_shells.len());
        combined.extend(base_layers.iter().cloned());
        combined.extend(extra_fill_shells);
        let all_tinted = tint_of(recipe, &combined);
        for (i, l) in base_layers.iter().enumerate() {
            if is_skipped(i, l) || !all_tinted.contains(&i) {
                continue;
            }
            if base_layers[i + 1..]
                .iter()
                .any(|m| m.on.as_deref() == Some(keys[i].as_str()) && m.k != "line")
            {
                return true;
            }
        }
    }

    if two {
        let lit_set = light_of(recipe, &base_layers);
        if !lit_set.is_empty() && has_any_lit_clip(&base_layers, &keys, &lit_set, at_eff, fx) {
            return true;
        }
    }

    false
}

#[cfg(test)]
mod cache_tests {
    use super::*;
    use crate::line::{IconStyle, render_record_json};

    #[test]
    fn snap_cache_evicts_full_batch_of_64_on_cap_overflow() {
        SNAP_CACHE.with(|cell| {
            let mut g = cell.borrow_mut();
            g.entries.clear();
            g.total_bytes = 0;
            g.tick = 0;
        });

        let rec = r#"{
            "recipe": {
                "sk": [2.0],
                "o_round": {
                    "layers": [
                        { "k": "line", "n": "main", "d": "M4 12H20" }
                    ]
                },
                "f_round": { "layers": [] }
            }
        }"#;
        let render_w = |w: f32| {
            let style = IconStyle {
                stroke_width: w,
                ..IconStyle::default()
            };
            let svg = render_record_json(rec, style, None);
            assert!(svg.contains("<svg"));
        };

        for i in 0..SNAP_CACHE_CAP {
            render_w(1.0 + i as f32 * 0.001);
        }
        // Refresh the very first key so it becomes the most recently used entry.
        render_w(1.0);
        let len_at_cap = SNAP_CACHE.with(|cell| cell.borrow().entries.len());
        assert_eq!(len_at_cap, SNAP_CACHE_CAP);

        // One more distinct key triggers a batch eviction of 64 entries (`SNAP_CACHE_CAP - 64 + 1`).
        render_w(10.0);
        let len_after_evict = SNAP_CACHE.with(|cell| cell.borrow().entries.len());
        assert_eq!(len_after_evict, SNAP_CACHE_CAP - 64 + 1);

        // Next 63 distinct inserts fill back up to `SNAP_CACHE_CAP` without re-evicting.
        for i in 1..=63 {
            render_w(10.0 + i as f32 * 0.001);
        }
        let len_after_refill = SNAP_CACHE.with(|cell| cell.borrow().entries.len());
        assert_eq!(len_after_refill, SNAP_CACHE_CAP);

        // Recently refreshed `1.0` entry must still be present in the cache.
        let tick_before = SNAP_CACHE.with(|cell| cell.borrow().tick);
        render_w(1.0);
        let (len_after_hit, tick_after) = SNAP_CACHE.with(|cell| {
            let g = cell.borrow();
            (g.entries.len(), g.tick)
        });
        assert_eq!(len_after_hit, SNAP_CACHE_CAP);
        assert_eq!(tick_after, tick_before + 1);
    }

    #[test]
    fn segment_within_threshold_does_not_false_reject_at_float_boundary() {
        let seg = [
            2.0,
            0.499_999_999_999_999_94,
            18.0,
            0.499_999_999_999_999_94,
        ];
        assert!(segment_within_threshold(&seg, 10.0, 1.52, 1.02));
        assert!(segment_within_threshold(&seg, 10.0, 1.51, 1.02));
        assert!(!segment_within_threshold(&seg, 10.0, 1.53, 1.02));
    }
}
