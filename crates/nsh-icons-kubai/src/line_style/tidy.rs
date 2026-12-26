//! Clean cut tidying for line variants (`styles/line/tidy.mjs`).

use std::collections::VecDeque;
use std::f64::consts::PI;

use crate::svg_path::push_num;

use super::{
    ActiveStyle, CornerCfg, band_cap, clear_of, gap_of,
    geom::{
        AccelPolys, PathSeg, RawLayer, append_seg_capsule_interval, flatten, parse_path, seg_at,
        seg_piece, segs_of_normalized, trim_for_badge,
    },
};

pub(crate) const HOOK: f64 = 2.0;
pub(crate) const SCRAP: f64 = 3.0;
const EASE: f64 = 0.7;

#[derive(Clone, Copy, Debug)]
pub(crate) struct TidyOpts {
    pub hook: f64,
    pub scrap: f64,
    pub styled: bool,
}

impl Default for TidyOpts {
    fn default() -> Self {
        Self {
            hook: HOOK,
            scrap: SCRAP,
            styled: false,
        }
    }
}

fn ease_of(cfg: &CornerCfg) -> f64 {
    if cfg.max == 0.0 {
        1.0
    } else {
        (8.0 * (1.0 - cfg.scale)).min(1.0)
    }
}

fn dist(p: [f64; 2], q: [f64; 2]) -> f64 {
    (p[0] - q[0]).hypot(p[1] - q[1])
}

fn seg_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let l2 = dx * dx + dy * dy;
    let denom = if l2 != 0.0 { l2 } else { 1.0 };
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / denom).clamp(0.0, 1.0);
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

fn box_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let l = dx.hypot(dy).max(1e-12);
    let t = ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l;
    let perp = ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / l;
    let par = (t - l * 0.5).abs() - l * 0.5;
    perp.max(par)
}

fn butt_dist(p: [f64; 2], polys: &[Vec<[f64; 2]>], e: f64) -> f64 {
    let mut best = f64::INFINITY;
    for q in polys {
        for k in 1..q.len() {
            let a = q[k - 1];
            let b = q[k];
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            let l = dx.hypot(dy).max(1e-12);
            let t = ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l;
            if (k == 1 && t < e) || (k + 1 == q.len() && t > l - e) {
                continue;
            }
            let u = t.clamp(0.0, l);
            best = best.min((p[0] - a[0] - (u * dx) / l).hypot(p[1] - a[1] - (u * dy) / l));
        }
    }
    best
}

fn ends_of(d: &str) -> Vec<[f64; 2]> {
    let mut ends = Vec::new();
    let mut start: Option<[f64; 2]> = None;
    let mut last = [0.0_f64, 0.0_f64];
    for cmd in parse_path(d) {
        if cmd.c == b'M' {
            if let Some(s) = start {
                ends.push(s);
                ends.push(last);
            }
            let pt = [cmd.a[0], cmd.a[1]];
            start = Some(pt);
            last = pt;
        } else if cmd.c == b'Z' {
            start = None;
        } else {
            last = cmd.end_xy();
        }
    }
    if let Some(s) = start {
        ends.push(s);
        ends.push(last);
    }
    ends
}

enum FrontMask {
    Cut {
        a: [f64; 2],
        b: [f64; 2],
        half_w: f64,
        square: bool,
    },
    Band {
        polys: Vec<Vec<[f64; 2]>>,
        accel: AccelPolys,
        shut_accel: Option<AccelPolys>,
        w: f64,
        butt_line: bool,
    },
}

impl FrontMask {
    fn is_cut(&self) -> bool {
        matches!(self, Self::Cut { .. })
    }

    fn bounds(&self) -> Option<[f64; 4]> {
        match self {
            Self::Cut {
                a,
                b,
                half_w,
                square,
            } => {
                if !(a[0].is_finite()
                    && a[1].is_finite()
                    && b[0].is_finite()
                    && b[1].is_finite()
                    && half_w.is_finite())
                {
                    return None;
                }
                let pad = if *square {
                    half_w.max(0.0) * std::f64::consts::SQRT_2
                } else {
                    half_w.max(0.0)
                };
                Some([
                    a[0].min(b[0]) - pad,
                    a[1].min(b[1]) - pad,
                    a[0].max(b[0]) + pad,
                    a[1].max(b[1]) + pad,
                ])
            }
            Self::Band { accel, w, .. } => {
                let b = accel.bounds()?;
                if !w.is_finite() {
                    return None;
                }
                let pad = w.max(0.0);
                Some([b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad])
            }
        }
    }

    fn line_fully_hidden(&self, a: [f64; 2], b: [f64; 2], cap: f64) -> bool {
        match self {
            Self::Cut { .. } => {
                let pad = cap + 1e-9;
                self.test(a, pad) && self.test(b, pad)
            }
            Self::Band {
                polys,
                w,
                butt_line,
                ..
            } => {
                let lim = *w - cap - 1e-9;
                if *butt_line || !lim.is_finite() || !(lim > 0.0) {
                    return false;
                }
                for q in polys {
                    for pair in q.windows(2) {
                        if seg_dist(a, pair[0], pair[1]) < lim
                            && seg_dist(b, pair[0], pair[1]) < lim
                        {
                            return true;
                        }
                    }
                }
                false
            }
        }
    }

    fn test(&self, p: [f64; 2], e: f64) -> bool {
        match self {
            Self::Cut {
                a,
                b,
                half_w,
                square,
            } => {
                let d = if *square {
                    box_dist(p, *a, *b)
                } else {
                    seg_dist(p, *a, *b)
                };
                d < half_w - e
            }
            Self::Band {
                polys,
                accel,
                shut_accel,
                w,
                butt_line,
            } => {
                if let Some(shut) = shut_accel
                    && shut.inside(p)
                {
                    return -accel.distance(p) < w - e;
                }
                let far = if *butt_line {
                    butt_dist(p, polys, e)
                } else {
                    accel.distance(p)
                };
                far < w - e
            }
        }
    }
}

