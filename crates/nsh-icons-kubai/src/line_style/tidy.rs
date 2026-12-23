//! Clean cut tidying for line variants (`styles/line/tidy.mjs`).

use std::f64::consts::PI;

use crate::svg_path::push_num;

use super::{
    ActiveStyle, CornerCfg, band_cap, clear_of, gap_of,
    geom::{
        AccelPolys, PathSeg, RawLayer, parse_path, seg_at, seg_piece, segs_of_normalized,
        trim_for_badge, flatten,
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
        let cut_fn = |p: [f64; 2], e: f64| masks.iter().filter(|f| f.is_cut()).any(|f| f.test(p, e));

        let tidied = tidy_runs(
            &l.d,
            &under_fn,
            TidyRunParams {
                hook: opts.hook,
                scrap: opts.scrap,
                styled: opts.styled,
                ext: 2.0 * s + gap,
                cap: h,
                always: false,
                cut: if has_slash_cuts { Some(&cut_fn) } else { None },
                miter,
                flat,
                style,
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
}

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
        let mut samples = Vec::<Sample>::new();
        for (k, sg) in segs.iter().enumerate() {
            let mut l = 0.0_f64;
            for j in 1..=16 {
                l += dist(
                    seg_at(sg, (j - 1) as f64 / 16.0),
                    seg_at(sg, j as f64 / 16.0),
                );
            }
            let n = (l / 0.05).ceil().max(8.0) as usize;
            let j_start = usize::from(k > 0);
            for j in j_start..=n {
                let u = j as f64 / n as f64;
                let p = seg_at(sg, u);
                let s_acc = samples
                    .last()
                    .map_or(0.0, |prev| prev.s + dist(prev.p, p));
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
            }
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
        if !closed && ((samples[0].hid && !samples[0].full) || (samples[t_len - 1].hid && !samples[t_len - 1].full)) {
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
        let step_fn = |a: isize, dir0: isize, lim: isize, samples_ref: &[Sample]| -> (usize, isize, bool) {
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
        let curves_fn = |a: isize, dir0: isize, lim: isize, samples_ref: &[Sample]| -> Option<CurveInfo> {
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
                    if done || side_len >= params.hook + if params.styled { 0.0 } else { EASE * ease }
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
