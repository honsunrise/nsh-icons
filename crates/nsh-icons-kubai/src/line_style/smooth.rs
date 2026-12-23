//! Smoothed rounded-corner polygon generation (`styles/line/smooth.mjs`) and
//! open-outline helpers (`openBox`, `backTri`, `toEnds`).

use std::f64::consts::PI;

use crate::svg_path::push_num;

use super::{ActiveStyle, CornerCfg};

pub(crate) const CORNER_RUN: f64 = 1.8;
pub(crate) const CORNER_C1: f64 = 1.057;
pub(crate) const FORM_CURVE: f64 = 4.6;
pub(crate) const FORM_BAR: f64 = 3.4;

const EDGE: f64 = 0.01;
const SIDE: f64 = 0.06;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum CornerMode {
    #[default]
    Auto,
    Corner,
    Form,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct PolyPt {
    pub x: f64,
    pub y: f64,
    pub c: f64,
    pub mode: CornerMode,
    pub follow: Option<f64>,
    pub arc: bool,
    pub blunt: bool,
    pub square: bool,
}

#[derive(Clone, Copy, Debug)]
struct CornerGeo {
    back: [f64; 2],
    fwd: [f64; 2],
    half: f64,
    tan: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum KeptKind {
    No,
    Yes,
    Tip,
}

pub(crate) fn map_radius(c: f64, cfg: &CornerCfg) -> f64 {
    if !(c > 0.0) {
        return c;
    }
    let mut r = (c * cfg.scale).min(cfg.max);
    r = r.max(c.min(cfg.min));
    r.max(0.0)
}

fn seg_len(a: &PolyPt, b: &PolyPt) -> f64 {
    (b.x - a.x).hypot(b.y - a.y)
}

fn corners_of(pts: &[PolyPt], open: bool) -> Vec<CornerGeo> {
    let n = pts.len();
    pts.iter()
        .enumerate()
        .map(|(i, p)| {
            let a = &pts[(i + n - 1) % n];
            let b = &pts[(i + 1) % n];
            let la = seg_len(a, p).max(1e-12);
            let lb = seg_len(p, b).max(1e-12);
            let back = [(a.x - p.x) / la, (a.y - p.y) / la];
            let fwd = [(b.x - p.x) / lb, (b.y - p.y) / lb];
            let dot = (back[0] * fwd[0] + back[1] * fwd[1]).clamp(-1.0, 1.0);
            let half = dot.acos() * 0.5;
            let is_end = open && (i == 0 || i + 1 == n);
            let tan = if p.c > 0.0 && !is_end {
                p.c / half.tan()
            } else {
                0.0
            };
            CornerGeo {
                back,
                fwd,
                half,
                tan,
            }
        })
        .collect()
}

fn edge_share(pts: &[PolyPt], geo: &[CornerGeo], i: usize, j: usize) -> f64 {
    let t = geo[i].tan + geo[j].tan;
    if t != 0.0 {
        (seg_len(&pts[i], &pts[j]) * geo[i].tan) / t
    } else {
        0.0
    }
}

fn kept_corners(
    pts: &[PolyPt],
    shape: f64,
    tip: f64,
    geo: &[CornerGeo],
    open: bool,
    half0: f64,
) -> Vec<KeptKind> {
    let n = pts.len();
    let tip_rad = (tip * PI) / 180.0;
    // Allow 1e-4 rad (~0.006°) tolerance so 60° equilateral triangles quantized to 1e-6 do not jitter below tip=60°.
    let tip_thr = tip_rad - 1e-4;
    let pointed = geo
        .iter()
        .any(|g| g.tan > 0.0 && 2.0 * g.half < tip_thr);

    let mut kept: Vec<KeptKind> = geo
        .iter()
        .enumerate()
        .map(|(i, g)| {
            if !(g.tan > 0.0) {
                return KeptKind::No;
            }
            let point = if 2.0 * g.half < tip_thr
                || (pointed && 2.0 * g.half < PI * 0.5 - 1e-6)
            {
                KeptKind::Tip
            } else {
                KeptKind::No
            };
            let prev = (i + n - 1) % n;
            let next = (i + 1) % n;
            let mut sides = Vec::with_capacity(2);
            for j in [prev, next] {
                if !(open && (j == 0 || j + 1 == n)) {
                    sides.push(j);
                }
            }
            if sides.is_empty() || !shape.is_finite() {
                return point;
            }
            let outer = pts[i].c + half0;
            let bar = sides.iter().any(|&j| {
                (pts[j].c - pts[i].c).abs() < 0.01
                    && geo[j].tan > 0.0
                    && edge_share(pts, geo, i, j) <= g.tan + 1e-6
            });
            if bar && outer > FORM_BAR {
                return KeptKind::Yes;
            }
            let min_share = sides
                .iter()
                .map(|&j| edge_share(pts, geo, i, j))
                .fold(f64::INFINITY, f64::min);
            let min_side = sides
                .iter()
                .map(|&j| seg_len(&pts[j], &pts[i]))
                .fold(f64::INFINITY, f64::min);
            if outer > FORM_CURVE && (min_share <= g.tan + 1e-6 || g.tan / min_side > shape) {
                KeptKind::Yes
            } else {
                point
            }
        })
        .collect();

    let snapshot = kept.clone();
    for i in 0..n {
        if snapshot[i] == KeptKind::Yes
            && pts.iter().enumerate().any(|(j, q)| {
                j != i
                    && geo[j].tan > 0.0
                    && snapshot[j] == KeptKind::No
                    && (q.c - pts[i].c).abs() < 0.01
            })
        {
            kept[i] = KeptKind::No;
        }
    }
    kept
}

fn push_pt(out: &mut String, x: f64, y: f64) {
    push_num(out, x);
    out.push(' ');
    push_num(out, y);
}

fn push_at(out: &mut String, p: &PolyPt, u: [f64; 2], k: f64) {
    push_pt(out, p.x + u[0] * k, p.y + u[1] * k);
}

/// Direct port of `smooth.mjs::poly`.
pub(crate) fn poly(
    raw_pts: &[PolyPt],
    open: bool,
    half0: f64,
    style: Option<&ActiveStyle>,
) -> String {
    if raw_pts.is_empty() {
        return String::new();
    }
    let mut pts = raw_pts.to_vec();
    if let Some(corner) = style.and_then(|s| s.corner.as_ref()) {
        let cg = corners_of(&pts, open);
        let guess = kept_corners(&pts, corner.shape, corner.tip, &cg, open, half0);
        for (i, p) in pts.iter_mut().enumerate() {
            if !(p.c > 0.0) || cg[i].tan == 0.0 {
                continue;
            }
            let kept_i = match p.mode {
                CornerMode::Form => {
                    if corner.all {
                        KeptKind::No
                    } else {
                        KeptKind::Yes
                    }
                }
                CornerMode::Corner => KeptKind::No,
                CornerMode::Auto => guess[i],
            };
            let mapped = match kept_i {
                KeptKind::Yes => p.c,
                KeptKind::Tip => p.c * corner.hold,
                KeptKind::No => match p.follow {
                    Some(of) if of > 0.0 => (p.c * map_radius(of, corner)) / of,
                    _ => map_radius(p.c, corner),
                },
            };
            if (mapped - p.c).abs() > 1e-12 {
                if mapped > 0.0 {
                    p.c = mapped;
                } else {
                    p.c = 0.0;
                    p.square = true;
                }
            }
        }
    }

    let run0 = style.map(|s| s.smooth.run).unwrap_or(CORNER_RUN);
    let c10 = style.map(|s| s.smooth.c1).unwrap_or(CORNER_C1);
    let point = style
        .filter(|s| s.join_miter)
        .and_then(|s| s.corner.as_ref().map(|c| c.point))
        .unwrap_or(0.0);

    let n = pts.len();
    let geo = corners_of(&pts, open);
    let mut d = String::with_capacity(n * 48);

    for (i, p) in pts.iter().enumerate() {
        let g = &geo[i];
        let max_share = if g.tan != 0.0 {
            edge_share(&pts, &geo, i, (i + n - 1) % n).min(edge_share(&pts, &geo, i, (i + 1) % n))
        } else {
            0.0
        };
        let lead = if i == 0 { 'M' } else { 'L' };
        if g.tan == 0.0 {
            let is_end = open && (i == 0 || i + 1 == n);
            let flat = point > 0.0
                && (p.blunt || 2.0 * g.half < (point * PI) / 180.0)
                && !is_end;
            if p.square || flat {
                let e = if flat { EDGE } else { SIDE };
                let ax = p.x + g.back[0] * e;
                let ay = p.y + g.back[1] * e;
                let (px, py) = if flat {
                    (
                        p.x + ((g.back[0] + g.fwd[0]) * EDGE) * 0.5,
                        p.y + ((g.back[1] + g.fwd[1]) * EDGE) * 0.5,
                    )
                } else {
                    (p.x, p.y)
                };
                let bx = p.x + g.fwd[0] * e;
                let by = p.y + g.fwd[1] * e;
                d.push(lead);
                push_pt(&mut d, ax, ay);
                d.push('C');
                push_pt(&mut d, ax, ay);
                d.push(' ');
                push_pt(&mut d, px, py);
                d.push(' ');
                push_pt(&mut d, px, py);
                d.push('C');
                push_pt(&mut d, px, py);
                d.push(' ');
                push_pt(&mut d, bx, by);
                d.push(' ');
                push_pt(&mut d, bx, by);
            } else {
                d.push(lead);
                push_pt(&mut d, p.x, p.y);
            }
            continue;
        }

        if max_share <= g.tan {
            let radius = max_share * g.half.tan();
            let h = (4.0 / 3.0) * ((PI - 2.0 * g.half) * 0.25).tan() * radius;
            d.push(lead);
            push_at(&mut d, p, g.back, max_share);
            d.push('C');
            push_at(&mut d, p, g.back, max_share - h);
            d.push(' ');
            push_at(&mut d, p, g.fwd, max_share - h);
            d.push(' ');
            push_at(&mut d, p, g.fwd, max_share);
            continue;
        }

        if run0 <= 1.0 || p.arc {
            let c = p.c;
            let h = (4.0 / 3.0) * ((PI - 2.0 * g.half) * 0.125).tan() * c;
            let k = (c / g.half.sin() - c) / (2.0 * g.half.cos());
            let mx = p.x + (g.back[0] + g.fwd[0]) * k;
            let my = p.y + (g.back[1] + g.fwd[1]) * k;
            let tl = (g.fwd[0] - g.back[0]).hypot(g.fwd[1] - g.back[1]).max(1e-12);
            let tx = ((g.fwd[0] - g.back[0]) / tl) * h;
            let ty = ((g.fwd[1] - g.back[1]) / tl) * h;
            d.push(lead);
            push_at(&mut d, p, g.back, g.tan);
            d.push('C');
            push_at(&mut d, p, g.back, g.tan - h);
            d.push(' ');
            push_pt(&mut d, mx - tx, my - ty);
            d.push(' ');
            push_pt(&mut d, mx, my);
            d.push('C');
            push_pt(&mut d, mx + tx, my + ty);
            d.push(' ');
            push_at(&mut d, p, g.fwd, g.tan - h);
            d.push(' ');
            push_at(&mut d, p, g.fwd, g.tan);
            continue;
        }

        let c = p.c;
        let dm = c / g.half.sin() - c;
        let c2 = dm / g.half.cos();
        let c1 = (c10 * g.tan).min(run0 * g.tan).min(max_share).max(c2);
        let run = (run0 * g.tan).min(max_share);
        let k = dm / (2.0 * g.half.cos());
        let mx = p.x + (g.back[0] + g.fwd[0]) * k;
        let my = p.y + (g.back[1] + g.fwd[1]) * k;
        d.push(lead);
        push_at(&mut d, p, g.back, run);
        d.push('C');
        push_at(&mut d, p, g.back, c1.min(run));
        d.push(' ');
        push_at(&mut d, p, g.back, c2);
        d.push(' ');
        push_pt(&mut d, mx, my);
        d.push('C');
        push_at(&mut d, p, g.fwd, c2);
        d.push(' ');
        push_at(&mut d, p, g.fwd, c1.min(run));
        d.push(' ');
        push_at(&mut d, p, g.fwd, run);
    }

    if !open {
        d.push('Z');
    }
    d
}

fn split_lcz(d: &str) -> Vec<&str> {
    let bytes = d.as_bytes();
    let mut out = Vec::new();
    let mut start = 0usize;
    for i in 1..bytes.len() {
        if matches!(bytes[i], b'L' | b'C' | b'Z') {
            out.push(&d[start..i]);
            start = i;
        }
    }
    if start < bytes.len() {
        out.push(&d[start..]);
    }
    out
}

/// Direct port of `set/devices.mjs::openBox` (`side`: `0=top, 1=right, 2=bottom, 3=left`).
pub(crate) fn open_box(d: &str, side: u8) -> String {
    let q = split_lcz(d);
    if q.len() < 13 {
        return d.to_string();
    }
    let side_idx: usize = match side {
        0 => 3,
        1 => 6,
        2 => 9,
        _ => 12,
    };
    let at = |k: usize| -> String {
        let toks: Vec<&str> = q[k][1..].split_whitespace().collect();
        if toks.len() >= 2 {
            format!("{} {}", toks[toks.len() - 2], toks[toks.len() - 1])
        } else {
            String::new()
        }
    };
    let mut parts: Vec<String> = Vec::with_capacity(23);
    for s in &q[1..12] {
        parts.push((*s).to_string());
    }
    parts.push(format!("L{}", &q[0][1..]));
    for s in &q[1..12] {
        parts.push((*s).to_string());
    }
    let i = side_idx - 1;
    let head = if side == 3 {
        q[0][1..].to_string()
    } else {
        at(side_idx)
    };
    let mut out = format!("M{head}");
    for p in parts.iter().skip(i + 1).take(11) {
        out.push_str(p);
    }
    out
}

/// Direct port of `set/media.mjs::backTri`.
pub(crate) fn back_tri(d: &str) -> String {
    let q = split_lcz(d);
    if q.len() < 9 {
        return d.to_string();
    }
    format!(
        "M{}{}{}L{}{}{}",
        &q[6][1..],
        q[7],
        q[8],
        &q[0][1..],
        q[1],
        q[2]
    )
}

/// Direct port of `parts.mjs::toEnds`.
pub(crate) fn to_ends(d: &str, reference: &str) -> String {
    let extract_nums = |s: &str| -> Vec<f64> {
        let mut out = Vec::new();
        let bytes = s.as_bytes();
        let mut i = 0;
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
    };
    let first_xy = |s: &str| -> Option<[f64; 2]> {
        let end = s
            .char_indices()
            .skip(1)
            .find(|&(_, ch)| matches!(ch, 'L' | 'C' | 'Q' | 'A' | 'Z'))
            .map(|(idx, _)| idx)
            .unwrap_or(s.len());
        let nums = extract_nums(&s[..end]);
        if nums.len() >= 2 {
            Some([nums[0], nums[1]])
        } else {
            None
        }
    };
    let last_xy = |s: &str| -> Option<[f64; 2]> {
        let nums = extract_nums(s);
        if nums.len() >= 2 {
            Some([nums[nums.len() - 2], nums[nums.len() - 1]])
        } else {
            None
        }
    };
    let (Some(ra), Some(rb), Some(da), Some(db)) =
        (first_xy(reference), last_xy(reference), first_xy(d), last_xy(d))
    else {
        return d.to_string();
    };
    let mut out = if (ra[0] - da[0]).hypot(ra[1] - da[1]) > 1e-3 {
        let stripped = d.strip_prefix('M').unwrap_or(d).trim_start();
        let mut prefix = String::from("M");
        push_pt(&mut prefix, ra[0], ra[1]);
        prefix.push('L');
        prefix.push_str(stripped);
        prefix
    } else {
        d.to_string()
    };
    if (rb[0] - db[0]).hypot(rb[1] - db[1]) > 1e-3 {
        out.push('L');
        push_pt(&mut out, rb[0], rb[1]);
    }
    out
}

pub(crate) fn strip_head_m(d: &str) -> &str {
    if !d.starts_with('M') {
        return d;
    }
    let idx = d
        .char_indices()
        .skip(1)
        .find(|&(_, ch)| matches!(ch, 'L' | 'C' | 'Q' | 'A' | 'H' | 'V' | 'Z'))
        .map(|(i, _)| i)
        .unwrap_or(d.len());
    &d[idx..]
}