/// Direct port of `tidy.mjs::tidy(...).draw`.
pub(crate) fn tidy_layers(
    layers: Vec<RawLayer>,
    s: f64,
    variant_is_fill: bool,
    style: Option<&ActiveStyle>,
    opts: TidyOpts,
) -> Vec<RawLayer> {
    if variant_is_fill {
        return layers;
    }
    let h = s * 0.5;
    let gap = gap_of(s, style);
    let clear = s + gap;
    let apart = s + clear_of(s, style);
    let flat = style.is_some_and(|st| st.cap_flat);
    let square = band_cap(style) == "square";
    let miter = style
        .filter(|st| st.join_miter)
        .map(|st| st.miter_limit)
        .unwrap_or(0.0);

    let mut mark_d = String::new();
    let mut has_marks = false;
    for l in &layers {
        if l.part.as_deref() == Some("badge") && l.tf.is_none() {
            has_marks = true;
            mark_d.push_str(l.edge.as_deref().unwrap_or(&l.d));
        }
    }
    let mark_ink = if has_marks {
        AccelPolys::new(&flatten(&mark_d))
    } else {
        AccelPolys::default()
    };

    let mut out = Vec::with_capacity(layers.len());
    for i in 0..layers.len() {
        let l = &layers[i];
        if l.d.is_empty() {
            continue;
        }
        if l.part.as_deref() == Some("badge")
            || l.tf.is_some()
            || l.sc.is_some()
            || (l.k != "line" && l.k != "shell")
        {
            out.push(l.clone());
            continue;
        }

        if has_marks
            && !mark_ink.is_empty()
            && trim_for_badge(&l.d, &|p| mark_ink.distance(p) < clear, 2.5, 1.5).is_some()
        {
            let own = ends_of(&l.d);
            let cut_ends = |d_cand: &str| -> Vec<[f64; 2]> {
                ends_of(d_cand)
                    .into_iter()
                    .filter(|p| !own.iter().any(|q| dist(*p, *q) < 0.05))
                    .collect()
            };
            let is_tight = |d_cand: &str| -> bool {
                let ce = cut_ends(d_cand);
                for j in 0..ce.len() {
                    for k in (j + 1)..ce.len() {
                        if dist(ce[j], ce[k]) < apart {
                            return true;
                        }
                    }
                }
                false
            };
            let do_trim = |extra: f64| -> Option<String> {
                let rad = (clear + extra).max(0.0);
                let mask_box = mark_ink.bounds().map(|b| {
                    let pad = rad + 0.1;
                    [b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad]
                });
                let line_spans = |a: [f64; 2], b: [f64; 2], ease_pad: f64| -> Vec<[f64; 2]> {
                    let dist_lim = rad + ease_pad;
                    let box_pad = rad + 0.1 + ease_pad;
                    let mut out = Vec::new();
                    mark_ink.for_each_seg_near_line(a, b, dist_lim, box_pad, |exp| {
                        if let Some(span) = clip_line_to_box(a, b, exp) {
                            out.push(span);
                        }
                    });
                    merge_param_spans(out)
                };
                let box_overlaps = |qbox: [f64; 4], ease_pad: f64| -> bool {
                    mark_ink.any_seg_box_overlaps(qbox, rad + ease_pad + 1e-9)
                };
                let box_covered = |qbox: [f64; 4], _ease_pad: f64| -> bool {
                    let lim = rad - 1e-9;
                    lim > 0.0 && mark_ink.any_seg_box_contains(qbox, lim)
                };
                let badge_uniform_seg = |sg: &PathSeg, l: f64, ease_pad: f64| -> Option<bool> {
                    if let PathSeg::Line { a, b } = *sg {
                        if mark_ink.seg_distance(a, b) >= rad + ease_pad {
                            return Some(false);
                        }
                        let mid = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
                        let half = 0.5 * l;
                        if mark_ink.distance(mid) + half < rad - 1e-9 {
                            return Some(true);
                        }
                    }
                    None
                };
                let line_intervals = |a: [f64; 2], b: [f64; 2]| -> LineIntervals {
                    let mut hid_in = Vec::new();
                    let mut hid_out = Vec::new();
                    mark_ink.append_line_capsule_intervals(a, b, rad, &mut hid_in, &mut hid_out);
                    let hid_in = merge_param_spans(hid_in);
                    let hid_out = merge_param_spans(hid_out);
                    LineIntervals {
                        full_in: hid_in.clone(),
                        full_out: hid_out.clone(),
                        hid_in,
                        hid_out,
                    }
                };
                tidy_runs(
                    &l.d,
                    &|p, _| mark_ink.distance(p) < clear + extra,
                    TidyRunParams {
                        hook: opts.hook,
                        scrap: opts.scrap,
                        styled: opts.styled,
                        ext: 0.0,
                        cap: 1.0,
                        always: true,
                        cut: None,
                        miter: 0.0,
                        flat: false,
                        style,
                        mask_box,
                        line_spans: Some(&line_spans),
                        line_intervals: Some(&line_intervals),
                        box_overlaps: Some(&box_overlaps),
                        box_covered: Some(&box_covered),
                        uniform_seg: Some(&badge_uniform_seg),
                    },
                )
            };
            let mut d_trimmed = do_trim(0.0);
            let mut step_idx = 1usize;
            while let Some(ref cur) = d_trimmed
                && !cur.is_empty()
                && is_tight(cur)
                && (step_idx as f64) * 0.1 < 3.0
            {
                let e = (step_idx as f64) * 0.1;
                d_trimmed = do_trim(e);
                step_idx += 1;
            }
            if let Some(d_final) = d_trimmed
                && !d_final.is_empty()
            {
                let mut nl = l.clone();
                nl.k = "line".to_string();
                nl.d = d_final;
                out.push(nl);
            }
            continue;
        }

        let mut front_indices = Vec::new();
        for (j, m) in layers.iter().enumerate().skip(i + 1) {
            let same_part = match (l.part.as_deref(), m.part.as_deref()) {
                (Some(lp), Some(mp)) => lp == mp,
                _ => false,
            };
            if !same_part && !m.ghost && (m.cut.is_some() || m.gap || m.occ) {
                front_indices.push(j);
            }
        }
        if front_indices.is_empty()
            || front_indices
                .iter()
                .any(|&j| layers[j].tf.is_some() || layers[j].sc.is_some())
        {
            out.push(l.clone());
            continue;
        }

        let mut masks = Vec::with_capacity(front_indices.len());
        for &j in &front_indices {
            let m = &layers[j];
            if let Some(cut) = &m.cut {
                let fp = flatten(&cut.d);
                if let Some(first) = fp.first()
                    && first.len() >= 2
                {
                    masks.push(FrontMask::Cut {
                        a: first[0],
                        b: first[1],
                        half_w: cut.w * 0.5,
                        square,
                    });
                }
            } else {
                let polys = flatten(&m.d);
                let w = (if m.k == "solid" { 0.0 } else { h }) + gap;
                let area = m.occ || m.k == "solid";
                let shut_accel = if area {
                    let shut: Vec<Vec<[f64; 2]>> = polys
                        .iter()
                        .filter(|q| !q.is_empty())
                        .map(|q| {
                            let mut c = q.clone();
                            c.push(q[0]);
                            c
                        })
                        .collect();
                    Some(AccelPolys::new(&shut))
                } else {
                    None
                };
                let accel = AccelPolys::new(&polys);
                masks.push(FrontMask::Band {
                    polys,
                    accel,
                    shut_accel,
                    w,
                    butt_line: m.occ && m.k == "line",
                });
            }
        }

        let has_slash_cuts = (flat || miter > 0.0) && masks.iter().any(FrontMask::is_cut);
        let under_fn = |p: [f64; 2], e: f64| masks.iter().any(|f| f.test(p, e));
        let cut_fn =
            |p: [f64; 2], e: f64| masks.iter().filter(|f| f.is_cut()).any(|f| f.test(p, e));
        let mut mask_union = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for f in &masks {
            if let Some(b) = f.bounds() {
                mask_union[0] = mask_union[0].min(b[0]);
                mask_union[1] = mask_union[1].min(b[1]);
                mask_union[2] = mask_union[2].max(b[2]);
                mask_union[3] = mask_union[3].max(b[3]);
            }
        }
        let ext = 2.0 * s + gap;
        let mask_box = (mask_union[0] <= mask_union[2]).then(|| {
            let pad = h.max(0.0) + 0.1;
            [
                mask_union[0] - pad,
                mask_union[1] - pad,
                mask_union[2] + pad,
                mask_union[3] + pad,
            ]
        });
        let front_line_spans = |a: [f64; 2], b: [f64; 2], ease_pad: f64| -> Vec<[f64; 2]> {
            let base_pad = h.max(0.0) + 0.1 + ease_pad;
            let mut out = Vec::new();
            for fm in &masks {
                match fm {
                    FrontMask::Band {
                        accel,
                        shut_accel: None,
                        w,
                        ..
                    } if w.is_finite() => {
                        let dist_lim = w.max(0.0) + ease_pad;
                        let box_pad = w.max(0.0) + base_pad;
                        accel.for_each_seg_near_line(a, b, dist_lim, box_pad, |exp| {
                            if let Some(span) = clip_line_to_box(a, b, exp) {
                                out.push(span);
                            }
                        });
                    }
                    _ => {
                        if let Some(bb) = fm.bounds() {
                            let exp = [
                                bb[0] - base_pad,
                                bb[1] - base_pad,
                                bb[2] + base_pad,
                                bb[3] + base_pad,
                            ];
                            if let Some(span) = clip_line_to_box(a, b, exp) {
                                out.push(span);
                            }
                        }
                    }
                }
            }
            merge_param_spans(out)
        };
        let front_box_overlaps = |qbox: [f64; 4], ease_pad: f64| -> bool {
            let base_pad = h.max(0.0) + 0.1 + ease_pad;
            for fm in &masks {
                match fm {
                    FrontMask::Band {
                        accel,
                        shut_accel: None,
                        w,
                        ..
                    } if w.is_finite() => {
                        if accel.any_seg_box_overlaps(qbox, w.max(0.0) + ease_pad + 1e-9) {
                            return true;
                        }
                    }
                    _ => {
                        if let Some(bb) = fm.bounds()
                            && bb[2] + base_pad >= qbox[0]
                            && bb[0] - base_pad <= qbox[2]
                            && bb[3] + base_pad >= qbox[1]
                            && bb[1] - base_pad <= qbox[3]
                        {
                            return true;
                        }
                    }
                }
            }
            false
        };
        let front_box_covered = |qbox: [f64; 4], _ease_pad: f64| -> bool {
            let corners = [
                [qbox[0], qbox[1]],
                [qbox[2], qbox[1]],
                [qbox[2], qbox[3]],
                [qbox[0], qbox[3]],
            ];
            for fm in &masks {
                match fm {
                    FrontMask::Cut { .. } => {
                        if corners.iter().all(|&c| fm.test(c, 1e-9)) {
                            return true;
                        }
                    }
                    FrontMask::Band {
                        accel,
                        butt_line: false,
                        w,
                        ..
                    } if w.is_finite() && *w > 1e-9 => {
                        if accel.any_seg_box_contains(qbox, *w - 1e-9) {
                            return true;
                        }
                    }
                    _ => {}
                }
            }
            false
        };

        let front_uniform_seg = |sg: &PathSeg, _l: f64, _ease_pad: f64| -> Option<bool> {
            if let PathSeg::Line { a, b } = *sg
                && masks.iter().any(|fm| fm.line_fully_hidden(a, b, h))
            {
                return Some(true);
            }
            None
        };

        let masks_are_capsules = masks.iter().all(|fm| {
            matches!(
                fm,
                FrontMask::Cut { square: false, .. }
                    | FrontMask::Band {
                        shut_accel: None,
                        butt_line: false,
                        ..
                    }
            )
        });
        let front_line_intervals = |a: [f64; 2], b: [f64; 2]| -> LineIntervals {
            let mut hid_in = Vec::new();
            let mut hid_out = Vec::new();
            let mut full_in = Vec::new();
            let mut full_out = Vec::new();
            for fm in &masks {
                match fm {
                    FrontMask::Cut {
                        a: ca,
                        b: cb,
                        half_w,
                        square: false,
                    } => {
                        append_seg_capsule_interval(
                            a,
                            b,
                            *ca,
                            *cb,
                            *half_w,
                            &mut hid_in,
                            &mut hid_out,
                        );
                        append_seg_capsule_interval(
                            a,
                            b,
                            *ca,
                            *cb,
                            *half_w - h,
                            &mut full_in,
                            &mut full_out,
                        );
                    }
                    FrontMask::Band {
                        accel,
                        shut_accel: None,
                        w,
                        butt_line: false,
                        ..
                    } => {
                        accel.append_line_capsule_intervals(a, b, *w, &mut hid_in, &mut hid_out);
                        accel.append_line_capsule_intervals(
                            a,
                            b,
                            *w - h,
                            &mut full_in,
                            &mut full_out,
                        );
                    }
                    _ => {}
                }
            }
            LineIntervals {
                hid_in: merge_param_spans(hid_in),
                hid_out: merge_param_spans(hid_out),
                full_in: merge_param_spans(full_in),
                full_out: merge_param_spans(full_out),
            }
        };

        let tidied = tidy_runs(
            &l.d,
            &under_fn,
            TidyRunParams {
                hook: opts.hook,
                scrap: opts.scrap,
                styled: opts.styled,
                ext,
                cap: h,
                always: false,
                cut: if has_slash_cuts { Some(&cut_fn) } else { None },
                miter,
                flat,
                style,
                mask_box,
                line_spans: Some(&front_line_spans),
                line_intervals: masks_are_capsules.then_some(&front_line_intervals as &_),
                box_overlaps: Some(&front_box_overlaps),
                box_covered: Some(&front_box_covered),
                uniform_seg: Some(&front_uniform_seg),
            },
        );
        match tidied {
            None => out.push(l.clone()),
            Some(s_new) if !s_new.is_empty() => {
                let mut nl = l.clone();
                nl.d = s_new;
                out.push(nl);
            }
            Some(_) => {}
        }
    }
    out
}

struct LineIntervals {
    hid_in: Vec<[f64; 2]>,
    hid_out: Vec<[f64; 2]>,
    full_in: Vec<[f64; 2]>,
    full_out: Vec<[f64; 2]>,
}

fn span_contains(spans: &[[f64; 2]], u: f64) -> bool {
    let idx = spans.partition_point(|sp| sp[1] < u);
    idx < spans.len() && u >= spans[idx][0]
}

struct TidyRunParams<'a> {
    hook: f64,
    scrap: f64,
    styled: bool,
    ext: f64,
    cap: f64,
    always: bool,
    cut: Option<&'a dyn Fn([f64; 2], f64) -> bool>,
    miter: f64,
    flat: bool,
    style: Option<&'a ActiveStyle>,
    mask_box: Option<[f64; 4]>,
    line_spans: Option<&'a dyn Fn([f64; 2], [f64; 2], f64) -> Vec<[f64; 2]>>,
    line_intervals: Option<&'a dyn Fn([f64; 2], [f64; 2]) -> LineIntervals>,
    box_overlaps: Option<&'a dyn Fn([f64; 4], f64) -> bool>,
    box_covered: Option<&'a dyn Fn([f64; 4], f64) -> bool>,
    uniform_seg: Option<&'a dyn Fn(&PathSeg, f64, f64) -> Option<bool>>,
}

/// Conservatively computes active parameter spans `[u0, u1]` where a long cubic Bézier
/// (`raw_steps > MAX_TIDY_SAMPLES_PER_SEG`) can overlap any mask segment box.
/// Keeps uncovered transition leaves (`is_covered == false`) separate from fully-covered
/// interior spans (`is_covered == true`) so downsampling a covered interior never degrades
/// grid resolution around visibility transitions.
fn cubic_active_spans(
    a: [f64; 2],
    c1: [f64; 2],
    c2: [f64; 2],
    b: [f64; 2],
    raw_steps: f64,
    hid_margin: f64,
    overlaps: &dyn Fn([f64; 4]) -> bool,
    covered: &dyn Fn([f64; 4]) -> bool,
) -> Vec<[f64; 2]> {
    const MAX_CUBIC_NODES: usize = 4_096;
    let mut queue = VecDeque::with_capacity(64);
    queue.push_back((a, c1, c2, b, 0.0_f64, 1.0_f64, 0u8));
    let mut tagged = Vec::<([f64; 2], bool)>::new();
    let mut visited = 0usize;
    while let Some((p0, p1, p2, p3, u0, u1, depth)) = queue.pop_front() {
        visited += 1;
        let hull = [
            p0[0].min(p1[0]).min(p2[0]).min(p3[0]),
            p0[1].min(p1[1]).min(p2[1]).min(p3[1]),
            p0[0].max(p1[0]).max(p2[0]).max(p3[0]),
            p0[1].max(p1[1]).max(p2[1]).max(p3[1]),
        ];
        if !overlaps(hull) {
            continue;
        }
        let is_cov = covered(hull);
        if is_cov || depth >= 52 || (u1 - u0) * raw_steps <= 256.0 || visited >= MAX_CUBIC_NODES {
            tagged.push(([u0, u1], is_cov));
            continue;
        }
        let ab = [0.5 * (p0[0] + p1[0]), 0.5 * (p0[1] + p1[1])];
        let bc = [0.5 * (p1[0] + p2[0]), 0.5 * (p1[1] + p2[1])];
        let cd = [0.5 * (p2[0] + p3[0]), 0.5 * (p2[1] + p3[1])];
        let abc = [0.5 * (ab[0] + bc[0]), 0.5 * (ab[1] + bc[1])];
        let bcd = [0.5 * (bc[0] + cd[0]), 0.5 * (bc[1] + cd[1])];
        let mid = [0.5 * (abc[0] + bcd[0]), 0.5 * (abc[1] + bcd[1])];
        let um = 0.5 * (u0 + u1);
        queue.push_back((p0, ab, abc, mid, u0, um, depth + 1));
        queue.push_back((mid, bcd, cd, p3, um, u1, depth + 1));
    }
    finalize_tagged_spans(tagged, raw_steps, hid_margin)
}

fn arc_sub_bbox(o: [f64; 2], rx: f64, ry: f64, rot: f64, t0: f64, t1: f64) -> [f64; 4] {
    let (sr, cr) = rot.sin_cos();
    let ax = rx * cr;
    let bx = -ry * sr;
    let ay = rx * sr;
    let by = ry * cr;
    let eval = |t: f64| -> [f64; 2] {
        let (st, ct) = t.sin_cos();
        [o[0] + ax * ct + bx * st, o[1] + ay * ct + by * st]
    };
    let p0 = eval(t0);
    let p1 = eval(t1);
    let mut bb = [
        p0[0].min(p1[0]),
        p0[1].min(p1[1]),
        p0[0].max(p1[0]),
        p0[1].max(p1[1]),
    ];
    let lo = t0.min(t1);
    let hi = t0.max(t1);
    let mut include_crit = |base: f64| {
        if !base.is_finite() {
            return;
        }
        let k0 = ((lo - base) / PI).ceil();
        let k1 = ((hi - base) / PI).floor();
        if k0 <= k1 && (k1 - k0) <= 8.0 {
            let mut k = k0;
            while k <= k1 {
                let p = eval(base + k * PI);
                bb[0] = bb[0].min(p[0]);
                bb[1] = bb[1].min(p[1]);
                bb[2] = bb[2].max(p[0]);
                bb[3] = bb[3].max(p[1]);
                k += 1.0;
            }
        }
    };
    include_crit(bx.atan2(ax));
    include_crit(by.atan2(ay));
    bb
}

#[allow(clippy::too_many_arguments)]
fn arc_active_spans(
    o: [f64; 2],
    rx: f64,
    ry: f64,
    rot: f64,
    t1: f64,
    dt: f64,
    raw_steps: f64,
    hid_margin: f64,
    overlaps: &dyn Fn([f64; 4]) -> bool,
    covered: &dyn Fn([f64; 4]) -> bool,
) -> Vec<[f64; 2]> {
    const MAX_ARC_NODES: usize = 4_096;
    let mut queue = VecDeque::with_capacity(64);
    queue.push_back((0.0_f64, 1.0_f64, 0u8));
    let mut tagged = Vec::<([f64; 2], bool)>::new();
    let mut visited = 0usize;
    while let Some((u0, u1, depth)) = queue.pop_front() {
        visited += 1;
        let hull = arc_sub_bbox(o, rx, ry, rot, t1 + dt * u0, t1 + dt * u1);
        if !overlaps(hull) {
            continue;
        }
        let is_cov = covered(hull);
        if is_cov || depth >= 52 || (u1 - u0) * raw_steps <= 256.0 || visited >= MAX_ARC_NODES {
            tagged.push(([u0, u1], is_cov));
            continue;
        }
        let um = 0.5 * (u0 + u1);
        queue.push_back((u0, um, depth + 1));
        queue.push_back((um, u1, depth + 1));
    }
    finalize_tagged_spans(tagged, raw_steps, hid_margin)
}

fn finalize_tagged_spans(
    mut tagged: Vec<([f64; 2], bool)>,
    raw_steps: f64,
    hid_margin: f64,
) -> Vec<[f64; 2]> {
    if tagged.is_empty() {
        return Vec::new();
    }
    tagged.sort_by(|x, y| x.0[0].total_cmp(&y.0[0]));
    let mut coalesced = Vec::<([f64; 2], bool)>::with_capacity(tagged.len());
    for (sp, is_cov) in tagged {
        if let Some((last_sp, last_cov)) = coalesced.last_mut()
            && *last_cov == is_cov
            && sp[0] <= last_sp[1]
            && (is_cov
                || (last_sp[1].max(sp[1]) - last_sp[0]) * raw_steps
                    <= MAX_TIDY_SAMPLES_PER_SEG as f64)
        {
            last_sp[1] = last_sp[1].max(sp[1]);
        } else {
            coalesced.push((sp, is_cov));
        }
    }
    let edge_du = if hid_margin > 0.0 && raw_steps > 0.0 {
        (256.0 / raw_steps).min(0.5)
    } else {
        0.0
    };
    let mut out = Vec::<[f64; 2]>::with_capacity(coalesced.len());
    for ([u0, u1], is_cov) in coalesced {
        if is_cov && edge_du > 0.0 && (u1 - u0) * raw_steps > MAX_TIDY_SAMPLES_PER_SEG as f64 {
            let left_hi = (u0 + edge_du).min(u1);
            let right_lo = (u1 - edge_du).max(left_hi);
            out.push([u0, left_hi]);
            if left_hi < right_lo {
                out.push([left_hi, right_lo]);
            }
            if right_lo < u1 {
                out.push([right_lo, u1]);
            }
        } else {
            out.push([u0, u1]);
        }
    }
    out
}

fn merge_param_spans(mut spans: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    if spans.len() <= 1 {
        return spans;
    }
    spans.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut merged = Vec::<[f64; 2]>::with_capacity(spans.len());
    for sp in spans {
        if let Some(last) = merged.last_mut()
            && sp[0] <= last[1]
        {
            last[1] = last[1].max(sp[1]);
        } else {
            merged.push(sp);
        }
    }
    merged
}

fn clip_line_to_box(a: [f64; 2], b: [f64; 2], bbox: [f64; 4]) -> Option<[f64; 2]> {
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

const MAX_TIDY_SAMPLES_PER_SEG: usize = 16_384;

#[derive(Clone, Copy)]
struct Sample {
    k: usize,
    u: f64,
    p: [f64; 2],
    s: f64,
    hid: bool,
    full: bool,
    poke: bool,
    shown: Option<u8>,
}

fn tidy_runs(
    d: &str,
    under: &dyn Fn([f64; 2], f64) -> bool,
    params: TidyRunParams<'_>,
) -> Option<String> {
    let flat = params.flat && params.cut.is_some();
    let ease = params
        .style
        .and_then(|st| st.corner.as_ref())
        .map(ease_of)
        .unwrap_or(0.0);
    let subs = segs_of_normalized(d);
    if subs.is_empty() {
        return None;
    }
    let mut changed = false;
    let mut sub_outs = Vec::with_capacity(subs.len());

    for sub in &subs {
        let segs = &sub.segs;
        let closed = sub.closed;
        let seg_disjoint_from_box = |sg: &PathSeg, abox: [f64; 4]| -> bool {
            match *sg {
                PathSeg::Line { a, b } => clip_line_to_box(a, b, abox).is_none(),
                PathSeg::Cubic { a, c1, c2, b } => {
                    let min_x = a[0].min(c1[0]).min(c2[0]).min(b[0]);
                    let max_x = a[0].max(c1[0]).max(c2[0]).max(b[0]);
                    let min_y = a[1].min(c1[1]).min(c2[1]).min(b[1]);
                    let max_y = a[1].max(c1[1]).max(c2[1]).max(b[1]);
                    max_x < abox[0] || min_x > abox[2] || max_y < abox[1] || min_y > abox[3]
                }
                PathSeg::Arc { o, rx, ry, .. } => {
                    let r = rx.abs().max(ry.abs());
                    o[0] + r < abox[0]
                        || o[0] - r > abox[2]
                        || o[1] + r < abox[1]
                        || o[1] - r > abox[3]
                }
            }
        };

        let mut samples = Vec::<Sample>::new();
        let push_sample_with_len =
            |samples: &mut Vec<Sample>, k: usize, u: f64, sg: &PathSeg, jump_len: Option<f64>| {
                let p = seg_at(sg, u);
                let s_acc = samples.last().map_or(0.0, |prev| {
                    prev.s + jump_len.unwrap_or_else(|| dist(prev.p, p))
                });
                samples.push(Sample {
                    k,
                    u,
                    p,
                    s: s_acc,
                    hid: under(p, 0.0),
                    full: false,
                    poke: false,
                    shown: None,
                });
            };

        let ease_pad = if !params.styled && ease > 0.0 {
            params.hook + EASE * ease + 0.1
        } else {
            0.0
        };
        let hit_box = params.mask_box.map(|b| {
            [
                b[0] - ease_pad,
                b[1] - ease_pad,
                b[2] + ease_pad,
                b[3] + ease_pad,
            ]
        });

        let mut seg_info = Vec::with_capacity(segs.len());
        for sg in segs {
            let mut l = 0.0_f64;
            for j in 1..=16 {
                l += dist(
                    seg_at(sg, (j - 1) as f64 / 16.0),
                    seg_at(sg, j as f64 / 16.0),
                );
            }
            let raw_steps = if l.is_finite() {
                (l / 0.05).ceil().max(8.0)
            } else {
                8.0
            };
            let uniform = if hit_box.is_some_and(|hb| seg_disjoint_from_box(sg, hb)) {
                Some(false)
            } else {
                params.uniform_seg.and_then(|f| f(sg, l, ease_pad))
            };
            seg_info.push((l, raw_steps, uniform));
        }

        let near = 1.5 * params.cap;
        let hid_margin = if params.ext == 0.0 && params.cut.is_none() {
            0.0
        } else {
            let through_span = if flat { 2.0 * (near + params.cap) } else { 0.0 };
            params.ext.max(near).max(through_span) + 0.1
        };
        let mut cum_hid_before = vec![0.0_f64; segs.len()];
        let mut cum_hid_after = vec![0.0_f64; segs.len()];
        if !segs.is_empty() {
            let mut acc = if closed { 0.0 } else { f64::INFINITY };
            for k in 0..segs.len() {
                cum_hid_before[k] = acc;
                if seg_info[k].2 == Some(true) {
                    acc += seg_info[k].0;
                } else {
                    acc = 0.0;
                }
            }
            let mut acc_rev = if closed { 0.0 } else { f64::INFINITY };
            for k in (0..segs.len()).rev() {
                cum_hid_after[k] = acc_rev;
                if seg_info[k].2 == Some(true) {
                    acc_rev += seg_info[k].0;
                } else {
                    acc_rev = 0.0;
                }
            }
        }
        let mut prev_hid_tail: Option<(usize, usize)> = None;
        let mut last_vis_s: Option<f64> = None;
        let mut cur_hid_start_s: Option<f64> = None;
        let mut seg_runs = Vec::<(usize, usize, bool, bool)>::new();
        let ang_at = |k_idx: usize, u: f64| -> f64 {
            let sg = &segs[k_idx];
            let p = seg_at(sg, (u - 0.002).max(0.0));
            let q = seg_at(sg, (u + 0.002).min(1.0));
            (q[1] - p[1]).atan2(q[0] - p[0])
        };
        let shown_sample = |q: Sample, is_full: bool| -> u8 {
            if !flat || is_full {
                return 0;
            }
            let t = ang_at(q.k, q.u);
            let nx = (-t.sin() * params.cap) / 8.0;
            let ny = (t.cos() * params.cap) / 8.0;
            let cut_fn = params.cut.unwrap();
            let mut cnt = 0u8;
            for j in -8..=8 {
                if !cut_fn([q.p[0] + nx * j as f64, q.p[1] + ny * j as f64], 0.0) {
                    cnt += 1;
                }
            }
            cnt
        };
        let is_linear_cubic = |a: [f64; 2], c1: [f64; 2], c2: [f64; 2], b: [f64; 2]| -> bool {
            let e1 = [(2.0 * a[0] + b[0]) / 3.0, (2.0 * a[1] + b[1]) / 3.0];
            let e2 = [(a[0] + 2.0 * b[0]) / 3.0, (a[1] + 2.0 * b[1]) / 3.0];
            c1 == e1 && c2 == e2
        };

        for (k, sg) in segs.iter().enumerate() {
            let (l, raw_steps, uniform) = seg_info[k];
            if uniform == Some(false) {
                let exact_l = if matches!(*sg, PathSeg::Line { .. }) {
                    l
                } else {
                    let n = (raw_steps as usize).clamp(2, MAX_TIDY_SAMPLES_PER_SEG);
                    let mut sum = 0.0_f64;
                    let mut prev = seg_at(sg, 0.0);
                    for j in 1..=n {
                        let cur = seg_at(sg, j as f64 / n as f64);
                        sum += dist(prev, cur);
                        prev = cur;
                    }
                    sum
                };
                if k == 0 {
                    push_sample_with_len(&mut samples, k, 0.0, sg, None);
                }
                push_sample_with_len(&mut samples, k, 1.0, sg, Some(exact_l));
                if let Some(last) = samples.last() {
                    if !last.hid {
                        last_vis_s = Some(last.s);
                        cur_hid_start_s = None;
                    }
                }
                prev_hid_tail = None;
                continue;
            }
            if uniform == Some(true) && matches!(*sg, PathSeg::Line { .. }) {
                let need_start = (hid_margin - cum_hid_before[k]).max(0.0);
                let need_end = (hid_margin - cum_hid_after[k]).max(0.0);
                if k == 0 {
                    push_sample_with_len(&mut samples, k, 0.0, sg, None);
                    if samples[0].hid && cur_hid_start_s.is_none() {
                        cur_hid_start_s = if closed {
                            None
                        } else {
                            Some(f64::NEG_INFINITY)
                        };
                    }
                }
                if l > 0.0 && (need_start > 0.0 || need_end > 0.0) {
                    let mut spans = Vec::<[f64; 2]>::new();
                    if need_start > 0.0 {
                        spans.push([0.0, (need_start / l).min(1.0)]);
                    }
                    if need_end > 0.0 {
                        spans.push([(1.0 - need_end / l).max(0.0), 1.0]);
                    }
                    for [t0, t1] in merge_param_spans(spans) {
                        let j_lo = (t0 * raw_steps).floor().max(0.0);
                        let j_hi = (t1 * raw_steps).ceil().min(raw_steps);
                        let span = (j_hi - j_lo).max(0.0);
                        if span <= MAX_TIDY_SAMPLES_PER_SEG as f64
                            && j_hi <= 4_503_599_627_370_496.0
                        {
                            let lo_i = (j_lo as u64).max(u64::from(k > 0));
                            let hi_i = j_hi as u64;
                            for j in lo_i..=hi_i {
                                let u = (j as f64 / raw_steps).min(1.0);
                                if (u > 0.0 || (k == 0 && samples.is_empty()))
                                    && samples.last().is_none_or(|prev| prev.k != k || u > prev.u)
                                {
                                    push_sample_with_len(&mut samples, k, u, sg, None);
                                }
                            }
                        } else {
                            let count =
                                (span.ceil().max(2.0) as usize).min(MAX_TIDY_SAMPLES_PER_SEG);
                            for s_i in 0..=count {
                                let jf = (j_lo + span * (s_i as f64 / count as f64)).round();
                                let u = (jf / raw_steps).clamp(0.0, 1.0);
                                if (u > 0.0 || (k == 0 && samples.is_empty()))
                                    && samples.last().is_none_or(|prev| prev.k != k || u > prev.u)
                                {
                                    push_sample_with_len(&mut samples, k, u, sg, None);
                                }
                            }
                        }
                    }
                }
                if samples
                    .last()
                    .is_none_or(|prev| prev.k != k || prev.u < 1.0)
                {
                    push_sample_with_len(&mut samples, k, 1.0, sg, None);
                }
                prev_hid_tail = None;
                continue;
            }
            let seg_start_len = samples.len();
            let line_iv = if let Some(li_fn) = params.line_intervals {
                match *sg {
                    PathSeg::Line { a, b } => Some(li_fn(a, b)),
                    PathSeg::Cubic { a, c1, c2, b } if is_linear_cubic(a, c1, c2, b) => {
                        Some(li_fn(a, b))
                    }
                    _ => None,
                }
            } else {
                None
            };
            let mut hid_in_cur = 0usize;
            let mut hid_out_cur = 0usize;
            let mut push_seg_sample = |samples: &mut Vec<Sample>, u: f64, jump_len: Option<f64>| {
                let p = seg_at(sg, u);
                let s_acc = samples.last().map_or(0.0, |prev| {
                    let step_len = jump_len.unwrap_or_else(|| {
                        if !matches!(*sg, PathSeg::Line { .. }) {
                            let prev_u = if prev.k == k { prev.u } else { 0.0 };
                            let du_steps = (u - prev_u) * raw_steps;
                            if du_steps > 1.5 {
                                let n = (du_steps.round() as usize).clamp(2, 256);
                                let mut sum = 0.0_f64;
                                let mut q0 = prev.p;
                                for step_i in 1..n {
                                    let q1 = seg_at(
                                        sg,
                                        prev_u + (u - prev_u) * (step_i as f64 / n as f64),
                                    );
                                    sum += dist(q0, q1);
                                    q0 = q1;
                                }
                                return sum + dist(q0, p);
                            }
                        }
                        dist(prev.p, p)
                    });
                    prev.s + step_len
                });
                let hid = if let Some(ref iv) = line_iv {
                    while hid_in_cur < iv.hid_in.len() && iv.hid_in[hid_in_cur][1] < u {
                        hid_in_cur += 1;
                    }
                    if hid_in_cur < iv.hid_in.len() && u >= iv.hid_in[hid_in_cur][0] {
                        true
                    } else {
                        while hid_out_cur < iv.hid_out.len() && iv.hid_out[hid_out_cur][1] < u {
                            hid_out_cur += 1;
                        }
                        if hid_out_cur < iv.hid_out.len() && u >= iv.hid_out[hid_out_cur][0] {
                            under(p, 0.0)
                        } else {
                            false
                        }
                    }
                } else {
                    under(p, 0.0)
                };
                samples.push(Sample {
                    k,
                    u,
                    p,
                    s: s_acc,
                    hid,
                    full: false,
                    poke: false,
                    shown: None,
                });
            };
            let eval_full = |q: Sample| -> bool {
                if let Some(ref iv) = line_iv {
                    if span_contains(&iv.full_in, q.u) {
                        true
                    } else if !span_contains(&iv.full_out, q.u) {
                        false
                    } else {
                        under(q.p, params.cap)
                    }
                } else {
                    under(q.p, params.cap)
                }
            };
            let spans_opt = if let Some(ref iv) = line_iv {
                if iv.hid_out.is_empty() {
                    Some(Vec::new())
                } else if iv.hid_in.len() == 1
                    && iv.hid_in[0][0] == 0.0
                    && iv.hid_in[0][1] == 1.0
                    && l > 0.0
                    && raw_steps <= 4_503_599_627_370_496.0
                {
                    // Whole line segment is strictly hidden (`hid == true` everywhere).
                    // Only sample the boundary margins needed for `ext`/`through` and at most
                    // one guaranteed `hid && !full` witness (or any thin `full_out \ full_in` band).
                    let mut out = Vec::<[f64; 2]>::new();
                    let need_start = if hid_margin > 0.0 {
                        if let Some(vis_s) = last_vis_s {
                            let seg_start_s = samples.last().map_or(0.0, |q| q.s);
                            (hid_margin - (seg_start_s - vis_s)).max(0.0)
                        } else if closed {
                            let seg_start_s = samples.last().map_or(0.0, |q| q.s);
                            (hid_margin - seg_start_s).max(0.0)
                        } else {
                            0.0
                        }
                    } else {
                        0.0
                    };
                    if need_start > 0.0 {
                        out.push([0.0, (need_start / l).min(1.0)]);
                    }
                    if hid_margin > 0.0 {
                        out.push([(1.0 - hid_margin / l).max(0.0), 1.0]);
                    }
                    let all_full =
                        iv.full_in.len() == 1 && iv.full_in[0][0] == 0.0 && iv.full_in[0][1] == 1.0;
                    if !all_full {
                        let seg_start_s = samples.last().map_or(0.0, |q| q.s);
                        let min_u = match cur_hid_start_s {
                            Some(s0) if s0.is_finite() => ((s0 + near - seg_start_s) / l).max(0.0),
                            _ => 0.0,
                        };
                        let mut found_witness = false;
                        let mut prev_hi = 0.0_f64;
                        let n_full_out = iv.full_out.len();
                        for idx_g in 0..=n_full_out {
                            let g_lo = prev_hi;
                            let g_hi = if idx_g < n_full_out {
                                iv.full_out[idx_g][0]
                            } else {
                                1.0
                            };
                            if idx_g < n_full_out {
                                prev_hi = iv.full_out[idx_g][1];
                            }
                            let a_u = g_lo.max(min_u);
                            if a_u >= g_hi {
                                continue;
                            }
                            let j_lo = (a_u * raw_steps).ceil().max(1.0);
                            let j_hi = (g_hi * raw_steps).floor().min(raw_steps - 1.0);
                            if j_lo <= j_hi {
                                let j_pick = if cur_hid_start_s.is_some() {
                                    j_lo
                                } else {
                                    (0.5 * (j_lo + j_hi)).round()
                                };
                                let u_pick = (j_pick / raw_steps).clamp(0.0, 1.0);
                                out.push([u_pick, u_pick]);
                                found_witness = true;
                                if cur_hid_start_s.is_some() {
                                    break;
                                }
                            }
                        }
                        if !found_witness {
                            // No guaranteed `!full` grid point outside `full_out`; include the
                            // complement of `full_in` (at most the tiny boundary slivers).
                            let mut prev_in = 0.0_f64;
                            for &[f0, f1] in &iv.full_in {
                                if prev_in < f0 {
                                    out.push([prev_in, f0]);
                                }
                                prev_in = f1;
                            }
                            if prev_in < 1.0 {
                                out.push([prev_in, 1.0]);
                            }
                        }
                    }
                    Some(merge_param_spans(out))
                } else {
                    let pad_u = if ease_pad > 0.0 && l > 0.0 {
                        (ease_pad / l).min(1.0)
                    } else {
                        0.0
                    };
                    let mut spans = if pad_u > 0.0 {
                        merge_param_spans(
                            iv.hid_out
                                .iter()
                                .map(|&[t0, t1]| [(t0 - pad_u).max(0.0), (t1 + pad_u).min(1.0)])
                                .collect(),
                        )
                    } else {
                        iv.hid_out.clone()
                    };
                    // Skip the interior of long chains of guaranteed-hidden spans separated by
                    // `< params.scrap` visible gaps so `5,120 * 100` alternating runs avoid
                    // materializing 80M intermediate scrap samples.
                    if params.scrap > 0.0
                        && l > 0.0
                        && iv.hid_in.len() >= 3
                        && raw_steps <= 4_503_599_627_370_496.0
                    {
                        let min_j = u64::from(k > 0);
                        let max_j = (raw_steps as u64).saturating_sub(1);
                        let has_grid_in = |sp: [f64; 2]| -> Option<u64> {
                            let lo = ((sp[0] * raw_steps).ceil() as u64).max(min_j);
                            let hi = ((sp[1] * raw_steps).floor() as u64).min(max_j);
                            (lo <= hi).then_some(lo)
                        };
                        let gap_vis_grid = |g0: f64, g1: f64| -> Option<u64> {
                            let lo = ((g0 * raw_steps).ceil() as u64).max(min_j);
                            let hi = ((g1 * raw_steps).floor() as u64).min(max_j);
                            if lo > hi {
                                return None;
                            }
                            for j in lo..=hi {
                                if !span_contains(&iv.hid_out, j as f64 / raw_steps) {
                                    return Some(j);
                                }
                            }
                            None
                        };
                        let mut skip_ranges = Vec::<(f64, f64, f64, f64, f64)>::new();
                        let mut a_i = 0usize;
                        while a_i + 2 < iv.hid_in.len() {
                            if has_grid_in(iv.hid_in[a_i]).is_none() {
                                a_i += 1;
                                continue;
                            }
                            let mut b_i = a_i;
                            while b_i + 1 < iv.hid_in.len()
                                && (iv.hid_in[b_i + 1][0] - iv.hid_in[b_i][1]) * l < params.scrap
                                && has_grid_in(iv.hid_in[b_i + 1]).is_some()
                            {
                                b_i += 1;
                            }
                            if b_i >= a_i + 2
                                && let Some(j_v1) =
                                    gap_vis_grid(iv.hid_in[a_i][1], iv.hid_in[a_i + 1][0])
                                && let Some(j_v2) =
                                    gap_vis_grid(iv.hid_in[b_i - 1][1], iv.hid_in[b_i][0])
                                && let Some(j_sep) = has_grid_in(iv.hid_in[a_i + 1])
                            {
                                // Keep everything up to `hid_in[a_i + 1][0]` (covers `H_a` + `G_a`),
                                // one `hid` separator `j_sep / raw_steps`, and everything from
                                // `hid_in[b_i - 1][1]` onward (covers `G_{b-1}` + `H_b`).
                                let cut_lo = iv.hid_in[a_i + 1][0];
                                let cut_hi = iv.hid_in[b_i - 1][1];
                                if cut_lo < cut_hi {
                                    skip_ranges.push((
                                        cut_lo,
                                        cut_hi,
                                        j_v1 as f64 / raw_steps,
                                        j_sep as f64 / raw_steps,
                                        j_v2 as f64 / raw_steps,
                                    ));
                                }
                            }
                            a_i = b_i + 1;
                        }
                        if !skip_ranges.is_empty() {
                            let mut filtered = Vec::<[f64; 2]>::with_capacity(spans.len());
                            let mut ci = 0usize;
                            for [s0, s1] in spans {
                                let mut cur = s0;
                                while ci < skip_ranges.len() && skip_ranges[ci].1 <= cur {
                                    ci += 1;
                                }
                                let mut j = ci;
                                while j < skip_ranges.len() {
                                    let (c_lo, c_hi, _, _, _) = skip_ranges[j];
                                    if c_lo >= s1 {
                                        break;
                                    }
                                    if cur < c_lo {
                                        filtered.push([cur, c_lo]);
                                    }
                                    cur = cur.max(c_hi);
                                    if cur >= s1 {
                                        break;
                                    }
                                    j += 1;
                                }
                                if cur < s1 {
                                    filtered.push([cur, s1]);
                                }
                            }
                            for &(_, _, v1_u, sep_u, v2_u) in &skip_ranges {
                                filtered.push([v1_u, v1_u]);
                                filtered.push([sep_u, sep_u]);
                                filtered.push([v2_u, v2_u]);
                            }
                            spans = merge_param_spans(filtered);
                        }
                    }
                    // Also skip the deep interior of any individual long guaranteed-hidden span
                    // `[h0, h1]` beyond `keep_pad = hid_margin.max(near + 0.1)` from both ends,
                    // keeping at most one guaranteed `!full` witness (or thin `full_out \ full_in`
                    // slivers) so long non-scrap spans never materialize 16k interior samples each.
                    let keep_pad = hid_margin.max(near + 0.1);
                    if l > 0.0 && raw_steps <= 4_503_599_627_370_496.0 {
                        let pad_t = keep_pad / l;
                        let mut long_cuts = Vec::<(f64, f64)>::new();
                        let mut witness_spans = Vec::<[f64; 2]>::new();
                        for &[h0, h1] in &iv.hid_in {
                            let m0 = h0 + pad_t;
                            let m1 = h1 - pad_t;
                            if (m1 - m0) * l <= 0.5 {
                                continue;
                            }
                            long_cuts.push((m0, m1));
                            // Find a guaranteed `!full` grid point in `[m0, m1] \ full_out`;
                            // every point in `[m0, m1]` already has `dl > near && dr > near`.
                            let mut found_witness = false;
                            let mut cur_u = m0;
                            let mut fi = iv.full_out.partition_point(|sp| sp[1] <= m0);
                            while cur_u < m1 {
                                let g_hi = if fi < iv.full_out.len() {
                                    iv.full_out[fi][0].min(m1)
                                } else {
                                    m1
                                };
                                if cur_u < g_hi {
                                    let j_lo = (cur_u * raw_steps).ceil().max(1.0);
                                    let j_hi = (g_hi * raw_steps).floor().min(raw_steps - 1.0);
                                    if j_lo <= j_hi {
                                        let u_pick = (j_lo / raw_steps).clamp(0.0, 1.0);
                                        witness_spans.push([u_pick, u_pick]);
                                        found_witness = true;
                                        break;
                                    }
                                }
                                if fi < iv.full_out.len() {
                                    cur_u = cur_u.max(iv.full_out[fi][1]);
                                    fi += 1;
                                } else {
                                    break;
                                }
                            }
                            if !found_witness {
                                let mut cur_in = m0;
                                let mut fi_in = iv.full_in.partition_point(|sp| sp[1] <= m0);
                                while cur_in < m1 {
                                    let g_hi = if fi_in < iv.full_in.len() {
                                        iv.full_in[fi_in][0].min(m1)
                                    } else {
                                        m1
                                    };
                                    if cur_in < g_hi {
                                        witness_spans.push([cur_in, g_hi]);
                                    }
                                    if fi_in < iv.full_in.len() {
                                        cur_in = cur_in.max(iv.full_in[fi_in][1]);
                                        fi_in += 1;
                                    } else {
                                        break;
                                    }
                                }
                            }
                        }
                        if !long_cuts.is_empty() {
                            let mut filtered =
                                Vec::<[f64; 2]>::with_capacity(spans.len() + witness_spans.len());
                            let mut ci = 0usize;
                            for [s0, s1] in spans {
                                let mut cur = s0;
                                while ci < long_cuts.len() && long_cuts[ci].1 <= cur {
                                    ci += 1;
                                }
                                let mut j = ci;
                                while j < long_cuts.len() {
                                    let (c_lo, c_hi) = long_cuts[j];
                                    if c_lo >= s1 {
                                        break;
                                    }
                                    if cur < c_lo {
                                        filtered.push([cur, c_lo]);
                                    }
                                    cur = cur.max(c_hi);
                                    if cur >= s1 {
                                        break;
                                    }
                                    j += 1;
                                }
                                if cur < s1 {
                                    filtered.push([cur, s1]);
                                }
                            }
                            filtered.extend(witness_spans);
                            spans = merge_param_spans(filtered);
                        }
                    }
                    Some(spans)
                }
            } else if let PathSeg::Line { a, b } = *sg
                && let Some(spans_fn) = params.line_spans
            {
                Some(spans_fn(a, b, ease_pad))
            } else if let PathSeg::Cubic { a, c1, c2, b } = *sg
                && is_linear_cubic(a, c1, c2, b)
                && let Some(spans_fn) = params.line_spans
            {
                Some(spans_fn(a, b, ease_pad))
            } else if let PathSeg::Cubic { a, c1, c2, b } = *sg
                && raw_steps > MAX_TIDY_SAMPLES_PER_SEG as f64
                && let Some(overlaps_fn) = params.box_overlaps
            {
                let covered_fn = params.box_covered;
                Some(cubic_active_spans(
                    a,
                    c1,
                    c2,
                    b,
                    raw_steps,
                    hid_margin,
                    &|q| overlaps_fn(q, ease_pad),
                    &|q| covered_fn.is_some_and(|f| f(q, ease_pad)),
                ))
            } else if let PathSeg::Arc {
                o,
                rx,
                ry,
                ph,
                t1,
                dt,
                ..
            } = *sg
                && raw_steps > MAX_TIDY_SAMPLES_PER_SEG as f64
                && let Some(overlaps_fn) = params.box_overlaps
            {
                let covered_fn = params.box_covered;
                Some(arc_active_spans(
                    o,
                    rx,
                    ry,
                    ph,
                    t1,
                    dt,
                    raw_steps,
                    hid_margin,
                    &|q| overlaps_fn(q, ease_pad),
                    &|q| covered_fn.is_some_and(|f| f(q, ease_pad)),
                ))
            } else {
                None
            };
            // Losslessly compress constant-visibility runs inside segment `k` (both streaming
            // mid-segment across spans and once finalized at segment end) while preserving exact
            // cumulative arc lengths `s`, `ext` stop points, `through` witnesses, `changed`
            // (`hid && !full`) witnesses, and `ease_pad` margins.
            let mut flush_start = seg_start_len;
            let mut saw_visible_in_seg = false;
            let compress_tail = |samples: &mut Vec<Sample>,
                                 seg_runs: &mut Vec<(usize, usize, bool, bool)>,
                                 flush_start: &mut usize,
                                 last_vis_s: &mut Option<f64>,
                                 cur_hid_start_s: &mut Option<f64>,
                                 saw_visible_in_seg: &mut bool,
                                 is_final: bool|
             -> bool {
                let range_start = *flush_start;
                let seg_end = samples.len();
                if seg_end <= range_start {
                    return false;
                }
                seg_runs.clear();
                let mut scan = range_start;
                while scan < seg_end {
                    let h0 = samples[scan].hid;
                    if !h0 {
                        *saw_visible_in_seg = true;
                    }
                    let mut run_end = scan + 1;
                    while run_end < seg_end && samples[run_end].hid == h0 {
                        run_end += 1;
                    }
                    seg_runs.push((scan, run_end, h0, false));
                    scan = run_end;
                }
                let limit_runs = if is_final {
                    seg_runs.len()
                } else {
                    seg_runs.len().saturating_sub(2)
                };
                let seg_all_hid = is_final
                    && !*saw_visible_in_seg
                    && seg_runs.len() == 1
                    && seg_runs[0].2
                    && (seg_end - seg_start_len) > 2;
                if params.scrap > 0.0 && seg_runs.len() >= 3 {
                    let last_ri = seg_runs.len() - 1;
                    let first_scrap_ri = usize::from(range_start == seg_start_len);
                    for run in &mut seg_runs[first_scrap_ri..last_ri] {
                        let (rs, re, rh, ref mut scrap_flag) = *run;
                        if !rh && samples[re - 1].s - samples[rs].s < params.scrap {
                            *scrap_flag = true;
                        }
                    }
                }

                let mut write = range_start;
                let mut ri = 0usize;
                while ri < limit_runs {
                    let (idx, run_end, h0, cur_is_scrap) = seg_runs[ri];
                    let run_len = run_end - idx;
                    if cur_is_scrap {
                        let mut end_ri = ri;
                        while end_ri + 2 < limit_runs && seg_runs[end_ri + 2].3 {
                            end_ri += 2;
                        }
                        if end_ri > ri {
                            let first_s = samples[idx];
                            let hid_sep = samples[seg_runs[ri + 1].0];
                            let last_e = samples[seg_runs[end_ri].1 - 1];
                            samples[write] = first_s;
                            write += 1;
                            samples[write] = hid_sep;
                            write += 1;
                            samples[write] = last_e;
                            write += 1;
                            *last_vis_s = Some(last_e.s);
                            *cur_hid_start_s = None;
                            ri = end_ri + 1;
                            continue;
                        }
                        samples[write] = samples[idx];
                        write += 1;
                        if run_len > 1 {
                            samples[write] = samples[run_end - 1];
                            write += 1;
                        }
                        *last_vis_s = Some(samples[run_end - 1].s);
                        *cur_hid_start_s = None;
                        ri += 1;
                        continue;
                    }

                    if !h0 {
                        if ease_pad == 0.0 && run_len > 2 {
                            samples[write] = samples[idx];
                            write += 1;
                            samples[write] = samples[run_end - 1];
                            write += 1;
                        } else if ease_pad > 0.0 && run_len > 2 {
                            let s_lo = samples[idx].s + ease_pad;
                            let s_hi = samples[run_end - 1].s - ease_pad;
                            for r in idx..run_end {
                                if r == idx
                                    || r + 1 == run_end
                                    || samples[r].s <= s_lo
                                    || samples[r].s >= s_hi
                                {
                                    samples[write] = samples[r];
                                    write += 1;
                                }
                            }
                        } else {
                            for r in idx..run_end {
                                samples[write] = samples[r];
                                write += 1;
                            }
                        }
                        *last_vis_s = Some(samples[run_end - 1].s);
                        *cur_hid_start_s = None;
                        ri += 1;
                        continue;
                    }

                    // Hidden run (`h0 == true`).
                    if idx == 0 {
                        *cur_hid_start_s = if closed {
                            None
                        } else {
                            Some(f64::NEG_INFINITY)
                        };
                    } else if idx > seg_start_len
                        || (seg_start_len > 0 && !samples[seg_start_len - 1].hid)
                    {
                        *cur_hid_start_s = Some(samples[idx].s);
                    }

                    if run_len <= 2 {
                        for r in idx..run_end {
                            samples[write] = samples[r];
                            write += 1;
                        }
                        ri += 1;
                        continue;
                    }

                    let left_in_seg = idx > seg_start_len;
                    let right_in_seg = run_end < seg_end;
                    let left_is_scrap = ri > 0 && seg_runs[ri - 1].3;
                    let right_is_scrap = right_in_seg && seg_runs[ri + 1].3;

                    // Exact forward `ext` stops when the preceding sample is visible inside `k`.
                    let mut keep_fwd: Option<usize> = None;
                    let mut keep_fwd_min: Option<usize> = None;
                    let mut keep_fwd_stop: Option<usize> = None;
                    let mut s_lo = f64::NEG_INFINITY;
                    if left_in_seg {
                        if params.ext > 0.0 && !left_is_scrap {
                            let ry_sample = samples[write - 1];
                            let mut least = if flat {
                                shown_sample(ry_sample, false)
                            } else {
                                0
                            };
                            for r in idx..run_end {
                                let d_s = samples[r].s - ry_sample.s;
                                if d_s >= params.ext {
                                    keep_fwd_stop = Some(r);
                                    break;
                                }
                                let full_r = eval_full(samples[r]);
                                if !(full_r || d_s < near) {
                                    keep_fwd_stop = Some(r);
                                    break;
                                }
                                if flat && params.cut.unwrap()(samples[r].p, 0.0) {
                                    let sz = shown_sample(samples[r], full_r);
                                    if sz > least {
                                        keep_fwd_stop = Some(r);
                                        break;
                                    }
                                    if sz < least {
                                        least = sz;
                                        keep_fwd_min = Some(r);
                                    }
                                }
                                keep_fwd = Some(r);
                            }
                        }
                    } else if hid_margin > 0.0 {
                        if let Some(vis_s) = *last_vis_s {
                            if samples[idx].s - vis_s < hid_margin {
                                s_lo = vis_s + hid_margin;
                            }
                        } else if closed && samples[idx].s < hid_margin {
                            s_lo = hid_margin;
                        }
                    }

                    // Exact backward `ext` stops when the following sample is visible inside `k`.
                    let mut keep_bwd: Option<usize> = None;
                    let mut keep_bwd_min: Option<usize> = None;
                    let mut keep_bwd_stop: Option<usize> = None;
                    let mut s_hi = f64::INFINITY;
                    if right_in_seg {
                        if params.ext > 0.0 && !right_is_scrap {
                            let rx_sample = samples[run_end];
                            let mut least = if flat {
                                shown_sample(rx_sample, false)
                            } else {
                                0
                            };
                            for r in (idx..run_end).rev() {
                                let d_s = rx_sample.s - samples[r].s;
                                if d_s >= params.ext {
                                    keep_bwd_stop = Some(r);
                                    break;
                                }
                                let full_r = eval_full(samples[r]);
                                if !(full_r || d_s < near) {
                                    keep_bwd_stop = Some(r);
                                    break;
                                }
                                if flat && params.cut.unwrap()(samples[r].p, 0.0) {
                                    let sz = shown_sample(samples[r], full_r);
                                    if sz > least {
                                        keep_bwd_stop = Some(r);
                                        break;
                                    }
                                    if sz < least {
                                        least = sz;
                                        keep_bwd_min = Some(r);
                                    }
                                }
                                keep_bwd = Some(r);
                            }
                        }
                    } else if hid_margin > 0.0 {
                        s_hi = samples[run_end - 1].s - hid_margin;
                    }

                    // Exact `through` witness for flat-cap slash cuts on interior hidden runs.
                    let mut keep_through_fail: Option<usize> = None;
                    if flat
                        && left_in_seg
                        && right_in_seg
                        && !left_is_scrap
                        && !right_is_scrap
                        && samples[run_end].s - samples[write - 1].s <= 2.0 * (near + params.cap)
                    {
                        let cut_fn = params.cut.unwrap();
                        for r in idx..run_end {
                            let full_r = eval_full(samples[r]);
                            if !cut_fn(samples[r].p, 0.0) || shown_sample(samples[r], full_r) == 0 {
                                keep_through_fail = Some(r);
                                break;
                            }
                        }
                    }

                    // Exact `hid && !full` witnesses for `changed` (`dl.min(dr) > near`).
                    let mut keep_p0: Option<usize> = None;
                    let mut keep_p1: Option<usize> = None;
                    let mut keep_p2: Option<usize> = None;
                    if let Some(s0) = *cur_hid_start_s {
                        for r in (idx + 1)..(run_end - 1) {
                            if samples[r].s - s0 > near && !eval_full(samples[r]) {
                                keep_p0 = Some(r);
                                break;
                            }
                        }
                    } else if right_in_seg {
                        let s_end = samples[run_end - 1].s;
                        for r in ((idx + 1)..(run_end - 1)).rev() {
                            if s_end - samples[r].s > near && !eval_full(samples[r]) {
                                keep_p0 = Some(r);
                                break;
                            }
                        }
                    } else {
                        let mid_s = 0.5 * (samples[idx].s + samples[run_end - 1].s);
                        let mut best_mid: Option<(usize, f64)> = None;
                        for r in (idx + 1)..(run_end - 1) {
                            if !eval_full(samples[r]) {
                                if keep_p0.is_none() {
                                    keep_p0 = Some(r);
                                }
                                keep_p2 = Some(r);
                                let d_mid = (samples[r].s - mid_s).abs();
                                if best_mid.is_none_or(|(_, bd)| d_mid < bd) {
                                    best_mid = Some((r, d_mid));
                                }
                            }
                        }
                        keep_p1 = best_mid.map(|(r, _)| r);
                    }

                    for r in idx..run_end {
                        if r == idx
                            || r + 1 == run_end
                            || Some(r) == keep_fwd
                            || Some(r) == keep_fwd_min
                            || Some(r) == keep_fwd_stop
                            || Some(r) == keep_bwd
                            || Some(r) == keep_bwd_min
                            || Some(r) == keep_bwd_stop
                            || Some(r) == keep_through_fail
                            || Some(r) == keep_p0
                            || Some(r) == keep_p1
                            || Some(r) == keep_p2
                            || samples[r].s <= s_lo
                            || samples[r].s >= s_hi
                        {
                            samples[write] = samples[r];
                            write += 1;
                        }
                    }
                    ri += 1;
                }
                if !is_final {
                    *flush_start = write;
                    for &(r_idx, r_end, r_h0, _) in &seg_runs[limit_runs..] {
                        let r_len = r_end - r_idx;
                        if r_len <= 256 {
                            for r in r_idx..r_end {
                                samples[write] = samples[r];
                                write += 1;
                            }
                        } else if !r_h0 {
                            // Incrementally compress an open visible run while retaining
                            // start/end samples and both `ease_pad` margins.
                            if ease_pad == 0.0 {
                                samples[write] = samples[r_idx];
                                write += 1;
                                samples[write] = samples[r_end - 1];
                                write += 1;
                            } else {
                                let s_lo = samples[r_idx].s + ease_pad;
                                let s_hi = samples[r_end - 1].s - ease_pad;
                                for r in r_idx..r_end {
                                    if r == r_idx
                                        || r + 1 == r_end
                                        || samples[r].s <= s_lo
                                        || samples[r].s >= s_hi
                                    {
                                        samples[write] = samples[r];
                                        write += 1;
                                    }
                                }
                            }
                        } else {
                            // Incrementally compress an open hidden run while retaining
                            // start/end `hid_margin` bands and `hid && !full` witnesses.
                            if r_idx == 0 {
                                *cur_hid_start_s = if closed {
                                    None
                                } else {
                                    Some(f64::NEG_INFINITY)
                                };
                            } else if r_idx > seg_start_len
                                || (seg_start_len > 0 && !samples[seg_start_len - 1].hid)
                            {
                                *cur_hid_start_s = Some(samples[r_idx].s);
                            }
                            let s_lo = if hid_margin > 0.0 {
                                samples[r_idx].s + hid_margin
                            } else {
                                f64::NEG_INFINITY
                            };
                            let s_hi = if hid_margin > 0.0 {
                                samples[r_end - 1].s - hid_margin
                            } else {
                                f64::INFINITY
                            };
                            let mut keep_p0: Option<usize> = None;
                            let mut keep_p1: Option<usize> = None;
                            let mut keep_p2: Option<usize> = None;
                            if let Some(s0) = *cur_hid_start_s {
                                for r in (r_idx + 1)..(r_end - 1) {
                                    if samples[r].s - s0 > near && !eval_full(samples[r]) {
                                        keep_p0 = Some(r);
                                        break;
                                    }
                                }
                            } else {
                                let mid_s = 0.5 * (samples[r_idx].s + samples[r_end - 1].s);
                                let mut best_mid: Option<(usize, f64)> = None;
                                for r in (r_idx + 1)..(r_end - 1) {
                                    if !eval_full(samples[r]) {
                                        if keep_p0.is_none() {
                                            keep_p0 = Some(r);
                                        }
                                        keep_p2 = Some(r);
                                        let d_mid = (samples[r].s - mid_s).abs();
                                        if best_mid.is_none_or(|(_, bd)| d_mid < bd) {
                                            best_mid = Some((r, d_mid));
                                        }
                                    }
                                }
                                keep_p1 = best_mid.map(|(r, _)| r);
                            }
                            for r in r_idx..r_end {
                                if r == r_idx
                                    || r + 1 == r_end
                                    || Some(r) == keep_p0
                                    || Some(r) == keep_p1
                                    || Some(r) == keep_p2
                                    || samples[r].s <= s_lo
                                    || samples[r].s >= s_hi
                                {
                                    samples[write] = samples[r];
                                    write += 1;
                                }
                            }
                        }
                    }
                }
                samples.truncate(write);
                seg_all_hid
            };

            if let Some(spans) = spans_opt {
                if spans.is_empty() {
                    if k == 0 {
                        push_seg_sample(&mut samples, 0.0, None);
                    }
                    push_seg_sample(
                        &mut samples,
                        1.0,
                        matches!(*sg, PathSeg::Line { .. }).then_some(l),
                    );
                    if let Some(last) = samples.last()
                        && !last.hid
                    {
                        last_vis_s = Some(last.s);
                        cur_hid_start_s = None;
                    }
                    prev_hid_tail = None;
                    continue;
                }
                if k == 0 {
                    push_seg_sample(&mut samples, 0.0, None);
                }
                for [t0, t1] in spans {
                    let j_lo = (t0 * raw_steps).floor().max(0.0);
                    let j_hi = (t1 * raw_steps).ceil().min(raw_steps);
                    let span = (j_hi - j_lo).max(0.0);
                    if span <= MAX_TIDY_SAMPLES_PER_SEG as f64 && j_hi <= 4_503_599_627_370_496.0 {
                        let lo_i = (j_lo as u64).max(u64::from(k > 0));
                        let hi_i = j_hi as u64;
                        for j in lo_i..=hi_i {
                            let u = (j as f64 / raw_steps).min(1.0);
                            if (u > 0.0 || (k == 0 && samples.is_empty()))
                                && samples.last().is_none_or(|prev| prev.k != k || u > prev.u)
                            {
                                push_seg_sample(&mut samples, u, None);
                            }
                        }
                    } else {
                        let count = (span.ceil().max(2.0) as usize).min(MAX_TIDY_SAMPLES_PER_SEG);
                        let mut prev_coarse: Option<(f64, bool)> = None;
                        let pad_j = ((hid_margin.max(ease_pad).max(params.scrap) / 0.05).ceil()
                            as u64)
                            .clamp(16, 512);
                        for s_i in 0..=count {
                            let jf = (j_lo + span * (s_i as f64 / count as f64)).round();
                            let u = (jf / raw_steps).clamp(0.0, 1.0);
                            if let Some((pjf, phid)) = prev_coarse
                                && jf > pjf + 1.0
                                && jf <= 4_503_599_627_370_496.0
                            {
                                let cur_hid = under(seg_at(sg, u), 0.0);
                                if cur_hid != phid {
                                    let a_j = pjf as u64;
                                    let b_j = jf as u64;
                                    if b_j - a_j <= 256 {
                                        for j in (a_j + 1)..b_j {
                                            let ur = (j as f64 / raw_steps).clamp(0.0, 1.0);
                                            if (ur > 0.0 || (k == 0 && samples.is_empty()))
                                                && samples
                                                    .last()
                                                    .is_none_or(|prev| prev.k != k || ur > prev.u)
                                            {
                                                push_seg_sample(&mut samples, ur, None);
                                            }
                                        }
                                    } else {
                                        let mut lo_b = a_j;
                                        let mut hi_b = b_j;
                                        while hi_b - lo_b > 1 {
                                            let mid_b = lo_b + (hi_b - lo_b) / 2;
                                            let mh = under(
                                                seg_at(
                                                    sg,
                                                    (mid_b as f64 / raw_steps).clamp(0.0, 1.0),
                                                ),
                                                0.0,
                                            );
                                            if mh == phid {
                                                lo_b = mid_b;
                                            } else {
                                                hi_b = mid_b;
                                            }
                                        }
                                        let r_lo = lo_b.saturating_sub(pad_j).max(a_j + 1);
                                        let r_hi = hi_b.saturating_add(pad_j).min(b_j - 1);
                                        for j in r_lo..=r_hi {
                                            let ur = (j as f64 / raw_steps).clamp(0.0, 1.0);
                                            if (ur > 0.0 || (k == 0 && samples.is_empty()))
                                                && samples
                                                    .last()
                                                    .is_none_or(|prev| prev.k != k || ur > prev.u)
                                            {
                                                push_seg_sample(&mut samples, ur, None);
                                            }
                                        }
                                    }
                                }
                            }
                            if (u > 0.0 || (k == 0 && samples.is_empty()))
                                && samples.last().is_none_or(|prev| prev.k != k || u > prev.u)
                            {
                                push_seg_sample(&mut samples, u, None);
                            }
                            if let Some(last) = samples.last() {
                                prev_coarse = Some((jf, last.hid));
                            }
                        }
                    }
                    if samples.len() - flush_start >= 1024 {
                        compress_tail(
                            &mut samples,
                            &mut seg_runs,
                            &mut flush_start,
                            &mut last_vis_s,
                            &mut cur_hid_start_s,
                            &mut saw_visible_in_seg,
                            false,
                        );
                    }
                }
                if samples
                    .last()
                    .is_none_or(|prev| prev.k != k || prev.u < 1.0)
                {
                    push_seg_sample(&mut samples, 1.0, None);
                }
            } else {
                let n = (raw_steps as usize).clamp(2, MAX_TIDY_SAMPLES_PER_SEG);
                let j_start = usize::from(k > 0);
                for j in j_start..=n {
                    let u = j as f64 / n as f64;
                    push_seg_sample(&mut samples, u, None);
                }
            }

            let seg_all_hid = compress_tail(
                &mut samples,
                &mut seg_runs,
                &mut flush_start,
                &mut last_vis_s,
                &mut cur_hid_start_s,
                &mut saw_visible_in_seg,
                true,
            );

            // If segment `k` extended the previous segment's hidden tail by more than
            // `hid_margin`, collapse the previous segment's saved tail buffer to its endpoint
            // while preserving any `hid && !full` witness for `changed`.
            if seg_all_hid
                && hid_margin > 0.0
                && let Some((prev_tail_start, prev_tail_end)) = prev_hid_tail
                && prev_tail_end == seg_start_len
                && prev_tail_end > prev_tail_start + 1
                && samples.last().unwrap().s - samples[prev_tail_end - 1].s > hid_margin
            {
                let mut keep_partial: Option<Sample> = None;
                if let Some(s0) = cur_hid_start_s {
                    for q in &samples[prev_tail_start..(prev_tail_end - 1)] {
                        if q.hid && q.s - s0 > near && !under(q.p, params.cap) {
                            changed = true;
                            break;
                        }
                    }
                } else {
                    for q in samples[prev_tail_start..(prev_tail_end - 1)].iter().rev() {
                        if q.hid && !under(q.p, params.cap) {
                            keep_partial = Some(*q);
                            break;
                        }
                    }
                }
                let prev_end_sample = samples[prev_tail_end - 1];
                if let Some(pq) = keep_partial {
                    samples[prev_tail_start] = pq;
                    samples[prev_tail_start + 1] = prev_end_sample;
                    samples.drain((prev_tail_start + 2)..prev_tail_end);
                } else {
                    samples[prev_tail_start] = prev_end_sample;
                    samples.drain((prev_tail_start + 1)..prev_tail_end);
                }
            }
            prev_hid_tail = if seg_all_hid && hid_margin > 0.0 {
                let new_seg_start = samples.iter().rposition(|q| q.k != k).map_or(0, |p| p + 1);
                let seg_start_s = samples[new_seg_start].s;
                let tail_s_cut =
                    (samples.last().unwrap().s - hid_margin).max(seg_start_s + hid_margin);
                let tail_start = samples[new_seg_start..]
                    .iter()
                    .position(|q| q.s > tail_s_cut)
                    .map_or(samples.len(), |off| new_seg_start + off);
                Some((tail_start.max(new_seg_start + 1), samples.len()))
            } else {
                None
            };
        }
        let t_len = samples.len();
        if t_len == 0 {
            continue;
        }
        let k_len = segs.len();
        let sample_s: Vec<f64> = samples.iter().map(|q| q.s).collect();
        let total = sample_s[t_len - 1];
        let idx_of = |x: isize| x.rem_euclid(t_len as isize) as usize;
        let arc_len = |x: isize, y: isize| -> f64 {
            let fx = x.div_euclid(t_len as isize) as f64;
            let fy = y.div_euclid(t_len as isize) as f64;
            (fy - fx) * total + sample_s[idx_of(y)] - sample_s[idx_of(x)]
        };
        let build_path = |x: isize, y: isize, samples_ref: &[Sample]| -> String {
            #[derive(Clone, Copy)]
            struct Grp {
                k: usize,
                u0: f64,
                u1: f64,
            }
            let mut groups = Vec::<Grp>::new();
            for z in x..=y {
                let q = samples_ref[idx_of(z)];
                if let Some(last) = groups.last_mut()
                    && last.k == q.k
                {
                    last.u1 = q.u;
                } else {
                    groups.push(Grp {
                        k: q.k,
                        u0: if groups.is_empty() { q.u } else { 0.0 },
                        u1: q.u,
                    });
                }
            }
            let p0 = seg_at(&segs[groups[0].k], groups[0].u0);
            let mut s_out = String::from("M");
            push_num(&mut s_out, p0[0]);
            s_out.push(' ');
            push_num(&mut s_out, p0[1]);
            for r in groups {
                if r.u1 > r.u0 {
                    s_out.push_str(&seg_piece(&segs[r.k], r.u0, r.u1));
                }
            }
            s_out
        };

        if !samples.iter().any(|q| q.hid) {
            let mut s_out = build_path(0, (t_len - 1) as isize, &samples);
            if closed {
                s_out.push('Z');
            }
            sub_outs.push(s_out);
            continue;
        }

        for q in &mut samples {
            q.full = q.hid && under(q.p, params.cap);
        }
        let near = 1.5 * params.cap;
        if !closed
            && ((samples[0].hid && !samples[0].full)
                || (samples[t_len - 1].hid && !samples[t_len - 1].full))
        {
            changed = true;
        }
        let mut x = 0isize;
        while (x as usize) < t_len && !changed {
            let xu = x as usize;
            if samples[xu].hid && !samples[xu].full {
                let mut l = x;
                let mut r = x;
                let l_bound = if closed { x - t_len as isize } else { 0 };
                let r_bound = if closed {
                    x + t_len as isize
                } else {
                    (t_len - 1) as isize
                };
                while l > l_bound && samples[idx_of(l - 1)].hid {
                    l -= 1;
                }
                while r < r_bound && samples[idx_of(r + 1)].hid {
                    r += 1;
                }
                let dl = if !closed && l == 0 {
                    f64::INFINITY
                } else {
                    arc_len(l, x)
                };
                let dr = if !closed && r == (t_len - 1) as isize {
                    f64::INFINITY
                } else {
                    arc_len(x, r)
                };
                if dl.min(dr) > near {
                    changed = true;
                }
            }
            x += 1;
        }

        let mut runs = Vec::<[isize; 2]>::new();
        for xu in 0..t_len {
            if !samples[xu].hid && (xu == 0 || samples[xu - 1].hid) {
                let mut yu = xu;
                while yu + 1 < t_len && !samples[yu + 1].hid {
                    yu += 1;
                }
                runs.push([xu as isize, yu as isize]);
            }
        }
        if closed
            && runs.len() > 1
            && runs[0][0] == 0
            && runs.last().unwrap()[1] == (t_len - 1) as isize
        {
            let first = runs.remove(0);
            runs.last_mut().unwrap()[1] = first[1] + t_len as isize;
        }

        let ang = |k: usize, u: f64| -> f64 {
            let sg = &segs[k];
            let p = seg_at(sg, (u - 0.002).max(0.0));
            let q = seg_at(sg, (u + 0.002).min(1.0));
            (q[1] - p[1]).atan2(q[0] - p[0])
        };
        let bend = |a: f64, b: f64| (b - a).sin().atan2((b - a).cos()).abs();
        let is_straight = |k: usize| matches!(segs[k], PathSeg::Line { .. });
        let turn_of = |k: usize| -> f64 {
            let mut t = 0.0;
            for j in 1..=16 {
                t += bend(ang(k, (j - 1) as f64 / 16.0), ang(k, j as f64 / 16.0));
            }
            t
        };
        let is_corner = |k: usize, k2: usize| {
            !is_straight(k) || !is_straight(k2) || bend(ang(k, 1.0), ang(k2, 0.0)) > PI / 6.0
        };

        if let Some(cut_fn) = params.cut
            && params.miter > 0.0
        {
            let mut poke_zero = false;
            for xu in 0..t_len {
                let q = samples[xu];
                let k2_opt = if (q.u - 1.0).abs() < 1e-12 {
                    if q.k + 1 < k_len {
                        Some(q.k + 1)
                    } else if closed {
                        Some(0)
                    } else {
                        None
                    }
                } else {
                    None
                };
                let Some(k2) = k2_opt else {
                    continue;
                };
                if !cut_fn(q.p, 0.0) {
                    continue;
                }
                let a = ang(q.k, 1.0);
                let b = ang(k2, 0.0);
                let turn = bend(a, b);
                if turn < 0.1 || 1.0 / (turn * 0.5).cos() > params.miter {
                    continue;
                }
                let o = if (b - a).sin() > 0.0 {
                    params.cap
                } else {
                    -params.cap
                };
                let n1 = [a.sin() * o, -a.cos() * o];
                let n2 = [b.sin() * o, -b.cos() * o];
                let m = 1.0 / (1.0 + (n1[0] * n2[0] + n1[1] * n2[1]) / (params.cap * params.cap));
                let at_pt = |v: [f64; 2]| [q.p[0] + v[0], q.p[1] + v[1]];
                let poke = cut_fn(at_pt(n1), 0.0)
                    && cut_fn(at_pt(n2), 0.0)
                    && !under(at_pt([(n1[0] + n2[0]) * m, (n1[1] + n2[1]) * m]), 0.0);
                samples[xu].poke = poke;
                if poke {
                    changed = true;
                    if closed && xu + 1 == t_len {
                        poke_zero = true;
                    }
                }
            }
            if poke_zero {
                samples[0].poke = true;
            }
        }

        const SMALL: f64 = 2.5;
        const BOX: f64 = (2.0 * PI) / 3.0 + 0.05;
        #[derive(Clone, Copy)]
        struct CurveInfo {
            e: isize,
            l: f64,
            turn: f64,
        }
        let step_fn =
            |a: isize, dir0: isize, lim: isize, samples_ref: &[Sample]| -> (usize, isize, bool) {
                let k = samples_ref[idx_of(if dir0 > 0 { a + 1 } else { a })].k;
                let mut e = a + dir0;
                if dir0 > 0 {
                    while e < lim
                        && !(samples_ref[idx_of(e)].k == k
                            && (samples_ref[idx_of(e)].u - 1.0).abs() < 1e-12)
                    {
                        e += 1;
                    }
                } else {
                    while e > lim && samples_ref[idx_of(e)].k == k {
                        e -= 1;
                    }
                }
                let done = if dir0 > 0 {
                    e >= lim
                } else {
                    samples_ref[idx_of(e)].k == k || e <= lim
                };
                let next_k = k as isize + dir0;
                (
                    k,
                    e,
                    done || (!closed && (next_k < 0 || next_k >= k_len as isize)),
                )
            };
        let curves_fn =
            |a: isize, dir0: isize, lim: isize, samples_ref: &[Sample]| -> Option<CurveInfo> {
                let mut e = a;
                let mut l = 0.0;
                let mut turn = 0.0;
                loop {
                    let (st_k, st_e, st_done) = step_fn(e, dir0, lim, samples_ref);
                    if is_straight(st_k) {
                        break;
                    }
                    if st_done {
                        return None;
                    }
                    l += arc_len(e.min(st_e), e.max(st_e)).abs();
                    turn += turn_of(st_k);
                    e = st_e;
                }
                if e == a {
                    None
                } else {
                    Some(CurveInfo { e, l, turn })
                }
            };
        let reach_fn = |c: CurveInfo| -> f64 {
            if c.turn > 0.1 {
                (c.l / c.turn) * (c.turn.min(2.6) * 0.5).tan()
            } else {
                0.0
            }
        };
        let by_point = |c: Option<CurveInfo>| -> bool {
            c.is_some_and(|ci| ci.turn < BOX && (params.styled || (ease > 0.0 && ci.l < SMALL)))
        };
        let taken_fn = |x_in: isize, dir: isize, samples_ref: &[Sample]| -> f64 {
            let mut e = x_in;
            let mut z = x_in;
            while (z - x_in).unsigned_abs() < t_len
                && (closed || (z >= 0 && (z as usize) < t_len))
                && !is_straight(samples_ref[idx_of(z)].k)
            {
                e = z;
                z -= dir;
            }
            arc_len(x_in.min(e), x_in.max(e)).abs()
        };
        let eased_fn = |e: isize, x_in: isize, over: f64| -> isize {
            let r = EASE * ease;
            if !(r > 0.0) || over >= r {
                return x_in;
            }
            let l = arc_len(x_in.min(e), x_in.max(e)).abs();
            let want = (l * over) / r;
            let mut z = e;
            let step_sgn = (x_in - e).signum();
            while z != x_in && arc_len(z.min(e), z.max(e)).abs() < want {
                z += step_sgn;
            }
            z
        };
        let back_fn = |x_in: isize, y_lim: isize, dir: isize, samples_ref: &[Sample]| -> isize {
            let (st_k0, st_e0, st_done0) = step_fn(x_in, dir, y_lim, samples_ref);
            if st_done0 {
                return x_in;
            }
            if is_straight(st_k0) {
                let mut e;
                let mut cur_st = (st_k0, st_e0, st_done0);
                loop {
                    let (k, next_e, done) = cur_st;
                    e = next_e;
                    let side_len = arc_len(x_in.min(e), x_in.max(e)).abs();
                    if done
                        || side_len >= params.hook + if params.styled { 0.0 } else { EASE * ease }
                    {
                        return x_in;
                    }
                    let k2 = (k as isize + dir).rem_euclid(k_len as isize) as usize;
                    if if dir > 0 {
                        is_corner(k, k2)
                    } else {
                        is_corner(k2, k)
                    } {
                        break;
                    }
                    cur_st = step_fn(e, dir, y_lim, samples_ref);
                }
                let side_len = arc_len(x_in.min(e), x_in.max(e)).abs();
                let c = curves_fn(e, dir, y_lim, samples_ref);
                if by_point(c) {
                    let ci = c.unwrap();
                    return if reach_fn(ci) + side_len >= params.hook {
                        x_in
                    } else {
                        ci.e
                    };
                }
                if side_len >= params.hook {
                    return match c {
                        Some(ci) if ci.l >= SMALL => eased_fn(e, x_in, side_len - params.hook),
                        _ => x_in,
                    };
                }
                return match c {
                    Some(ci) if ci.l < SMALL && ci.turn < BOX => ci.e,
                    _ => e,
                };
            }
            let Some(c) = curves_fn(x_in, dir, y_lim, samples_ref) else {
                return x_in;
            };
            if c.l >= params.hook || c.turn >= BOX {
                return x_in;
            }
            let off = taken_fn(x_in, dir, samples_ref);
            let all = CurveInfo {
                e: c.e,
                l: c.l + off,
                turn: c.turn,
            };
            if by_point(Some(all)) && reach_fn(all) - off >= params.hook {
                x_in
            } else {
                c.e
            }
        };

        let shown_at = |x_in: isize, samples_mut: &mut [Sample]| -> u8 {
            let idx = idx_of(x_in);
            if !flat || samples_mut[idx].full {
                return 0;
            }
            if let Some(s_val) = samples_mut[idx].shown {
                return s_val;
            }
            let q = samples_mut[idx];
            let t = ang(q.k, q.u);
            let nx = (-t.sin() * params.cap) / 8.0;
            let ny = (t.cos() * params.cap) / 8.0;
            let cut_fn = params.cut.unwrap();
            let mut cnt = 0u8;
            for j in -8..=8 {
                if !cut_fn([q.p[0] + nx * j as f64, q.p[1] + ny * j as f64], 0.0) {
                    cnt += 1;
                }
            }
            samples_mut[idx].shown = Some(cnt);
            cnt
        };

        #[derive(Clone, Copy)]
        struct TidyPiece {
            a: isize,
            b: isize,
            a0: isize,
            b0: isize,
            cut_a: bool,
            cut_b: bool,
        }
        let mut pieces = Vec::<TidyPiece>::new();
        for [rx, ry] in runs {
            let mut a = rx;
            let mut b = ry;
            let cut_a = closed || rx > 0;
            let cut_b = closed || ry < (t_len - 1) as isize;
            if arc_len(rx, ry) < params.scrap && (cut_a || cut_b) {
                changed = true;
                continue;
            }
            if cut_a {
                a = back_fn(rx, ry, 1, &samples);
            }
            if cut_b {
                b = back_fn(ry, a, -1, &samples);
            }
            if b <= a
                || arc_len(a, b) < params.scrap
                || (ease > 0.0
                    && cut_a
                    && cut_b
                    && a != rx
                    && b != ry
                    && arc_len(a, b) < 0.6 * arc_len(rx, ry))
            {
                a = rx;
                b = ry;
            }
            if a != rx || b != ry {
                changed = true;
            }
            let a0 = a;
            let b0 = b;

            let mut least = shown_at(rx, &mut samples);
            if cut_a && a == rx {
                while closed || a > 0 {
                    let z = a - 1;
                    let zi = idx_of(z);
                    let ok = if !samples[zi].hid || samples[zi].poke {
                        false
                    } else if !flat || !params.cut.unwrap()(samples[zi].p, 0.0) {
                        true
                    } else {
                        let sz = shown_at(z, &mut samples);
                        least = least.min(sz);
                        least == sz
                    };
                    if !ok
                        || arc_len(z, rx) >= params.ext
                        || !(samples[zi].full || arc_len(z, rx) < near)
                    {
                        break;
                    }
                    a -= 1;
                }
            }
            least = shown_at(ry, &mut samples);
            if cut_b && b == ry {
                while closed || b < (t_len - 1) as isize {
                    let z = b + 1;
                    let zi = idx_of(z);
                    let ok = if !samples[zi].hid || samples[zi].poke {
                        false
                    } else if !flat || !params.cut.unwrap()(samples[zi].p, 0.0) {
                        true
                    } else {
                        let sz = shown_at(z, &mut samples);
                        least = least.min(sz);
                        least == sz
                    };
                    if !ok
                        || arc_len(ry, z) >= params.ext
                        || !(samples[zi].full || arc_len(ry, z) < near)
                    {
                        break;
                    }
                    b += 1;
                }
            }
            pieces.push(TidyPiece {
                a,
                b,
                a0,
                b0,
                cut_a,
                cut_b,
            });
        }

        if flat {
            let cut_fn = params.cut.unwrap();
            let through = |x_in: isize, y_in: isize, samples_mut: &mut [Sample]| -> bool {
                if arc_len(x_in, y_in) > 2.0 * (near + params.cap) {
                    return false;
                }
                for z in (x_in + 1)..y_in {
                    let zi = idx_of(z);
                    if !cut_fn(samples_mut[zi].p, 0.0)
                        || samples_mut[zi].poke
                        || shown_at(z, samples_mut) == 0
                    {
                        return false;
                    }
                }
                true
            };
            let mut idx = 0usize;
            while idx + 1 < pieces.len() {
                let p = pieces[idx];
                let q = pieces[idx + 1];
                if p.cut_b && q.cut_a && through(p.b0, q.a0, &mut samples) {
                    pieces[idx].b = q.b;
                    pieces[idx].b0 = q.b0;
                    pieces[idx].cut_b = q.cut_b;
                    pieces.remove(idx + 1);
                } else {
                    idx += 1;
                }
            }
            if closed && !pieces.is_empty() {
                let last_idx = pieces.len() - 1;
                let p = pieces[last_idx];
                let q = pieces[0];
                if through(p.b0, q.a0 + t_len as isize, &mut samples) {
                    if pieces.len() == 1 {
                        let mut closed_str = build_path(0, (t_len - 1) as isize, &samples);
                        closed_str.push('Z');
                        sub_outs.push(closed_str);
                        continue;
                    }
                    pieces[last_idx].b = q.b + t_len as isize;
                    pieces[last_idx].b0 = q.b0 + t_len as isize;
                    pieces[last_idx].cut_b = q.cut_b;
                    pieces.remove(0);
                }
            }
        }

        let mut sub_s = String::new();
        for p in pieces {
            sub_s.push_str(&build_path(p.a, p.b, &samples));
        }
        sub_outs.push(sub_s);
    }

    if changed || params.always {
        Some(sub_outs.join(""))
    } else {
        None
    }
}
