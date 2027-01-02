//! Shared 2D vector geometry primitives (`ends.mjs`, `variants.mjs::lessDisc`,
//! and `kit.mjs` path measurement, bounding boxes, and transformations).

use std::f64::consts::{PI, TAU};

use crate::svg_path::{AxisCoord, DecVal, dist_gt_exact_pow10, fmt_num, push_exact_num, push_num};

use super::{ActiveStyle, round3};

#[derive(Clone, Debug, Default)]
pub(crate) struct RawCut {
    pub d: String,
    pub w: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FitTransform {
    pub k: f64,
    pub dx: f64,
    pub dy: f64,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct RawLayer {
    pub d: String,
    pub k: String,
    pub n: Option<String>,
    pub role: Option<String>,
    pub part: Option<String>,
    pub only: Option<String>,
    pub on: Option<String>,
    pub tf: Option<String>,
    pub sc: Option<f64>,
    pub cap_butt: bool,
    pub gap: bool,
    pub occ: bool,
    pub ghost: bool,
    pub level: bool,
    pub trim: bool,
    pub through: bool,
    pub ends: Option<String>,
    pub free_override: Option<[bool; 2]>,
    pub edge: Option<String>,
    pub whole: Option<String>,
    pub cut_d: Option<String>,
    pub cut: Option<RawCut>,
    pub at: Option<[f64; 2]>,
    pub fit_by: Option<FitTransform>,
    pub exact_d: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct RawArea {
    pub n: String,
    pub d: String,
    pub tf: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SvgCmd {
    pub c: u8,
    pub a: [f64; 7],
    pub len: u8,
}

impl SvgCmd {
    pub fn args(&self) -> &[f64] {
        &self.a[..self.len as usize]
    }

    pub fn end_xy(&self) -> [f64; 2] {
        let n = self.len as usize;
        [self.a[n - 2], self.a[n - 1]]
    }
}

fn push_pt(out: &mut String, x: f64, y: f64) {
    push_num(out, x);
    out.push(' ');
    push_num(out, y);
}

pub(crate) fn circ_path(cx: f64, cy: f64, r: f64) -> String {
    let mut out = String::with_capacity(64);
    out.push('M');
    push_pt(&mut out, cx - r, cy);
    out.push('A');
    push_num(&mut out, r);
    out.push(' ');
    push_num(&mut out, r);
    out.push_str(" 0 1 1 ");
    push_pt(&mut out, cx + r, cy);
    out.push('A');
    push_num(&mut out, r);
    out.push(' ');
    push_num(&mut out, r);
    out.push_str(" 0 1 1 ");
    push_pt(&mut out, cx - r, cy);
    out.push('Z');
    out
}

pub(crate) fn ends_with_z(d: &str) -> bool {
    d.trim_end()
        .as_bytes()
        .last()
        .is_some_and(|b| matches!(b, b'Z' | b'z'))
}

#[derive(Clone, Copy)]
enum RawTok<'a> {
    Cmd(u8),
    Num(&'a str),
    Comma,
}

#[inline]
fn fast_parse_f64(s: &str) -> Result<f64, std::num::ParseFloatError> {
    let bytes = s.as_bytes();
    if bytes.is_empty() || bytes.len() > 16 {
        return s.parse::<f64>();
    }
    let mut i = 0usize;
    let neg = if bytes[0] == b'-' {
        i = 1;
        true
    } else if bytes[0] == b'+' {
        i = 1;
        false
    } else {
        false
    };
    let mut acc: u64 = 0;
    let mut digits = 0u32;
    let mut frac_digits = 0i32;
    let mut seen_dot = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_digit() {
            acc = acc * 10 + (b - b'0') as u64;
            digits += 1;
            if seen_dot {
                frac_digits += 1;
            }
            i += 1;
        } else if b == b'.' && !seen_dot {
            seen_dot = true;
            i += 1;
        } else {
            return s.parse::<f64>();
        }
    }
    if digits == 0 || digits > 15 || frac_digits > 12 {
        return s.parse::<f64>();
    }
    const POW10: [f64; 13] = [
        1.0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12,
    ];
    let v = if frac_digits == 0 {
        acc as f64
    } else {
        (acc as f64) / POW10[frac_digits as usize]
    };
    Ok(if neg { -v } else { v })
}

fn lex_svg_inner(d: &str) -> (Vec<RawTok<'_>>, bool) {
    let bytes = d.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 3 + 4);
    let mut i = 0usize;
    let mut lex_ok = true;
    while i < bytes.len() {
        let b = bytes[i];
        if matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0c) {
            i += 1;
            continue;
        }
        if b == b',' {
            out.push(RawTok::Comma);
            i += 1;
            continue;
        }
        if b.is_ascii_alphabetic() {
            out.push(RawTok::Cmd(b));
            i += 1;
            continue;
        }
        if b == b'-' || b == b'+' || b == b'.' || b.is_ascii_digit() {
            let start = i;
            if b == b'-' || b == b'+' {
                i += 1;
            }
            let mut has_dot = false;
            let mut has_digit = false;
            let mut exp_bad = false;
            while i < bytes.len() {
                match bytes[i] {
                    b'0'..=b'9' => {
                        has_digit = true;
                        i += 1;
                    }
                    b'.' if !has_dot => {
                        has_dot = true;
                        i += 1;
                    }
                    b'e' | b'E' if has_digit => {
                        i += 1;
                        if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
                            i += 1;
                        }
                        let exp_start = i;
                        while i < bytes.len() && bytes[i].is_ascii_digit() {
                            i += 1;
                        }
                        if i == exp_start {
                            exp_bad = true;
                        }
                        break;
                    }
                    _ => break,
                }
            }
            if has_digit && !exp_bad {
                out.push(RawTok::Num(&d[start..i]));
            } else {
                lex_ok = false;
                if i == start {
                    i += 1;
                }
            }
            continue;
        }
        lex_ok = false;
        i += 1;
    }
    (out, lex_ok)
}

fn lex_svg(d: &str) -> Vec<RawTok<'_>> {
    let mut toks = lex_svg_inner(d).0;
    toks.retain(|t| !matches!(t, RawTok::Comma));
    toks
}

fn cmd_arity(c: u8) -> Option<usize> {
    match c {
        b'M' | b'L' | b'T' => Some(2),
        b'H' | b'V' => Some(1),
        b'C' => Some(6),
        b'Q' | b'S' => Some(4),
        b'A' => Some(7),
        b'Z' => Some(0),
        _ => None,
    }
}

fn parse_path_inner(d: &str, strict: bool) -> (Vec<(SvgCmd, bool)>, bool) {
    let (mut toks, lex_ok) = lex_svg_inner(d);
    let mut complete = lex_ok;
    if strict {
        if !complete {
            return (Vec::new(), false);
        }
        for (k, tok) in toks.iter().enumerate() {
            if matches!(tok, RawTok::Comma)
                && !(k > 0
                    && k + 1 < toks.len()
                    && matches!(toks[k - 1], RawTok::Num(_))
                    && matches!(toks[k + 1], RawTok::Num(_)))
            {
                return (Vec::new(), false);
            }
        }
    }
    toks.retain(|t| !matches!(t, RawTok::Comma));
    if strict
        && let Some(first) = toks.first()
        && !matches!(first, RawTok::Cmd(b'M' | b'm'))
    {
        return (Vec::new(), false);
    }
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut pending: Option<&str> = None;
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    let mut x0 = 0.0_f64;
    let mut y0 = 0.0_f64;
    let mut c = 0u8;
    let mut ctl: Option<(u8, f64, f64)> = None;

    while i < toks.len() || pending.is_some() {
        let mut explicit_upper_m = false;
        if pending.is_none()
            && let RawTok::Cmd(ch) = toks[i]
        {
            c = ch;
            explicit_upper_m = ch == b'M';
            i += 1;
        }
        if c == 0 {
            complete = false;
            break;
        }
        let upper = c.to_ascii_uppercase();
        let rel = c != upper;
        let Some(arity) = cmd_arity(upper) else {
            complete = false;
            break;
        };
        if arity == 0 && pending.is_some() {
            complete = false;
            break;
        }
        let mut a = [0.0_f64; 7];
        let mut valid_args = true;
        for (slot_idx, slot) in a.iter_mut().take(arity).enumerate() {
            let s = if let Some(rest) = pending.take() {
                rest
            } else if i < toks.len() {
                match toks[i] {
                    RawTok::Num(num_s) => {
                        i += 1;
                        num_s
                    }
                    RawTok::Cmd(_) | RawTok::Comma => {
                        valid_args = false;
                        break;
                    }
                }
            } else {
                valid_args = false;
                break;
            };
            if upper == b'A' && (slot_idx == 3 || slot_idx == 4) {
                let bytes = s.as_bytes();
                if bytes.is_empty() || !matches!(bytes[0], b'0' | b'1') {
                    valid_args = false;
                    break;
                }
                *slot = if bytes[0] == b'1' { 1.0 } else { 0.0 };
                if bytes.len() > 1 {
                    pending = Some(&s[1..]);
                }
            } else if let Ok(v) = fast_parse_f64(s) {
                *slot = v;
            } else {
                valid_args = false;
                break;
            }
        }
        if !valid_args {
            complete = false;
            break;
        }
        if rel {
            match upper {
                b'H' => a[0] += x,
                b'V' => a[0] += y,
                b'A' => {
                    a[5] += x;
                    a[6] += y;
                }
                _ => {
                    for k in (0..arity).step_by(2) {
                        a[k] += x;
                        a[k + 1] += y;
                    }
                }
            }
        }
        match upper {
            b'H' => {
                out.push((
                    SvgCmd {
                        c: b'L',
                        a: [a[0], y, 0.0, 0.0, 0.0, 0.0, 0.0],
                        len: 2,
                    },
                    false,
                ));
                x = a[0];
                ctl = None;
            }
            b'V' => {
                out.push((
                    SvgCmd {
                        c: b'L',
                        a: [x, a[0], 0.0, 0.0, 0.0, 0.0, 0.0],
                        len: 2,
                    },
                    false,
                ));
                y = a[0];
                ctl = None;
            }
            b'Z' => {
                out.push((
                    SvgCmd {
                        c: b'Z',
                        a: [0.0; 7],
                        len: 0,
                    },
                    false,
                ));
                x = x0;
                y = y0;
                ctl = None;
                if i < toks.len() && matches!(toks[i], RawTok::Num(_)) {
                    complete = false;
                    break;
                }
            }
            b'S' | b'T' => {
                let kind = if upper == b'S' { b'C' } else { b'Q' };
                let (mx, my) = match ctl {
                    Some((ck, cx, cy)) if ck == kind => (2.0 * x - cx, 2.0 * y - cy),
                    _ => (x, y),
                };
                if upper == b'S' {
                    out.push((
                        SvgCmd {
                            c: b'C',
                            a: [mx, my, a[0], a[1], a[2], a[3], 0.0],
                            len: 6,
                        },
                        false,
                    ));
                    ctl = Some((b'C', a[0], a[1]));
                    x = a[2];
                    y = a[3];
                } else {
                    out.push((
                        SvgCmd {
                            c: b'Q',
                            a: [mx, my, a[0], a[1], 0.0, 0.0, 0.0],
                            len: 4,
                        },
                        false,
                    ));
                    ctl = Some((b'Q', mx, my));
                    x = a[0];
                    y = a[1];
                }
            }
            b'A' => {
                if x == a[5] && y == a[6] {
                    ctl = None;
                } else if a[0] == 0.0 || a[1] == 0.0 {
                    out.push((
                        SvgCmd {
                            c: b'L',
                            a: [a[5], a[6], 0.0, 0.0, 0.0, 0.0, 0.0],
                            len: 2,
                        },
                        false,
                    ));
                    x = a[5];
                    y = a[6];
                    ctl = None;
                } else {
                    a[0] = a[0].abs();
                    a[1] = a[1].abs();
                    out.push((SvgCmd { c: b'A', a, len: 7 }, false));
                    x = a[5];
                    y = a[6];
                    ctl = None;
                }
            }
            _ => {
                out.push((
                    SvgCmd {
                        c: upper,
                        a,
                        len: arity as u8,
                    },
                    explicit_upper_m,
                ));
                if arity >= 2 {
                    x = a[arity - 2];
                    y = a[arity - 1];
                }
                if upper == b'M' {
                    x0 = x;
                    y0 = y;
                    c = if rel { b'l' } else { b'L' };
                }
                ctl = match upper {
                    b'C' => Some((b'C', a[2], a[3])),
                    b'Q' => Some((b'Q', a[0], a[1])),
                    _ => None,
                };
            }
        }
    }
    (out, complete && pending.is_none())
}

/// Direct port of `ends.mjs::parse`: normalizes SVG path data into absolute `M L C Q A Z` commands.
pub(crate) fn parse_path(d: &str) -> Vec<SvgCmd> {
    parse_path_inner(d, false)
        .0
        .into_iter()
        .map(|(cmd, _)| cmd)
        .collect()
}

pub(crate) fn write_cmds(cmds: &[SvgCmd]) -> String {
    write_cmds_with_precision(cmds, false)
}

pub(crate) fn write_cmds_with_precision(cmds: &[SvgCmd], force_exact: bool) -> String {
    use crate::svg_path::sanitize_svg_coord;

    let mut filtered = Vec::with_capacity(cmds.len());
    let mut any_arc_seen = false;
    let mut cur_x = 0.0_f64;
    let mut cur_y = 0.0_f64;
    let mut start_x = 0.0_f64;
    let mut start_y = 0.0_f64;
    for &raw_cmd in cmds {
        let mut cmd = raw_cmd;
        for slot in cmd.a.iter_mut().take(cmd.len as usize) {
            *slot = sanitize_svg_coord(*slot);
        }
        let a = cmd.args();
        match cmd.c {
            b'M' => {
                cur_x = a[0];
                cur_y = a[1];
                start_x = cur_x;
                start_y = cur_y;
                filtered.push(cmd);
            }
            b'L' => {
                cur_x = a[0];
                cur_y = a[1];
                filtered.push(cmd);
            }
            b'Q' => {
                cur_x = a[2];
                cur_y = a[3];
                filtered.push(cmd);
            }
            b'C' => {
                cur_x = a[4];
                cur_y = a[5];
                filtered.push(cmd);
            }
            b'A' => {
                any_arc_seen = true;
                match crate::svg_path::kurbo_arc_step(
                    cur_x,
                    cur_y,
                    a[0],
                    a[1],
                    a[2],
                    a[3] != 0.0,
                    a[4] != 0.0,
                    a[5],
                    a[6],
                ) {
                    crate::svg_path::KurboArcStep::OmitUnderflow => continue,
                    crate::svg_path::KurboArcStep::DegradeToLine => {
                        cur_x = a[5];
                        cur_y = a[6];
                        filtered.push(SvgCmd {
                            c: b'L',
                            a: [a[5], a[6], 0.0, 0.0, 0.0, 0.0, 0.0],
                            len: 2,
                        });
                    }
                    crate::svg_path::KurboArcStep::KeepNoAdvance => filtered.push(cmd),
                    crate::svg_path::KurboArcStep::KeepAdvance(end) => {
                        cur_x = end[0];
                        cur_y = end[1];
                        filtered.push(cmd);
                    }
                }
            }
            b'Z' => {
                cur_x = start_x;
                cur_y = start_y;
                filtered.push(cmd);
            }
            _ => filtered.push(cmd),
        }
    }
    let exact_coords = force_exact || any_arc_seen;
    let mut out = String::with_capacity(filtered.len() * 16);
    for cmd in &filtered {
        out.push(cmd.c as char);
        for (i, &v) in cmd.args().iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            if exact_coords {
                push_exact_num(&mut out, v);
            } else {
                push_num(&mut out, v);
            }
        }
    }
    out
}

#[derive(Clone, Copy, Debug)]
struct EllipseFrame {
    mid_x: f64,
    mid_y: f64,
    rx: f64,
    ry: f64,
    cos: f64,
    sin: f64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ArcCentre {
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
    pub t1: f64,
    pub dt: f64,
    ellipse: Option<EllipseFrame>,
}

pub(crate) fn arc_centre(x1: f64, y1: f64, a: &[f64]) -> ArcCentre {
    let (mut rx, mut ry, turn, large, sweep, x2, y2) =
        (a[0].abs(), a[1].abs(), a[2], a[3], a[4], a[5], a[6]);
    if rx != ry && rx > 0.0 && ry > 0.0 {
        let f = (turn * PI) / 180.0;
        let (sin, cos) = f.sin_cos();
        let mid_x = (x1 + x2) * 0.5;
        let mid_y = (y1 + y2) * 0.5;
        let dx2 = (x1 - x2) * 0.5;
        let dy2 = (y1 - y2) * 0.5;
        let x1p = cos * dx2 + sin * dy2;
        let y1p = -sin * dx2 + cos * dy2;
        let s = rx.max(ry);
        let ax = rx / s;
        let ay = ry / s;
        let need_s = (x1p / ax).hypot(y1p / ay);
        if need_s.is_finite() && need_s > s {
            rx = need_s * ax;
            ry = need_s * ay;
        }
        let u1x = x1p / rx;
        let u1y = y1p / ry;
        if need_s.is_finite()
            && rx.is_finite()
            && ry.is_finite()
            && u1x.is_finite()
            && u1y.is_finite()
        {
            let mut inner = arc_centre(u1x, u1y, &[1.0, 1.0, 0.0, large, sweep, -u1x, -u1y]);
            inner.ellipse = Some(EllipseFrame {
                mid_x,
                mid_y,
                rx,
                ry,
                cos,
                sin,
            });
            return inner;
        }
        return ArcCentre {
            cx: f64::NAN,
            cy: f64::NAN,
            r: f64::NAN,
            t1: 0.0,
            dt: 0.0,
            ellipse: None,
        };
    }
    let mx = (x1 - x2) * 0.5;
    let my = (y1 - y2) * 0.5;
    let d = mx.hypot(my);
    let mut r = rx;
    if d > r {
        r = d;
    }
    let sign = if (large != 0.0) == (sweep != 0.0) {
        -1.0
    } else {
        1.0
    };
    let (cx, cy, t1, dt) = if d > 0.0 {
        let ux = mx / d;
        let uy = my / d;
        let h_perp = ((r - d) * (r + d)).max(0.0).sqrt();
        let cx = (x1 + x2) * 0.5 + sign * h_perp * uy;
        let cy = (y1 + y2) * 0.5 - sign * h_perp * ux;
        let t1 = (my + sign * h_perp * ux).atan2(mx - sign * h_perp * uy);
        let half_angle = (d / r).min(1.0).asin();
        let mag = if large != 0.0 {
            TAU - 2.0 * half_angle
        } else {
            2.0 * half_angle
        };
        let dt = if sweep != 0.0 { mag } else { -mag };
        (cx, cy, t1, dt)
    } else {
        ((x1 + x2) * 0.5, (y1 + y2) * 0.5, 0.0, 0.0)
    };
    ArcCentre {
        cx,
        cy,
        r,
        t1,
        dt,
        ellipse: None,
    }
}

pub(crate) fn arc_at(e: &ArcCentre, t: f64) -> [f64; 2] {
    let x = e.cx + e.r * t.cos();
    let y = e.cy + e.r * t.sin();
    if let Some(el) = e.ellipse {
        [
            el.mid_x + x * el.rx * el.cos - y * el.ry * el.sin,
            el.mid_y + x * el.rx * el.sin + y * el.ry * el.cos,
        ]
    } else {
        [x, y]
    }
}

fn push_arc_samples(pts: &mut Vec<[f64; 2]>, x: f64, y: f64, a: &[f64]) {
    let (x2, y2) = (a[5], a[6]);
    if x == x2 && y == y2 {
        return;
    }
    if a[0] == 0.0 || a[1] == 0.0 {
        pts.push([x2, y2]);
        return;
    }
    let e = arc_centre(x, y, a);
    for k in 1..24 {
        pts.push(arc_at(&e, e.t1 + e.dt * (k as f64 / 24.0)));
    }
    if e.r.is_finite() {
        pts.push([x2, y2]);
    } else {
        pts.push([f64::NAN, f64::NAN]);
    }
}

/// Flattens `d` into polylines together with uppercase-`M` group ranges (matching
/// `split_subpaths(d)` grouping so relative `m` subpaths stay in the preceding `M` group).
/// Returns `None` if `d` cannot be parsed completely (truncated arguments, invalid arc flags, or
/// unknown commands), ensuring callers never validate only a parsed prefix.
pub(crate) fn flatten_grouped_strict(
    d: &str,
) -> Option<(Vec<Vec<[f64; 2]>>, Vec<std::ops::Range<usize>>)> {
    let (cmds, complete) = parse_path_inner(d, true);
    if !complete {
        return None;
    }
    let mut pts = Vec::<[f64; 2]>::new();
    let mut polys = Vec::<Vec<[f64; 2]>>::new();
    let mut m_groups = Vec::<std::ops::Range<usize>>::new();
    let mut group_start = 0usize;
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    let mut x0 = 0.0_f64;
    let mut y0 = 0.0_f64;
    let push_poly = |pts: &mut Vec<[f64; 2]>, polys: &mut Vec<Vec<[f64; 2]>>| {
        if pts.len() > 1 {
            polys.push(std::mem::take(pts));
        } else {
            pts.clear();
        }
    };
    for (cmd, starts_m_group) in cmds {
        let a = cmd.args();
        match cmd.c {
            b'M' => {
                push_poly(&mut pts, &mut polys);
                if starts_m_group && polys.len() > group_start {
                    m_groups.push(group_start..polys.len());
                    group_start = polys.len();
                }
                x = a[0];
                y = a[1];
                x0 = x;
                y0 = y;
                pts.push([x, y]);
            }
            b'L' => {
                x = a[0];
                y = a[1];
                pts.push([x, y]);
            }
            b'Z' => {
                pts.push([x0, y0]);
                x = x0;
                y = y0;
            }
            b'C' => {
                for k in 1..=24 {
                    let t = k as f64 / 24.0;
                    let u = 1.0 - t;
                    pts.push([
                        u * u * u * x
                            + 3.0 * u * u * t * a[0]
                            + 3.0 * u * t * t * a[2]
                            + t * t * t * a[4],
                        u * u * u * y
                            + 3.0 * u * u * t * a[1]
                            + 3.0 * u * t * t * a[3]
                            + t * t * t * a[5],
                    ]);
                }
                x = a[4];
                y = a[5];
            }
            b'Q' => {
                for k in 1..=24 {
                    let t = k as f64 / 24.0;
                    let u = 1.0 - t;
                    pts.push([
                        u * u * x + 2.0 * u * t * a[0] + t * t * a[2],
                        u * u * y + 2.0 * u * t * a[1] + t * t * a[3],
                    ]);
                }
                x = a[2];
                y = a[3];
            }
            b'A' => {
                push_arc_samples(&mut pts, x, y, a);
                x = a[5];
                y = a[6];
            }
            _ => {}
        }
    }
    push_poly(&mut pts, &mut polys);
    if polys.len() > group_start {
        m_groups.push(group_start..polys.len());
    }
    Some((polys, m_groups))
}

/// Direct port of `ends.mjs::flatten`.
pub(crate) fn flatten(d: &str) -> Vec<Vec<[f64; 2]>> {
    let mut pts = Vec::<[f64; 2]>::new();
    let mut polys = Vec::<Vec<[f64; 2]>>::new();
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    let mut x0 = 0.0_f64;
    let mut y0 = 0.0_f64;
    let push_poly = |pts: &mut Vec<[f64; 2]>, polys: &mut Vec<Vec<[f64; 2]>>| {
        if pts.len() > 1 {
            polys.push(std::mem::take(pts));
        } else {
            pts.clear();
        }
    };
    for cmd in parse_path(d) {
        let a = cmd.args();
        match cmd.c {
            b'M' => {
                push_poly(&mut pts, &mut polys);
                x = a[0];
                y = a[1];
                x0 = x;
                y0 = y;
                pts.push([x, y]);
            }
            b'L' => {
                x = a[0];
                y = a[1];
                pts.push([x, y]);
            }
            b'Z' => {
                pts.push([x0, y0]);
                x = x0;
                y = y0;
            }
            b'C' => {
                for k in 1..=24 {
                    let t = k as f64 / 24.0;
                    let u = 1.0 - t;
                    pts.push([
                        u * u * u * x
                            + 3.0 * u * u * t * a[0]
                            + 3.0 * u * t * t * a[2]
                            + t * t * t * a[4],
                        u * u * u * y
                            + 3.0 * u * u * t * a[1]
                            + 3.0 * u * t * t * a[3]
                            + t * t * t * a[5],
                    ]);
                }
                x = a[4];
                y = a[5];
            }
            b'Q' => {
                for k in 1..=24 {
                    let t = k as f64 / 24.0;
                    let u = 1.0 - t;
                    pts.push([
                        u * u * x + 2.0 * u * t * a[0] + t * t * a[2],
                        u * u * y + 2.0 * u * t * a[1] + t * t * a[3],
                    ]);
                }
                x = a[2];
                y = a[3];
            }
            b'A' => {
                push_arc_samples(&mut pts, x, y, a);
                x = a[5];
                y = a[6];
            }
            _ => {}
        }
    }
    push_poly(&mut pts, &mut polys);
    polys
}

/// Direct port of `ends.mjs::awayFrom` with exact base-10 threshold evaluation
/// at the `1e-4` segment-length and `1e-3` tangent-candidate boundaries so
/// equivalent relative and absolute SVG commands never diverge by 1 ULP.
pub(crate) fn away_from(d: &str) -> Option<[[f64; 2]; 2]> {
    away_from_with_start_dec(d, None)
}

pub(crate) fn away_from_with_start_dec(
    d: &str,
    start_dec: Option<(&DecVal, &DecVal)>,
) -> Option<[[f64; 2]; 2]> {
    struct Seg {
        cmd: SvgCmd,
        from: [f64; 2],
        to: [f64; 2],
        pts_dec: [[DecVal; 2]; 4],
        pts_len: usize,
    }
    let (mut toks, _) = lex_svg_inner(d);
    toks.retain(|t| !matches!(t, RawTok::Comma));
    let mut first_seg: Option<Seg> = None;
    let mut last_seg: Option<Seg> = None;
    let mut i = 0usize;
    let mut pending: Option<&str> = None;
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    let mut x0 = 0.0_f64;
    let mut y0 = 0.0_f64;
    let mut dec_x = AxisCoord::default();
    let mut dec_y = AxisCoord::default();
    let mut used_start_dec = false;
    let mut c = 0u8;
    let mut ctl: Option<(u8, f64, f64)> = None;
    let mut ctl_dec: Option<(u8, [DecVal; 2])> = None;

    let mut push_seg =
        |cmd: SvgCmd, from: [f64; 2], to: [f64; 2], pts_dec: [[DecVal; 2]; 4], pts_len: usize| {
            let ddx = pts_dec[pts_len - 1][0].diff(&pts_dec[0][0]);
            let ddy = pts_dec[pts_len - 1][1].diff(&pts_dec[0][1]);
            if dist_gt_exact_pow10(
                to[0] - from[0],
                to[1] - from[1],
                Some(&ddx),
                Some(&ddy),
                100_000,
                1e-4,
            ) {
                let seg = Seg {
                    cmd,
                    from,
                    to,
                    pts_dec,
                    pts_len,
                };
                if first_seg.is_none() {
                    first_seg = Some(seg);
                } else {
                    last_seg = Some(seg);
                }
            }
        };

    while i < toks.len() || pending.is_some() {
        if pending.is_none()
            && let RawTok::Cmd(ch) = toks[i]
        {
            c = ch;
            i += 1;
        }
        if c == 0 {
            break;
        }
        let upper = c.to_ascii_uppercase();
        let rel = c != upper;
        let Some(arity) = cmd_arity(upper) else {
            break;
        };
        if arity == 0 && pending.is_some() {
            break;
        }
        let mut a_raw = [0.0_f64; 7];
        let mut a_toks = [""; 7];
        let mut valid_args = true;
        for slot_idx in 0..arity {
            let s = if let Some(rest) = pending.take() {
                rest
            } else if i < toks.len() {
                match toks[i] {
                    RawTok::Num(num_s) => {
                        i += 1;
                        num_s
                    }
                    RawTok::Cmd(_) | RawTok::Comma => {
                        valid_args = false;
                        break;
                    }
                }
            } else {
                valid_args = false;
                break;
            };
            if upper == b'A' && (slot_idx == 3 || slot_idx == 4) {
                let bytes = s.as_bytes();
                if bytes.is_empty() || !matches!(bytes[0], b'0' | b'1') {
                    valid_args = false;
                    break;
                }
                a_raw[slot_idx] = if bytes[0] == b'1' { 1.0 } else { 0.0 };
                a_toks[slot_idx] = &s[..1];
                if bytes.len() > 1 {
                    pending = Some(&s[1..]);
                }
            } else if let Ok(v) = fast_parse_f64(s) {
                a_raw[slot_idx] = v;
                a_toks[slot_idx] = s;
            } else {
                valid_args = false;
                break;
            }
        }
        if !valid_args {
            break;
        }
        let mut a = a_raw;
        if rel {
            match upper {
                b'H' => a[0] += x,
                b'V' => a[0] += y,
                b'A' => {
                    a[5] += x;
                    a[6] += y;
                }
                _ => {
                    for k in (0..arity).step_by(2) {
                        a[k] += x;
                        a[k + 1] += y;
                    }
                }
            }
        }
        let prev_dec = [dec_x.cur_dec().clone(), dec_y.cur_dec().clone()];
        let from = [x, y];
        match upper {
            b'M' => {
                if !used_start_dec && let Some((sx, sy)) = start_dec {
                    dec_x.move_dec(sx.clone());
                    dec_y.move_dec(sy.clone());
                } else if rel {
                    dec_x.move_rel(a_toks[0], a_raw[0]);
                    dec_y.move_rel(a_toks[1], a_raw[1]);
                } else {
                    dec_x.move_abs(a_toks[0], a_raw[0]);
                    dec_y.move_abs(a_toks[1], a_raw[1]);
                }
                used_start_dec = true;
                x = a[0];
                y = a[1];
                x0 = x;
                y0 = y;
                ctl = None;
                ctl_dec = None;
                c = if rel { b'l' } else { b'L' };
            }
            b'Z' => {
                x = x0;
                y = y0;
                dec_x.close_subpath();
                dec_y.close_subpath();
                ctl = None;
                ctl_dec = None;
                if i < toks.len() && matches!(toks[i], RawTok::Num(_)) {
                    break;
                }
            }
            b'H' => {
                if rel {
                    dec_x.push_rel(a_toks[0], a_raw[0]);
                } else {
                    dec_x.set_abs(a_toks[0], a_raw[0]);
                }
                let to = [a[0], y];
                let end_dec = [dec_x.cur_dec().clone(), dec_y.cur_dec().clone()];
                let cmd = SvgCmd {
                    c: b'L',
                    a: [to[0], to[1], 0.0, 0.0, 0.0, 0.0, 0.0],
                    len: 2,
                };
                push_seg(
                    cmd,
                    from,
                    to,
                    [
                        prev_dec,
                        end_dec,
                        [DecVal::Zero, DecVal::Zero],
                        [DecVal::Zero, DecVal::Zero],
                    ],
                    2,
                );
                x = to[0];
                ctl = None;
                ctl_dec = None;
            }
            b'V' => {
                if rel {
                    dec_y.push_rel(a_toks[0], a_raw[0]);
                } else {
                    dec_y.set_abs(a_toks[0], a_raw[0]);
                }
                let to = [x, a[0]];
                let end_dec = [dec_x.cur_dec().clone(), dec_y.cur_dec().clone()];
                let cmd = SvgCmd {
                    c: b'L',
                    a: [to[0], to[1], 0.0, 0.0, 0.0, 0.0, 0.0],
                    len: 2,
                };
                push_seg(
                    cmd,
                    from,
                    to,
                    [
                        prev_dec,
                        end_dec,
                        [DecVal::Zero, DecVal::Zero],
                        [DecVal::Zero, DecVal::Zero],
                    ],
                    2,
                );
                y = to[1];
                ctl = None;
                ctl_dec = None;
            }
            b'L' => {
                if rel {
                    dec_x.push_rel(a_toks[0], a_raw[0]);
                    dec_y.push_rel(a_toks[1], a_raw[1]);
                } else {
                    dec_x.set_abs(a_toks[0], a_raw[0]);
                    dec_y.set_abs(a_toks[1], a_raw[1]);
                }
                let to = [a[0], a[1]];
                let end_dec = [dec_x.cur_dec().clone(), dec_y.cur_dec().clone()];
                let cmd = SvgCmd {
                    c: b'L',
                    a: [to[0], to[1], 0.0, 0.0, 0.0, 0.0, 0.0],
                    len: 2,
                };
                push_seg(
                    cmd,
                    from,
                    to,
                    [
                        prev_dec,
                        end_dec,
                        [DecVal::Zero, DecVal::Zero],
                        [DecVal::Zero, DecVal::Zero],
                    ],
                    2,
                );
                x = to[0];
                y = to[1];
                ctl = None;
                ctl_dec = None;
            }
            b'C' => {
                let cp1_dec = if rel {
                    [
                        prev_dec[0].add_rel_token(a_toks[0], a_raw[0]),
                        prev_dec[1].add_rel_token(a_toks[1], a_raw[1]),
                    ]
                } else {
                    [
                        DecVal::from_token(a_toks[0], a_raw[0]),
                        DecVal::from_token(a_toks[1], a_raw[1]),
                    ]
                };
                let cp2_dec = if rel {
                    [
                        prev_dec[0].add_rel_token(a_toks[2], a_raw[2]),
                        prev_dec[1].add_rel_token(a_toks[3], a_raw[3]),
                    ]
                } else {
                    [
                        DecVal::from_token(a_toks[2], a_raw[2]),
                        DecVal::from_token(a_toks[3], a_raw[3]),
                    ]
                };
                if rel {
                    dec_x.push_rel(a_toks[4], a_raw[4]);
                    dec_y.push_rel(a_toks[5], a_raw[5]);
                } else {
                    dec_x.set_abs(a_toks[4], a_raw[4]);
                    dec_y.set_abs(a_toks[5], a_raw[5]);
                }
                let to = [a[4], a[5]];
                let end_dec = [dec_x.cur_dec().clone(), dec_y.cur_dec().clone()];
                let cmd = SvgCmd {
                    c: b'C',
                    a: [a[0], a[1], a[2], a[3], a[4], a[5], 0.0],
                    len: 6,
                };
                push_seg(
                    cmd,
                    from,
                    to,
                    [prev_dec, cp1_dec, cp2_dec.clone(), end_dec],
                    4,
                );
                x = to[0];
                y = to[1];
                ctl = Some((b'C', a[2], a[3]));
                ctl_dec = Some((b'C', cp2_dec));
            }
            b'S' => {
                let (mx, my) = match ctl {
                    Some((b'C', cx, cy)) => (2.0 * x - cx, 2.0 * y - cy),
                    _ => (x, y),
                };
                let cp1_dec = match &ctl_dec {
                    Some((b'C', p)) => [prev_dec[0].reflect(&p[0]), prev_dec[1].reflect(&p[1])],
                    _ => prev_dec.clone(),
                };
                let cp2_dec = if rel {
                    [
                        prev_dec[0].add_rel_token(a_toks[0], a_raw[0]),
                        prev_dec[1].add_rel_token(a_toks[1], a_raw[1]),
                    ]
                } else {
                    [
                        DecVal::from_token(a_toks[0], a_raw[0]),
                        DecVal::from_token(a_toks[1], a_raw[1]),
                    ]
                };
                if rel {
                    dec_x.push_rel(a_toks[2], a_raw[2]);
                    dec_y.push_rel(a_toks[3], a_raw[3]);
                } else {
                    dec_x.set_abs(a_toks[2], a_raw[2]);
                    dec_y.set_abs(a_toks[3], a_raw[3]);
                }
                let to = [a[2], a[3]];
                let end_dec = [dec_x.cur_dec().clone(), dec_y.cur_dec().clone()];
                let cmd = SvgCmd {
                    c: b'C',
                    a: [mx, my, a[0], a[1], a[2], a[3], 0.0],
                    len: 6,
                };
                push_seg(
                    cmd,
                    from,
                    to,
                    [prev_dec, cp1_dec, cp2_dec.clone(), end_dec],
                    4,
                );
                x = to[0];
                y = to[1];
                ctl = Some((b'C', a[0], a[1]));
                ctl_dec = Some((b'C', cp2_dec));
            }
            b'Q' => {
                let cp1_dec = if rel {
                    [
                        prev_dec[0].add_rel_token(a_toks[0], a_raw[0]),
                        prev_dec[1].add_rel_token(a_toks[1], a_raw[1]),
                    ]
                } else {
                    [
                        DecVal::from_token(a_toks[0], a_raw[0]),
                        DecVal::from_token(a_toks[1], a_raw[1]),
                    ]
                };
                if rel {
                    dec_x.push_rel(a_toks[2], a_raw[2]);
                    dec_y.push_rel(a_toks[3], a_raw[3]);
                } else {
                    dec_x.set_abs(a_toks[2], a_raw[2]);
                    dec_y.set_abs(a_toks[3], a_raw[3]);
                }
                let to = [a[2], a[3]];
                let end_dec = [dec_x.cur_dec().clone(), dec_y.cur_dec().clone()];
                let cmd = SvgCmd {
                    c: b'Q',
                    a: [a[0], a[1], a[2], a[3], 0.0, 0.0, 0.0],
                    len: 4,
                };
                push_seg(
                    cmd,
                    from,
                    to,
                    [
                        prev_dec,
                        cp1_dec.clone(),
                        end_dec,
                        [DecVal::Zero, DecVal::Zero],
                    ],
                    3,
                );
                x = to[0];
                y = to[1];
                ctl = Some((b'Q', a[0], a[1]));
                ctl_dec = Some((b'Q', cp1_dec));
            }
            b'T' => {
                let (mx, my) = match ctl {
                    Some((b'Q', cx, cy)) => (2.0 * x - cx, 2.0 * y - cy),
                    _ => (x, y),
                };
                let cp1_dec = match &ctl_dec {
                    Some((b'Q', p)) => [prev_dec[0].reflect(&p[0]), prev_dec[1].reflect(&p[1])],
                    _ => prev_dec.clone(),
                };
                if rel {
                    dec_x.push_rel(a_toks[0], a_raw[0]);
                    dec_y.push_rel(a_toks[1], a_raw[1]);
                } else {
                    dec_x.set_abs(a_toks[0], a_raw[0]);
                    dec_y.set_abs(a_toks[1], a_raw[1]);
                }
                let to = [a[0], a[1]];
                let end_dec = [dec_x.cur_dec().clone(), dec_y.cur_dec().clone()];
                let cmd = SvgCmd {
                    c: b'Q',
                    a: [mx, my, a[0], a[1], 0.0, 0.0, 0.0],
                    len: 4,
                };
                push_seg(
                    cmd,
                    from,
                    to,
                    [
                        prev_dec,
                        cp1_dec.clone(),
                        end_dec,
                        [DecVal::Zero, DecVal::Zero],
                    ],
                    3,
                );
                x = to[0];
                y = to[1];
                ctl = Some((b'Q', mx, my));
                ctl_dec = Some((b'Q', cp1_dec));
            }
            b'A' => {
                ctl = None;
                ctl_dec = None;
                if rel {
                    dec_x.push_rel(a_toks[5], a_raw[5]);
                    dec_y.push_rel(a_toks[6], a_raw[6]);
                } else {
                    dec_x.set_abs(a_toks[5], a_raw[5]);
                    dec_y.set_abs(a_toks[6], a_raw[6]);
                }
                if x != a[5] || y != a[6] {
                    let to = [a[5], a[6]];
                    let end_dec = [dec_x.cur_dec().clone(), dec_y.cur_dec().clone()];
                    let cmd = if a[0] == 0.0 || a[1] == 0.0 {
                        SvgCmd {
                            c: b'L',
                            a: [to[0], to[1], 0.0, 0.0, 0.0, 0.0, 0.0],
                            len: 2,
                        }
                    } else {
                        a[0] = a[0].abs();
                        a[1] = a[1].abs();
                        SvgCmd { c: b'A', a, len: 7 }
                    };
                    push_seg(
                        cmd,
                        from,
                        to,
                        [
                            prev_dec,
                            end_dec,
                            [DecVal::Zero, DecVal::Zero],
                            [DecVal::Zero, DecVal::Zero],
                        ],
                        2,
                    );
                    x = to[0];
                    y = to[1];
                }
            }
            _ => {}
        }
    }
    let first = first_seg.as_ref()?;
    let last = last_seg.as_ref().unwrap_or(first);
    let side = |s: &Seg, last: bool| -> Option<[f64; 2]> {
        let p = if last { s.to } else { s.from };
        let q = if s.cmd.c == b'A' {
            let e = arc_centre(s.from[0], s.from[1], s.cmd.args());
            arc_at(&e, e.t1 + e.dt * if last { 0.999 } else { 0.001 })
        } else {
            let a = s.cmd.args();
            let mut pts = [[0.0_f64; 2]; 4];
            pts[0] = s.from;
            let mut n = 1usize;
            for k in (0..a.len()).step_by(2) {
                pts[n] = [a[k], a[k + 1]];
                n += 1;
            }
            debug_assert_eq!(n, s.pts_len);
            let end_i = if last { n - 1 } else { 0 };
            let mut found = None;
            for step in 1..n {
                let idx = if last { n - 1 - step } else { step };
                let cand = pts[idx];
                let ddx = s.pts_dec[idx][0].diff(&s.pts_dec[end_i][0]);
                let ddy = s.pts_dec[idx][1].diff(&s.pts_dec[end_i][1]);
                if dist_gt_exact_pow10(
                    cand[0] - p[0],
                    cand[1] - p[1],
                    Some(&ddx),
                    Some(&ddy),
                    1_000_000,
                    1e-3,
                ) {
                    found = Some(cand);
                    break;
                }
            }
            found?
        };
        let k = (p[0] - q[0]).hypot(p[1] - q[1]);
        if k > 1e-12 {
            Some([(p[0] - q[0]) / k, (p[1] - q[1]) / k])
        } else {
            None
        }
    };
    Some([side(first, false)?, side(last, true)?])
}

/// Checks whether a subpath stays within `<= 1e-3` of its start point using
/// exact base-10 distances (matching `away_from_with_start_dec`), plus
/// flattened curve samples whenever the subpath contains a curved arc.
pub(crate) fn is_dot_subpath_with_start_dec(
    d: &str,
    start_dec: Option<(&crate::svg_path::DecVal, &crate::svg_path::DecVal)>,
    pts: &[[f64; 2]],
) -> bool {
    use crate::svg_path::{AxisCoord, DecVal, dist_gt_exact_pow10};

    let Some(&first_pt) = pts.first() else {
        return false;
    };
    let toks = lex_svg(d);
    let mut i = 0usize;
    let mut pending: Option<&str> = None;
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    let mut x0 = 0.0_f64;
    let mut y0 = 0.0_f64;
    let mut c = 0u8;
    let mut ctl: Option<(u8, f64, f64)> = None;
    let mut ctl_dec: Option<(u8, [DecVal; 2])> = None;
    let mut dec_x = AxisCoord::default();
    let mut dec_y = AxisCoord::default();
    let mut used_start_dec = false;
    let mut origin: Option<([f64; 2], [DecVal; 2])> = None;

    let exceeds = |pt: [f64; 2], pt_dec: &[DecVal; 2], orig: &([f64; 2], [DecVal; 2])| -> bool {
        let ddx = pt_dec[0].diff(&orig.1[0]);
        let ddy = pt_dec[1].diff(&orig.1[1]);
        dist_gt_exact_pow10(
            pt[0] - orig.0[0],
            pt[1] - orig.0[1],
            Some(&ddx),
            Some(&ddy),
            1_000_000,
            1e-3,
        )
    };

    while i < toks.len() || pending.is_some() {
        if pending.is_none()
            && let RawTok::Cmd(ch) = toks[i]
        {
            c = ch;
            i += 1;
        }
        if c == 0 {
            break;
        }
        let upper = c.to_ascii_uppercase();
        let rel = c != upper;
        let Some(arity) = cmd_arity(upper) else {
            break;
        };
        if arity == 0 && pending.is_some() {
            break;
        }
        let mut a_raw = [0.0_f64; 7];
        let mut a_toks = [""; 7];
        let mut valid_args = true;
        for slot_idx in 0..arity {
            let s = if let Some(rest) = pending.take() {
                rest
            } else if i < toks.len() {
                match toks[i] {
                    RawTok::Num(num_s) => {
                        i += 1;
                        num_s
                    }
                    RawTok::Cmd(_) | RawTok::Comma => {
                        valid_args = false;
                        break;
                    }
                }
            } else {
                valid_args = false;
                break;
            };
            if upper == b'A' && (slot_idx == 3 || slot_idx == 4) {
                let bytes = s.as_bytes();
                if bytes.is_empty() || !matches!(bytes[0], b'0' | b'1') {
                    valid_args = false;
                    break;
                }
                a_raw[slot_idx] = if bytes[0] == b'1' { 1.0 } else { 0.0 };
                a_toks[slot_idx] = &s[..1];
                if bytes.len() > 1 {
                    pending = Some(&s[1..]);
                }
            } else if let Ok(v) = fast_parse_f64(s) {
                a_raw[slot_idx] = v;
                a_toks[slot_idx] = s;
            } else {
                valid_args = false;
                break;
            }
        }
        if !valid_args {
            break;
        }
        let mut a = a_raw;
        if rel {
            match upper {
                b'H' => a[0] += x,
                b'V' => a[0] += y,
                b'A' => {
                    a[5] += x;
                    a[6] += y;
                }
                _ => {
                    for k in (0..arity).step_by(2) {
                        a[k] += x;
                        a[k + 1] += y;
                    }
                }
            }
        }
        let prev_dec = [dec_x.cur_dec().clone(), dec_y.cur_dec().clone()];
        match upper {
            b'M' => {
                if !used_start_dec && let Some((sx, sy)) = start_dec {
                    dec_x.move_dec(sx.clone());
                    dec_y.move_dec(sy.clone());
                } else if rel {
                    dec_x.move_rel(a_toks[0], a_raw[0]);
                    dec_y.move_rel(a_toks[1], a_raw[1]);
                } else {
                    dec_x.move_abs(a_toks[0], a_raw[0]);
                    dec_y.move_abs(a_toks[1], a_raw[1]);
                }
                used_start_dec = true;
                x = a[0];
                y = a[1];
                x0 = x;
                y0 = y;
                let cur_dec = [dec_x.cur_dec().clone(), dec_y.cur_dec().clone()];
                if let Some(orig) = origin.as_ref() {
                    if exceeds([x, y], &cur_dec, orig) {
                        return false;
                    }
                } else {
                    origin = Some(([x, y], cur_dec));
                }
                ctl = None;
                ctl_dec = None;
                c = if rel { b'l' } else { b'L' };
            }
            b'Z' => {
                x = x0;
                y = y0;
                dec_x.close_subpath();
                dec_y.close_subpath();
                ctl = None;
                ctl_dec = None;
                if i < toks.len() && matches!(toks[i], RawTok::Num(_)) {
                    break;
                }
            }
            b'H' => {
                if rel {
                    dec_x.push_rel(a_toks[0], a_raw[0]);
                } else {
                    dec_x.set_abs(a_toks[0], a_raw[0]);
                }
                x = a[0];
                let end_dec = [dec_x.cur_dec().clone(), dec_y.cur_dec().clone()];
                if let Some(orig) = origin.as_ref()
                    && exceeds([x, y], &end_dec, orig)
                {
                    return false;
                }
                ctl = None;
                ctl_dec = None;
            }
            b'V' => {
                if rel {
                    dec_y.push_rel(a_toks[0], a_raw[0]);
                } else {
                    dec_y.set_abs(a_toks[0], a_raw[0]);
                }
                y = a[0];
                let end_dec = [dec_x.cur_dec().clone(), dec_y.cur_dec().clone()];
                if let Some(orig) = origin.as_ref()
                    && exceeds([x, y], &end_dec, orig)
                {
                    return false;
                }
                ctl = None;
                ctl_dec = None;
            }
            b'L' => {
                if rel {
                    dec_x.push_rel(a_toks[0], a_raw[0]);
                    dec_y.push_rel(a_toks[1], a_raw[1]);
                } else {
                    dec_x.set_abs(a_toks[0], a_raw[0]);
                    dec_y.set_abs(a_toks[1], a_raw[1]);
                }
                x = a[0];
                y = a[1];
                let end_dec = [dec_x.cur_dec().clone(), dec_y.cur_dec().clone()];
                if let Some(orig) = origin.as_ref()
                    && exceeds([x, y], &end_dec, orig)
                {
                    return false;
                }
                ctl = None;
                ctl_dec = None;
            }
            b'C' => {
                let cp1_dec = if rel {
                    [
                        prev_dec[0].add_rel_token(a_toks[0], a_raw[0]),
                        prev_dec[1].add_rel_token(a_toks[1], a_raw[1]),
                    ]
                } else {
                    [
                        DecVal::from_token(a_toks[0], a_raw[0]),
                        DecVal::from_token(a_toks[1], a_raw[1]),
                    ]
                };
                let cp2_dec = if rel {
                    [
                        prev_dec[0].add_rel_token(a_toks[2], a_raw[2]),
                        prev_dec[1].add_rel_token(a_toks[3], a_raw[3]),
                    ]
                } else {
                    [
                        DecVal::from_token(a_toks[2], a_raw[2]),
                        DecVal::from_token(a_toks[3], a_raw[3]),
                    ]
                };
                if rel {
                    dec_x.push_rel(a_toks[4], a_raw[4]);
                    dec_y.push_rel(a_toks[5], a_raw[5]);
                } else {
                    dec_x.set_abs(a_toks[4], a_raw[4]);
                    dec_y.set_abs(a_toks[5], a_raw[5]);
                }
                x = a[4];
                y = a[5];
                let end_dec = [dec_x.cur_dec().clone(), dec_y.cur_dec().clone()];
                if let Some(orig) = origin.as_ref()
                    && (exceeds([a[0], a[1]], &cp1_dec, orig)
                        || exceeds([a[2], a[3]], &cp2_dec, orig)
                        || exceeds([x, y], &end_dec, orig))
                {
                    return false;
                }
                ctl = Some((b'C', a[2], a[3]));
                ctl_dec = Some((b'C', cp2_dec));
            }
            b'S' => {
                let (mx, my) = match ctl {
                    Some((b'C', cx, cy)) => (2.0 * x - cx, 2.0 * y - cy),
                    _ => (x, y),
                };
                let cp1_dec = match &ctl_dec {
                    Some((b'C', p)) => [prev_dec[0].reflect(&p[0]), prev_dec[1].reflect(&p[1])],
                    _ => prev_dec.clone(),
                };
                let cp2_dec = if rel {
                    [
                        prev_dec[0].add_rel_token(a_toks[0], a_raw[0]),
                        prev_dec[1].add_rel_token(a_toks[1], a_raw[1]),
                    ]
                } else {
                    [
                        DecVal::from_token(a_toks[0], a_raw[0]),
                        DecVal::from_token(a_toks[1], a_raw[1]),
                    ]
                };
                if rel {
                    dec_x.push_rel(a_toks[2], a_raw[2]);
                    dec_y.push_rel(a_toks[3], a_raw[3]);
                } else {
                    dec_x.set_abs(a_toks[2], a_raw[2]);
                    dec_y.set_abs(a_toks[3], a_raw[3]);
                }
                x = a[2];
                y = a[3];
                let end_dec = [dec_x.cur_dec().clone(), dec_y.cur_dec().clone()];
                if let Some(orig) = origin.as_ref()
                    && (exceeds([mx, my], &cp1_dec, orig)
                        || exceeds([a[0], a[1]], &cp2_dec, orig)
                        || exceeds([x, y], &end_dec, orig))
                {
                    return false;
                }
                ctl = Some((b'C', a[0], a[1]));
                ctl_dec = Some((b'C', cp2_dec));
            }
            b'Q' => {
                let cp1_dec = if rel {
                    [
                        prev_dec[0].add_rel_token(a_toks[0], a_raw[0]),
                        prev_dec[1].add_rel_token(a_toks[1], a_raw[1]),
                    ]
                } else {
                    [
                        DecVal::from_token(a_toks[0], a_raw[0]),
                        DecVal::from_token(a_toks[1], a_raw[1]),
                    ]
                };
                if rel {
                    dec_x.push_rel(a_toks[2], a_raw[2]);
                    dec_y.push_rel(a_toks[3], a_raw[3]);
                } else {
                    dec_x.set_abs(a_toks[2], a_raw[2]);
                    dec_y.set_abs(a_toks[3], a_raw[3]);
                }
                x = a[2];
                y = a[3];
                let end_dec = [dec_x.cur_dec().clone(), dec_y.cur_dec().clone()];
                if let Some(orig) = origin.as_ref()
                    && (exceeds([a[0], a[1]], &cp1_dec, orig) || exceeds([x, y], &end_dec, orig))
                {
                    return false;
                }
                ctl = Some((b'Q', a[0], a[1]));
                ctl_dec = Some((b'Q', cp1_dec));
            }
            b'T' => {
                let (mx, my) = match ctl {
                    Some((b'Q', cx, cy)) => (2.0 * x - cx, 2.0 * y - cy),
                    _ => (x, y),
                };
                let cp1_dec = match &ctl_dec {
                    Some((b'Q', p)) => [prev_dec[0].reflect(&p[0]), prev_dec[1].reflect(&p[1])],
                    _ => prev_dec.clone(),
                };
                if rel {
                    dec_x.push_rel(a_toks[0], a_raw[0]);
                    dec_y.push_rel(a_toks[1], a_raw[1]);
                } else {
                    dec_x.set_abs(a_toks[0], a_raw[0]);
                    dec_y.set_abs(a_toks[1], a_raw[1]);
                }
                x = a[0];
                y = a[1];
                let end_dec = [dec_x.cur_dec().clone(), dec_y.cur_dec().clone()];
                if let Some(orig) = origin.as_ref()
                    && (exceeds([mx, my], &cp1_dec, orig) || exceeds([x, y], &end_dec, orig))
                {
                    return false;
                }
                ctl = Some((b'Q', mx, my));
                ctl_dec = Some((b'Q', cp1_dec));
            }
            b'A' => {
                ctl = None;
                ctl_dec = None;
                let prev_x = x;
                let prev_y = y;
                if rel {
                    dec_x.push_rel(a_toks[5], a_raw[5]);
                    dec_y.push_rel(a_toks[6], a_raw[6]);
                } else {
                    dec_x.set_abs(a_toks[5], a_raw[5]);
                    dec_y.set_abs(a_toks[6], a_raw[6]);
                }
                x = a[5];
                y = a[6];
                let end_dec = [dec_x.cur_dec().clone(), dec_y.cur_dec().clone()];
                if let Some(orig) = origin.as_ref() {
                    if exceeds([x, y], &end_dec, orig) {
                        return false;
                    }
                    if (prev_x != x || prev_y != y) && a[0] != 0.0 && a[1] != 0.0 {
                        let rel_axis =
                            |pt: f64, orig_f: f64, pt_d: &DecVal, orig_d: &DecVal| -> f64 {
                                let f_diff = pt - orig_f;
                                let d = pt_d.diff(orig_d);
                                if let Some(ex) = d.to_f64()
                                    && ex.is_finite()
                                    && (f_diff - ex).abs() <= 1e-6
                                {
                                    ex
                                } else {
                                    f_diff
                                }
                            };
                        let r_sx = rel_axis(prev_x, orig.0[0], &prev_dec[0], &orig.1[0]);
                        let r_sy = rel_axis(prev_y, orig.0[1], &prev_dec[1], &orig.1[1]);
                        let r_ex = rel_axis(x, orig.0[0], &end_dec[0], &orig.1[0]);
                        let r_ey = rel_axis(y, orig.0[1], &end_dec[1], &orig.1[1]);
                        let rel_a = [a[0], a[1], a[2], a[3], a[4], r_ex, r_ey];
                        let e = arc_centre(r_sx, r_sy, &rel_a);
                        if !e.r.is_finite() {
                            return false;
                        }
                        for k in 1..24 {
                            let pt = arc_at(&e, e.t1 + e.dt * (k as f64 / 24.0));
                            let dist = pt[0].hypot(pt[1]);
                            if !dist.is_finite() || dist > 1e-3 {
                                return false;
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if origin.is_none() {
        return pts
            .iter()
            .all(|p| (p[0] - first_pt[0]).hypot(p[1] - first_pt[1]) <= 1e-3);
    }
    true
}

fn line_capsule_interval_raw(
    a: [f64; 2],
    b: [f64; 2],
    c: [f64; 2],
    d: [f64; 2],
    r: f64,
) -> Option<[f64; 2]> {
    if !(r > 0.0 && r.is_finite()) {
        return None;
    }
    let vx = b[0] - a[0];
    let vy = b[1] - a[1];
    let vl = vx.hypot(vy);
    if !vl.is_finite() {
        return None;
    }
    let mut t_min = f64::INFINITY;
    let mut t_max = f64::NEG_INFINITY;
    let mut merge = |lo: f64, hi: f64| {
        let lo = lo.max(0.0);
        let hi = hi.min(1.0);
        if lo <= hi {
            t_min = t_min.min(lo);
            t_max = t_max.max(hi);
        }
    };

    if vl == 0.0 {
        let wx = d[0] - c[0];
        let wy = d[1] - c[1];
        let l2 = wx * wx + wy * wy;
        let denom = if l2 != 0.0 { l2 } else { 1.0 };
        let s = (((a[0] - c[0]) * wx + (a[1] - c[1]) * wy) / denom).clamp(0.0, 1.0);
        if (a[0] - c[0] - s * wx).hypot(a[1] - c[1] - s * wy) < r {
            return Some([0.0, 1.0]);
        }
        return None;
    }

    let tx = vx / vl;
    let ty = vy / vl;
    for pt in [c, d] {
        let rx = pt[0] - a[0];
        let ry = pt[1] - a[1];
        let proj = rx * tx + ry * ty;
        let perp = (rx * (-ty) + ry * tx).abs();
        if perp < r {
            let half = (r * r - perp * perp).max(0.0).sqrt();
            merge((proj - half) / vl, (proj + half) / vl);
        }
    }

    let wx = d[0] - c[0];
    let wy = d[1] - c[1];
    let wl = wx.hypot(wy);
    if wl > 0.0 && wl.is_finite() {
        let ex = wx / wl;
        let ey = wy / wl;
        let nx = -ey;
        let ny = ex;
        let ux = a[0] - c[0];
        let uy = a[1] - c[1];
        let s0 = ux * ex + uy * ey;
        let sv = vx * ex + vy * ey;
        let p0 = ux * nx + uy * ny;
        let pv = vx * nx + vy * ny;
        let mut lo = 0.0_f64;
        let mut hi = 1.0_f64;
        let mut clip_band = |val0: f64, dv: f64, min_v: f64, max_v: f64| -> bool {
            if dv == 0.0 {
                return val0 >= min_v && val0 <= max_v;
            }
            let mut r0 = (min_v - val0) / dv;
            let mut r1 = (max_v - val0) / dv;
            if r0 > r1 {
                std::mem::swap(&mut r0, &mut r1);
            }
            lo = lo.max(r0);
            hi = hi.min(r1);
            lo <= hi
        };
        if clip_band(s0, sv, 0.0, wl) && clip_band(p0, pv, -r, r) {
            merge(lo, hi);
        }
    }

    (t_min <= t_max).then_some([t_min, t_max])
}

pub(crate) fn append_seg_capsule_interval(
    a: [f64; 2],
    b: [f64; 2],
    c: [f64; 2],
    d: [f64; 2],
    r: f64,
    inner_out: &mut Vec<[f64; 2]>,
    outer_out: &mut Vec<[f64; 2]>,
) {
    if !(r > 0.0 && r.is_finite()) {
        return;
    }
    let scale = a[0]
        .abs()
        .max(a[1].abs())
        .max(b[0].abs())
        .max(b[1].abs())
        .max(c[0].abs())
        .max(c[1].abs())
        .max(d[0].abs())
        .max(d[1].abs())
        .max(r)
        .max(1.0);
    let tol = (1e-9 * (1.0 + r)).max(256.0 * f64::EPSILON * scale);
    let pad = r + tol;
    if c[0].max(d[0]) + pad < a[0].min(b[0])
        || c[0].min(d[0]) - pad > a[0].max(b[0])
        || c[1].max(d[1]) + pad < a[1].min(b[1])
        || c[1].min(d[1]) - pad > a[1].max(b[1])
    {
        return;
    }
    // Exact check for axis-aligned parallel segments: perpendicular distance is constant
    // along the entire line, so tangent segments (`perp >= r`) are rejected with zero
    // false-positive `outer` spans and strictly close segments (`perp < r`) populate `inner`.
    if a[1] == b[1] && c[1] == d[1] {
        let perp = (a[1] - c[1]).abs();
        if perp >= r {
            return;
        }
        let vx = b[0] - a[0];
        let half = (r * r - perp * perp).max(0.0).sqrt();
        let inner_half = if r > tol && perp < r - tol {
            let ri = r - tol;
            (ri * ri - perp * perp).max(0.0).sqrt()
        } else {
            0.0
        };
        let x_lo = c[0].min(d[0]);
        let x_hi = c[0].max(d[0]);
        if vx == 0.0 {
            if a[0] >= x_lo - half && a[0] <= x_hi + half {
                outer_out.push([0.0, 1.0]);
                if a[0] >= x_lo - inner_half && a[0] <= x_hi + inner_half {
                    inner_out.push([0.0, 1.0]);
                }
            }
            return;
        }
        let map_x = |x: f64| (x - a[0]) / vx;
        let o0 = map_x(x_lo - half - tol)
            .min(map_x(x_hi + half + tol))
            .max(0.0);
        let o1 = map_x(x_lo - half - tol)
            .max(map_x(x_hi + half + tol))
            .min(1.0);
        if o0 <= o1 {
            outer_out.push([o0, o1]);
        }
        let eps_x = 16.0 * f64::EPSILON * scale;
        let ix_lo = x_lo - inner_half + eps_x;
        let ix_hi = x_hi + inner_half - eps_x;
        if ix_lo < ix_hi {
            let i0 = map_x(ix_lo).min(map_x(ix_hi)).max(0.0);
            let i1 = map_x(ix_lo).max(map_x(ix_hi)).min(1.0);
            if i0 <= i1 {
                inner_out.push([i0, i1]);
            }
        }
        return;
    }
    if a[0] == b[0] && c[0] == d[0] {
        let perp = (a[0] - c[0]).abs();
        if perp >= r {
            return;
        }
        let vy = b[1] - a[1];
        let half = (r * r - perp * perp).max(0.0).sqrt();
        let inner_half = if r > tol && perp < r - tol {
            let ri = r - tol;
            (ri * ri - perp * perp).max(0.0).sqrt()
        } else {
            0.0
        };
        let y_lo = c[1].min(d[1]);
        let y_hi = c[1].max(d[1]);
        if vy == 0.0 {
            if a[1] >= y_lo - half && a[1] <= y_hi + half {
                outer_out.push([0.0, 1.0]);
                if a[1] >= y_lo - inner_half && a[1] <= y_hi + inner_half {
                    inner_out.push([0.0, 1.0]);
                }
            }
            return;
        }
        let map_y = |y: f64| (y - a[1]) / vy;
        let o0 = map_y(y_lo - half - tol)
            .min(map_y(y_hi + half + tol))
            .max(0.0);
        let o1 = map_y(y_lo - half - tol)
            .max(map_y(y_hi + half + tol))
            .min(1.0);
        if o0 <= o1 {
            outer_out.push([o0, o1]);
        }
        let eps_y = 16.0 * f64::EPSILON * scale;
        let iy_lo = y_lo - inner_half + eps_y;
        let iy_hi = y_hi + inner_half - eps_y;
        if iy_lo < iy_hi {
            let i0 = map_y(iy_lo).min(map_y(iy_hi)).max(0.0);
            let i1 = map_y(iy_lo).max(map_y(iy_hi)).min(1.0);
            if i0 <= i1 {
                inner_out.push([i0, i1]);
            }
        }
        return;
    }
    let Some([o0, o1]) = line_capsule_interval_raw(a, b, c, d, pad) else {
        return;
    };
    let vl = (b[0] - a[0]).hypot(b[1] - a[1]);
    let dt = if vl > 0.0 { (tol / vl).min(1.0) } else { 0.0 };
    outer_out.push([(o0 - dt).max(0.0), (o1 + dt).min(1.0)]);

    if r > tol
        && let Some([i0, i1]) = line_capsule_interval_raw(a, b, c, d, r - tol)
    {
        let pt_seg_dist = |t: f64| -> f64 {
            let px = a[0] + (b[0] - a[0]) * t;
            let py = a[1] + (b[1] - a[1]) * t;
            let wx = d[0] - c[0];
            let wy = d[1] - c[1];
            let l2 = wx * wx + wy * wy;
            if !l2.is_finite() {
                return f64::INFINITY;
            }
            let denom = if l2 != 0.0 { l2 } else { 1.0 };
            let s = (((px - c[0]) * wx + (py - c[1]) * wy) / denom).clamp(0.0, 1.0);
            (px - c[0] - s * wx).hypot(py - c[1] - s * wy)
        };
        let eps_chk = 16.0 * f64::EPSILON * (scale + r);
        if pt_seg_dist(i0) < r - eps_chk && pt_seg_dist(i1) < r - eps_chk {
            inner_out.push([i0, i1]);
        }
    }
}

#[inline]
pub(crate) fn bbox_dist_sq(a: [f64; 4], b: [f64; 4]) -> f64 {
    let dx = (a[0] - b[2]).max(0.0).max(b[0] - a[2]);
    let dy = (a[1] - b[3]).max(0.0).max(b[1] - a[3]);
    dx * dx + dy * dy
}

const ACCEL_BLOCK: usize = 8;

#[derive(Clone, Debug)]
struct PolyBlock {
    pts: Vec<[f64; 2]>,
    boxes: Vec<[f64; 4]>,
    bbox: [f64; 4],
    seg_offset: usize,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct AccelPolys {
    items: Vec<PolyBlock>,
    prefix_max_x: Vec<f64>,
    bounds: [f64; 4],
}

impl AccelPolys {
    pub fn new(polys: &[Vec<[f64; 2]>]) -> Self {
        let mut bounds = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        let mut items = Vec::with_capacity(polys.len());
        let mut seg_offset = 0usize;
        for p in polys {
            if p.is_empty() {
                continue;
            }
            let cur_offset = seg_offset;
            seg_offset += p.len().saturating_sub(1);
            let mut pb = [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ];
            for &[x, y] in p {
                pb[0] = pb[0].min(x);
                pb[1] = pb[1].min(y);
                pb[2] = pb[2].max(x);
                pb[3] = pb[3].max(y);
                bounds[0] = bounds[0].min(x);
                bounds[1] = bounds[1].min(y);
                bounds[2] = bounds[2].max(x);
                bounds[3] = bounds[3].max(y);
            }
            let num_blocks = p.len().saturating_sub(1).div_ceil(ACCEL_BLOCK);
            let mut boxes = Vec::with_capacity(num_blocks);
            for b in 0..num_blocks {
                let mut bx = [
                    f64::INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                ];
                let end = (p.len() - 1).min((b + 1) * ACCEL_BLOCK);
                for &[x, y] in &p[b * ACCEL_BLOCK..=end] {
                    bx[0] = bx[0].min(x);
                    bx[1] = bx[1].min(y);
                    bx[2] = bx[2].max(x);
                    bx[3] = bx[3].max(y);
                }
                boxes.push(bx);
            }
            items.push(PolyBlock {
                pts: p.clone(),
                boxes,
                bbox: pb,
                seg_offset: cur_offset,
            });
        }
        items.sort_by(|a, b| a.bbox[0].total_cmp(&b.bbox[0]));
        let mut prefix_max_x = Vec::with_capacity(items.len());
        let mut run_max = f64::NEG_INFINITY;
        for it in &items {
            run_max = run_max.max(it.bbox[2]);
            prefix_max_x.push(run_max);
        }
        Self {
            items,
            prefix_max_x,
            bounds,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn bounds(&self) -> Option<[f64; 4]> {
        (self.bounds[0] <= self.bounds[2] && self.bounds[1] <= self.bounds[3])
            .then_some(self.bounds)
    }

    pub fn append_line_capsule_intervals(
        &self,
        a: [f64; 2],
        b: [f64; 2],
        r: f64,
        inner_out: &mut Vec<[f64; 2]>,
        outer_out: &mut Vec<[f64; 2]>,
    ) {
        if !(r > 0.0 && r.is_finite()) {
            return;
        }
        let line_scale = a[0]
            .abs()
            .max(a[1].abs())
            .max(b[0].abs())
            .max(b[1].abs())
            .max(r)
            .max(1.0);
        let max_tol = (1e-9 * (1.0 + r)).max(
            256.0
                * f64::EPSILON
                * line_scale
                    .max(self.bounds[0].abs())
                    .max(self.bounds[1].abs())
                    .max(self.bounds[2].abs())
                    .max(self.bounds[3].abs()),
        );
        let pad = r + max_tol;
        let query = [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[0].max(b[0]),
            a[1].max(b[1]),
        ];
        let q = [
            query[0] - pad,
            query[1] - pad,
            query[2] + pad,
            query[3] + pad,
        ];
        if self.bounds[2] < q[0]
            || self.bounds[0] > q[2]
            || self.bounds[3] < q[1]
            || self.bounds[1] > q[3]
        {
            return;
        }
        for poly in &self.items {
            let m = poly.pts.len();
            for (bi, bbox) in poly.boxes.iter().enumerate() {
                if bbox[2] < q[0] || bbox[0] > q[2] || bbox[3] < q[1] || bbox[1] > q[3] {
                    continue;
                }
                let end = (m - 1).min((bi + 1) * ACCEL_BLOCK);
                for k in (bi * ACCEL_BLOCK + 1)..=end {
                    append_seg_capsule_interval(
                        a,
                        b,
                        poly.pts[k - 1],
                        poly.pts[k],
                        r,
                        inner_out,
                        outer_out,
                    );
                }
            }
        }
    }

    pub fn for_each_seg_near_line(
        &self,
        a: [f64; 2],
        b: [f64; 2],
        dist_lim: f64,
        box_pad: f64,
        mut f: impl FnMut([f64; 4]),
    ) {
        let query = [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[0].max(b[0]),
            a[1].max(b[1]),
        ];
        let q = [
            query[0] - box_pad,
            query[1] - box_pad,
            query[2] + box_pad,
            query[3] + box_pad,
        ];
        if self.bounds[2] < q[0]
            || self.bounds[0] > q[2]
            || self.bounds[3] < q[1]
            || self.bounds[1] > q[3]
        {
            return;
        }
        let d1x = b[0] - a[0];
        let d1y = b[1] - a[1];
        let l1 = d1x.hypot(d1y);
        let (u1x, u1y) = if l1 > 0.0 {
            (d1x / l1, d1y / l1)
        } else {
            (0.0, 0.0)
        };
        let point_to_seg = |p: [f64; 2], c: [f64; 2], d: [f64; 2]| -> f64 {
            let sx = d[0] - c[0];
            let sy = d[1] - c[1];
            let sl = sx.hypot(sy);
            if !(sl > 0.0) {
                return (p[0] - c[0]).hypot(p[1] - c[1]);
            }
            let ux = sx / sl;
            let uy = sy / sl;
            let proj = ((p[0] - c[0]) * ux + (p[1] - c[1]) * uy).clamp(0.0, sl);
            (p[0] - (c[0] + ux * proj)).hypot(p[1] - (c[1] + uy * proj))
        };
        for poly in &self.items {
            let m = poly.pts.len();
            for (bi, bbox) in poly.boxes.iter().enumerate() {
                if bbox[2] < q[0] || bbox[0] > q[2] || bbox[3] < q[1] || bbox[1] > q[3] {
                    continue;
                }
                let end = (m - 1).min((bi + 1) * ACCEL_BLOCK);
                for k in (bi * ACCEL_BLOCK + 1)..=end {
                    let c = poly.pts[k - 1];
                    let d = poly.pts[k];
                    let sb = [
                        c[0].min(d[0]) - box_pad,
                        c[1].min(d[1]) - box_pad,
                        c[0].max(d[0]) + box_pad,
                        c[1].max(d[1]) + box_pad,
                    ];
                    if sb[2] < query[0] || sb[0] > query[2] || sb[3] < query[1] || sb[1] > query[3]
                    {
                        continue;
                    }
                    let d2x = d[0] - c[0];
                    let d2y = d[1] - c[1];
                    let l2 = d2x.hypot(d2y);
                    let mut cands = [0.0_f64, 1.0, 0.0, 0.0, 0.5];
                    if l1 > 0.0 {
                        cands[2] =
                            (((c[0] - a[0]) * u1x + (c[1] - a[1]) * u1y) / l1).clamp(0.0, 1.0);
                        cands[3] =
                            (((d[0] - a[0]) * u1x + (d[1] - a[1]) * u1y) / l1).clamp(0.0, 1.0);
                        if l2 > 0.0 {
                            let u2x = d2x / l2;
                            let u2y = d2y / l2;
                            let cross = u1x * u2y - u1y * u2x;
                            if cross != 0.0 {
                                let rx = c[0] - a[0];
                                let ry = c[1] - a[1];
                                let t1 = (rx * u2y - ry * u2x) / (cross * l1);
                                if t1.is_finite() {
                                    cands[4] = t1.clamp(0.0, 1.0);
                                }
                            }
                        }
                    }
                    let mut best = f64::INFINITY;
                    for t in cands {
                        let dist = point_to_seg([a[0] + d1x * t, a[1] + d1y * t], c, d);
                        if dist < best {
                            best = dist;
                        }
                    }
                    if best < dist_lim {
                        f(sb);
                    }
                }
            }
        }
    }

    pub fn any_seg_box_overlaps(&self, query: [f64; 4], dist_lim: f64) -> bool {
        let q = [
            query[0] - dist_lim,
            query[1] - dist_lim,
            query[2] + dist_lim,
            query[3] + dist_lim,
        ];
        if self.bounds[2] < q[0]
            || self.bounds[0] > q[2]
            || self.bounds[3] < q[1]
            || self.bounds[1] > q[3]
        {
            return false;
        }
        let seg_box_dist = |p0: [f64; 2], p1: [f64; 2], b: [f64; 4]| -> f64 {
            let pt_box = |p: [f64; 2]| -> f64 {
                let dx = (b[0] - p[0]).max(0.0).max(p[0] - b[2]);
                let dy = (b[1] - p[1]).max(0.0).max(p[1] - b[3]);
                dx.hypot(dy)
            };
            let mut best = pt_box(p0).min(pt_box(p1));
            if best == 0.0 {
                return 0.0;
            }
            let corners = [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]];
            let edges = [
                (corners[0], corners[1]),
                (corners[1], corners[2]),
                (corners[2], corners[3]),
                (corners[3], corners[0]),
            ];
            let d1x = p1[0] - p0[0];
            let d1y = p1[1] - p0[1];
            let l1 = d1x.hypot(d1y);
            let (u1x, u1y) = if l1 > 0.0 {
                (d1x / l1, d1y / l1)
            } else {
                (0.0, 0.0)
            };
            for (ea, eb) in edges {
                let d2x = eb[0] - ea[0];
                let d2y = eb[1] - ea[1];
                let l2 = d2x.hypot(d2y);
                let mut cands = [0.0_f64, 1.0, 0.0, 0.0, 0.5];
                if l1 > 0.0 {
                    cands[2] =
                        (((ea[0] - p0[0]) * u1x + (ea[1] - p0[1]) * u1y) / l1).clamp(0.0, 1.0);
                    cands[3] =
                        (((eb[0] - p0[0]) * u1x + (eb[1] - p0[1]) * u1y) / l1).clamp(0.0, 1.0);
                    if l2 > 0.0 {
                        let u2x = d2x / l2;
                        let u2y = d2y / l2;
                        let cross = u1x * u2y - u1y * u2x;
                        if cross != 0.0 {
                            let rx = ea[0] - p0[0];
                            let ry = ea[1] - p0[1];
                            let t1 = (rx * u2y - ry * u2x) / (cross * l1);
                            if t1.is_finite() {
                                cands[4] = t1.clamp(0.0, 1.0);
                            }
                        }
                    }
                }
                for t in cands {
                    let pt = [p0[0] + d1x * t, p0[1] + d1y * t];
                    let d = pt_box(pt);
                    if d < best {
                        best = d;
                        if best == 0.0 {
                            return 0.0;
                        }
                    }
                }
            }
            best
        };
        for poly in &self.items {
            let m = poly.pts.len();
            for (bi, bbox) in poly.boxes.iter().enumerate() {
                if bbox[2] < q[0] || bbox[0] > q[2] || bbox[3] < q[1] || bbox[1] > q[3] {
                    continue;
                }
                let end = (m - 1).min((bi + 1) * ACCEL_BLOCK);
                for k in (bi * ACCEL_BLOCK + 1)..=end {
                    let p0 = poly.pts[k - 1];
                    let p1 = poly.pts[k];
                    if p0[0].max(p1[0]) + dist_lim >= query[0]
                        && p0[0].min(p1[0]) - dist_lim <= query[2]
                        && p0[1].max(p1[1]) + dist_lim >= query[1]
                        && p0[1].min(p1[1]) - dist_lim <= query[3]
                        && seg_box_dist(p0, p1, query) < dist_lim
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    pub fn any_seg_box_contains(&self, query: [f64; 4], dist_lim: f64) -> bool {
        if self.bounds[0] - dist_lim > query[0]
            || self.bounds[2] + dist_lim < query[2]
            || self.bounds[1] - dist_lim > query[1]
            || self.bounds[3] + dist_lim < query[3]
        {
            return false;
        }
        let corners = [
            [query[0], query[1]],
            [query[2], query[1]],
            [query[2], query[3]],
            [query[0], query[3]],
        ];
        for poly in &self.items {
            let m = poly.pts.len();
            for (bi, bbox) in poly.boxes.iter().enumerate() {
                if bbox[0] - dist_lim > query[0]
                    || bbox[2] + dist_lim < query[2]
                    || bbox[1] - dist_lim > query[1]
                    || bbox[3] + dist_lim < query[3]
                {
                    continue;
                }
                let end = (m - 1).min((bi + 1) * ACCEL_BLOCK);
                for k in (bi * ACCEL_BLOCK + 1)..=end {
                    let p0 = poly.pts[k - 1];
                    let p1 = poly.pts[k];
                    if p0[0].min(p1[0]) - dist_lim <= query[0]
                        && p0[0].max(p1[0]) + dist_lim >= query[2]
                        && p0[1].min(p1[1]) - dist_lim <= query[1]
                        && p0[1].max(p1[1]) + dist_lim >= query[3]
                    {
                        let sx = p1[0] - p0[0];
                        let sy = p1[1] - p0[1];
                        let sl = sx.hypot(sy);
                        let (ux, uy) = if sl > 0.0 {
                            (sx / sl, sy / sl)
                        } else {
                            (0.0, 0.0)
                        };
                        let all_inside = corners.iter().all(|&c| {
                            let d = if sl > 0.0 {
                                let proj =
                                    ((c[0] - p0[0]) * ux + (c[1] - p0[1]) * uy).clamp(0.0, sl);
                                (c[0] - (p0[0] + ux * proj)).hypot(c[1] - (p0[1] + uy * proj))
                            } else {
                                (c[0] - p0[0]).hypot(c[1] - p0[1])
                            };
                            d < dist_lim
                        });
                        if all_inside {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    pub fn seg_distance(&self, a: [f64; 2], b: [f64; 2]) -> f64 {
        let seg_box = [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[0].max(b[0]),
            a[1].max(b[1]),
        ];
        let d1x = b[0] - a[0];
        let d1y = b[1] - a[1];
        let l1 = d1x.hypot(d1y);
        let (u1x, u1y) = if l1 > 0.0 {
            (d1x / l1, d1y / l1)
        } else {
            (0.0, 0.0)
        };
        let point_to_seg = |p: [f64; 2], c: [f64; 2], d: [f64; 2]| -> f64 {
            let sx = d[0] - c[0];
            let sy = d[1] - c[1];
            let sl = sx.hypot(sy);
            if !(sl > 0.0) {
                return (p[0] - c[0]).hypot(p[1] - c[1]);
            }
            let ux = sx / sl;
            let uy = sy / sl;
            let proj = ((p[0] - c[0]) * ux + (p[1] - c[1]) * uy).clamp(0.0, sl);
            (p[0] - (c[0] + ux * proj)).hypot(p[1] - (c[1] + uy * proj))
        };
        let mut best = f64::INFINITY;
        for poly in &self.items {
            let m = poly.pts.len();
            for (bi, bbox) in poly.boxes.iter().enumerate() {
                let ox = (bbox[0] - seg_box[2]).max(0.0).max(seg_box[0] - bbox[2]);
                let oy = (bbox[1] - seg_box[3]).max(0.0).max(seg_box[1] - bbox[3]);
                if ox.hypot(oy) >= best {
                    continue;
                }
                let end = (m - 1).min((bi + 1) * ACCEL_BLOCK);
                for k in (bi * ACCEL_BLOCK + 1)..=end {
                    let c = poly.pts[k - 1];
                    let d = poly.pts[k];
                    let d2x = d[0] - c[0];
                    let d2y = d[1] - c[1];
                    let l2 = d2x.hypot(d2y);
                    let mut cands = [0.0_f64, 1.0, 0.0, 0.0, 0.5];
                    if l1 > 0.0 {
                        cands[2] =
                            (((c[0] - a[0]) * u1x + (c[1] - a[1]) * u1y) / l1).clamp(0.0, 1.0);
                        cands[3] =
                            (((d[0] - a[0]) * u1x + (d[1] - a[1]) * u1y) / l1).clamp(0.0, 1.0);
                        if l2 > 0.0 {
                            let u2x = d2x / l2;
                            let u2y = d2y / l2;
                            let cross = u1x * u2y - u1y * u2x;
                            if cross != 0.0 {
                                let rx = c[0] - a[0];
                                let ry = c[1] - a[1];
                                let t1 = (rx * u2y - ry * u2x) / (cross * l1);
                                if t1.is_finite() {
                                    cands[4] = t1.clamp(0.0, 1.0);
                                }
                            }
                        }
                    }
                    for t in cands {
                        let pt = [a[0] + d1x * t, a[1] + d1y * t];
                        let dist = point_to_seg(pt, c, d);
                        if dist < best {
                            best = dist;
                            if best == 0.0 {
                                return 0.0;
                            }
                        }
                    }
                }
            }
        }
        best
    }

    pub fn distance(&self, [px, py]: [f64; 2]) -> f64 {
        let mut best = f64::INFINITY;
        let check_poly = |poly: &PolyBlock, best: &mut f64| {
            let pox = (poly.bbox[0] - px).max(0.0).max(px - poly.bbox[2]);
            let poy = (poly.bbox[1] - py).max(0.0).max(py - poly.bbox[3]);
            if pox * pox + poy * poy > *best {
                return;
            }
            let m = poly.pts.len();
            for (b, bbox) in poly.boxes.iter().enumerate() {
                let ox = (bbox[0] - px).max(0.0).max(px - bbox[2]);
                let oy = (bbox[1] - py).max(0.0).max(py - bbox[3]);
                if ox * ox + oy * oy > *best {
                    continue;
                }
                let end = (m - 1).min((b + 1) * ACCEL_BLOCK);
                for k in (b * ACCEL_BLOCK + 1)..=end {
                    let [ax, ay] = poly.pts[k - 1];
                    let dx = poly.pts[k][0] - ax;
                    let dy = poly.pts[k][1] - ay;
                    let l2 = dx * dx + dy * dy;
                    let denom = if l2 != 0.0 { l2 } else { 1.0 };
                    let t = (((px - ax) * dx + (py - ay) * dy) / denom).clamp(0.0, 1.0);
                    let ex = px - ax - t * dx;
                    let ey = py - ay - t * dy;
                    let d2 = ex * ex + ey * ey;
                    if d2 < *best {
                        *best = d2;
                    }
                }
            }
        };
        let n = self.items.len();
        let center = self.items.partition_point(|it| it.bbox[0] < px);
        let mut left = center;
        let mut right = center;
        while left > 0 || right < n {
            if right < n {
                let dx_r = (self.items[right].bbox[0] - px).max(0.0);
                if dx_r * dx_r > best {
                    right = n;
                } else {
                    check_poly(&self.items[right], &mut best);
                    right += 1;
                }
            }
            if left > 0 {
                let dx_l = (px - self.prefix_max_x[left - 1]).max(0.0);
                if dx_l * dx_l > best {
                    left = 0;
                } else {
                    left -= 1;
                    check_poly(&self.items[left], &mut best);
                }
            }
        }
        best.sqrt()
    }

    pub fn distance_capped(&self, [px, py]: [f64; 2], cap: f64) -> f64 {
        if self.items.is_empty() {
            return f64::INFINITY;
        }
        if !cap.is_finite() {
            return self.distance([px, py]);
        }
        if cap <= 0.0 {
            return f64::INFINITY;
        }
        let cap2 = cap * cap;
        let bx = (self.bounds[0] - px).max(0.0).max(px - self.bounds[2]);
        let by = (self.bounds[1] - py).max(0.0).max(py - self.bounds[3]);
        if bx * bx + by * by >= cap2 {
            return f64::INFINITY;
        }
        let mut best = cap2;
        let mut found = false;
        let check_poly = |poly: &PolyBlock, best: &mut f64, found: &mut bool| {
            let pox = (poly.bbox[0] - px).max(0.0).max(px - poly.bbox[2]);
            let poy = (poly.bbox[1] - py).max(0.0).max(py - poly.bbox[3]);
            if pox * pox + poy * poy >= *best {
                return;
            }
            let m = poly.pts.len();
            for (b, bbox) in poly.boxes.iter().enumerate() {
                let ox = (bbox[0] - px).max(0.0).max(px - bbox[2]);
                let oy = (bbox[1] - py).max(0.0).max(py - bbox[3]);
                if ox * ox + oy * oy >= *best {
                    continue;
                }
                let end = (m - 1).min((b + 1) * ACCEL_BLOCK);
                for k in (b * ACCEL_BLOCK + 1)..=end {
                    let [ax, ay] = poly.pts[k - 1];
                    let dx = poly.pts[k][0] - ax;
                    let dy = poly.pts[k][1] - ay;
                    let l2 = dx * dx + dy * dy;
                    let denom = if l2 != 0.0 { l2 } else { 1.0 };
                    let t = (((px - ax) * dx + (py - ay) * dy) / denom).clamp(0.0, 1.0);
                    let ex = px - ax - t * dx;
                    let ey = py - ay - t * dy;
                    let d2 = ex * ex + ey * ey;
                    if d2 < *best {
                        *best = d2;
                        *found = true;
                    }
                }
            }
        };
        let n = self.items.len();
        let center = self.items.partition_point(|it| it.bbox[0] < px);
        let mut left = center;
        let mut right = center;
        while left > 0 || right < n {
            if right < n {
                let dx_r = (self.items[right].bbox[0] - px).max(0.0);
                if dx_r * dx_r >= best {
                    right = n;
                } else {
                    check_poly(&self.items[right], &mut best, &mut found);
                    right += 1;
                }
            }
            if left > 0 {
                let dx_l = (px - self.prefix_max_x[left - 1]).max(0.0);
                if dx_l * dx_l >= best {
                    left = 0;
                } else {
                    left -= 1;
                    check_poly(&self.items[left], &mut best, &mut found);
                }
            }
        }
        if found { best.sqrt() } else { f64::INFINITY }
    }

    pub fn distance_lt(&self, [px, py]: [f64; 2], limit: f64) -> bool {
        if self.items.is_empty() || !(limit > 0.0) {
            return false;
        }
        if !limit.is_finite() {
            return true;
        }
        let lim2 = limit * limit;
        let bx = (self.bounds[0] - px).max(0.0).max(px - self.bounds[2]);
        let by = (self.bounds[1] - py).max(0.0).max(py - self.bounds[3]);
        if bx * bx + by * by >= lim2 {
            return false;
        }
        let check_poly = |poly: &PolyBlock| -> bool {
            let pox = (poly.bbox[0] - px).max(0.0).max(px - poly.bbox[2]);
            let poy = (poly.bbox[1] - py).max(0.0).max(py - poly.bbox[3]);
            if pox * pox + poy * poy >= lim2 {
                return false;
            }
            let m = poly.pts.len();
            for (b, bbox) in poly.boxes.iter().enumerate() {
                let ox = (bbox[0] - px).max(0.0).max(px - bbox[2]);
                let oy = (bbox[1] - py).max(0.0).max(py - bbox[3]);
                if ox * ox + oy * oy >= lim2 {
                    continue;
                }
                let end = (m - 1).min((b + 1) * ACCEL_BLOCK);
                for k in (b * ACCEL_BLOCK + 1)..=end {
                    let [ax, ay] = poly.pts[k - 1];
                    let dx = poly.pts[k][0] - ax;
                    let dy = poly.pts[k][1] - ay;
                    let l2 = dx * dx + dy * dy;
                    let denom = if l2 != 0.0 { l2 } else { 1.0 };
                    let t = (((px - ax) * dx + (py - ay) * dy) / denom).clamp(0.0, 1.0);
                    let ex = px - ax - t * dx;
                    let ey = py - ay - t * dy;
                    let d2 = ex * ex + ey * ey;
                    if d2 < lim2 {
                        return true;
                    }
                }
            }
            false
        };
        let n = self.items.len();
        let center = self.items.partition_point(|it| it.bbox[0] < px);
        let mut left = center;
        let mut right = center;
        while left > 0 || right < n {
            if right < n {
                let dx_r = (self.items[right].bbox[0] - px).max(0.0);
                if dx_r * dx_r >= lim2 {
                    right = n;
                } else if check_poly(&self.items[right]) {
                    return true;
                } else {
                    right += 1;
                }
            }
            if left > 0 {
                let dx_l = (px - self.prefix_max_x[left - 1]).max(0.0);
                if dx_l * dx_l >= lim2 {
                    left = 0;
                } else {
                    left -= 1;
                    if check_poly(&self.items[left]) {
                        return true;
                    }
                }
            }
        }
        false
    }

    pub fn visit_segs_near<F>(&self, [px, py]: [f64; 2], mut max_d: f64, mut f: F)
    where
        F: FnMut([f64; 2], [f64; 2], usize) -> f64,
    {
        let n = self.items.len();
        if n == 0 {
            return;
        }
        if max_d.is_finite() {
            if max_d < 0.0 {
                return;
            }
            let bx = (self.bounds[0] - px).max(0.0).max(px - self.bounds[2]);
            let by = (self.bounds[1] - py).max(0.0).max(py - self.bounds[3]);
            if bx * bx + by * by > max_d * max_d + 1e-11 {
                return;
            }
        }
        let center = self.items.partition_point(|it| it.bbox[0] < px);
        let mut left = center;
        let mut right = center;
        let mut visit_poly = |poly: &PolyBlock, max_d: &mut f64| {
            if max_d.is_finite() {
                if *max_d < 0.0 {
                    return;
                }
                let pox = (poly.bbox[0] - px).max(0.0).max(px - poly.bbox[2]);
                let poy = (poly.bbox[1] - py).max(0.0).max(py - poly.bbox[3]);
                if pox * pox + poy * poy > (*max_d) * (*max_d) + 1e-11 {
                    return;
                }
            }
            let m = poly.pts.len();
            for (b, bbox) in poly.boxes.iter().enumerate() {
                if max_d.is_finite() {
                    if *max_d < 0.0 {
                        return;
                    }
                    let ox = (bbox[0] - px).max(0.0).max(px - bbox[2]);
                    let oy = (bbox[1] - py).max(0.0).max(py - bbox[3]);
                    if ox * ox + oy * oy > (*max_d) * (*max_d) + 1e-11 {
                        continue;
                    }
                }
                let end = (m - 1).min((b + 1) * ACCEL_BLOCK);
                for k in (b * ACCEL_BLOCK + 1)..=end {
                    *max_d = f(poly.pts[k - 1], poly.pts[k], poly.seg_offset + k - 1);
                }
            }
        };
        while left > 0 || right < n {
            if right < n {
                if max_d.is_finite() {
                    let dx_r = (self.items[right].bbox[0] - px).max(0.0);
                    if max_d < 0.0 || dx_r * dx_r > max_d * max_d + 1e-11 {
                        right = n;
                    } else {
                        visit_poly(&self.items[right], &mut max_d);
                        right += 1;
                    }
                } else {
                    visit_poly(&self.items[right], &mut max_d);
                    right += 1;
                }
            }
            if left > 0 {
                if max_d.is_finite() {
                    let dx_l = (px - self.prefix_max_x[left - 1]).max(0.0);
                    if max_d < 0.0 || dx_l * dx_l > max_d * max_d + 1e-11 {
                        left = 0;
                    } else {
                        left -= 1;
                        visit_poly(&self.items[left], &mut max_d);
                    }
                } else {
                    left -= 1;
                    visit_poly(&self.items[left], &mut max_d);
                }
            }
        }
    }

    pub fn inside(&self, [px, py]: [f64; 2]) -> bool {
        if px < self.bounds[0] || px > self.bounds[2] || py < self.bounds[1] || py > self.bounds[3]
        {
            return false;
        }
        let mut w = false;
        for poly in &self.items {
            for k in 1..poly.pts.len() {
                let [ax, ay] = poly.pts[k - 1];
                let [bx, by] = poly.pts[k];
                if (ay > py) != (by > py) && px < ax + ((py - ay) * (bx - ax)) / (by - ay) {
                    w = !w;
                }
            }
        }
        w
    }
}

pub(crate) fn distance(p: [f64; 2], polys: &[Vec<[f64; 2]>]) -> f64 {
    let mut best = f64::INFINITY;
    for poly in polys {
        for k in 1..poly.len() {
            let [ax, ay] = poly[k - 1];
            let dx = poly[k][0] - ax;
            let dy = poly[k][1] - ay;
            let l2 = dx * dx + dy * dy;
            let denom = if l2 != 0.0 { l2 } else { 1.0 };
            let t = (((p[0] - ax) * dx + (p[1] - ay) * dy) / denom).clamp(0.0, 1.0);
            let ex = p[0] - ax - t * dx;
            let ey = p[1] - ay - t * dy;
            let d2 = ex * ex + ey * ey;
            if d2 < best {
                best = d2;
            }
        }
    }
    best.sqrt()
}

pub(crate) fn inside([px, py]: [f64; 2], polys: &[Vec<[f64; 2]>]) -> bool {
    let mut w = false;
    for poly in polys {
        for k in 1..poly.len() {
            let [ax, ay] = poly[k - 1];
            let [bx, by] = poly[k];
            if (ay > py) != (by > py) && px < ax + ((py - ay) * (bx - ax)) / (by - ay) {
                w = !w;
            }
        }
    }
    w
}

/// Maximum local stroke width accepted by `fit_ends` (`4 * s / 0.05 <= 163_840` discrete grid
/// steps per endpoint, covering every standard 24x24 icon and up to ~1000x scaled local layers).
/// Layers above this safety bound (e.g. untrusted `sc = 1e-16`) skip fitting uniformly in `O(1)`,
/// while every in-bounds layer executes exact step-by-step discrete search without heuristic skips.
const MAX_FIT_ENDS_STROKE: f64 = 2_048.0;

/// Direct port of `ends.mjs::fitEnds`.
pub(crate) fn fit_ends(
    d: &str,
    host_d: &str,
    host_is_solid: bool,
    s: f64,
    mode_in: bool,
) -> String {
    if !(s.is_finite() && s > 0.0 && s <= MAX_FIT_ENDS_STROKE) {
        return d.to_string();
    }
    let mut cmds = parse_path(d);
    if cmds.len() < 2 || cmds[0].c != b'M' || cmds.iter().any(|m| m.c == b'Z') {
        return d.to_string();
    }
    let mut h_polys = flatten(host_d);
    if host_is_solid {
        for poly in &mut h_polys {
            if poly.len() >= 2 && poly.first() != poly.last() {
                poly.push(poly[0]);
            }
        }
    }
    let accel = AccelPolys::new(&h_polys);
    let edge = if host_is_solid { 0.0 } else { s * 0.5 };
    let depth = |p: [f64; 2]| {
        let dist = accel.distance(p);
        if accel.inside(p) {
            dist + edge
        } else {
            edge - dist
        }
    };
    let ok = |p: [f64; 2]| {
        if mode_in {
            depth(p) >= 1.5 * s - 1e-3
        } else {
            depth(p) <= -s * 0.5 + 1e-3
        }
    };
    let near = |p: [f64; 2]| depth(p) < 2.0 * s;
    let step = 0.05_f64;
    let max_t = 4.0 * s;

    // Move start
    {
        let p0 = [cmds[0].a[0], cmds[0].a[1]];
        if near(p0) && !ok(p0) {
            let first = cmds[1];
            if first.c == b'L' {
                let [ex, ey] = [first.a[0], first.a[1]];
                let l = (ex - p0[0]).hypot(ey - p0[1]);
                if l > 1e-9 {
                    let ux = (ex - p0[0]) / l;
                    let uy = (ey - p0[1]) / l;
                    let dir = if mode_in { 1.0 } else { -1.0 };
                    let vx = dir * ux;
                    let vy = dir * uy;
                    let limit = if mode_in {
                        max_t.min((l - 0.5).max(0.0))
                    } else {
                        max_t
                    };
                    let max_steps = ((limit + 1e-12) / step).floor().max(0.0) as usize;
                    for step_idx in 1..=max_steps {
                        let t = step_idx as f64 * step;
                        let q = [p0[0] + vx * t, p0[1] + vy * t];
                        if ok(q) {
                            cmds[0].a[0] = q[0];
                            cmds[0].a[1] = q[1];
                            break;
                        }
                    }
                }
            } else if first.c == b'A' {
                let other = [first.a[5], first.a[6]];
                let e = arc_centre(p0[0], p0[1], first.args());
                let (eff_rx, eff_ry) = e.ellipse.map_or((e.r, e.r), |el| (el.rx, el.ry));
                let rad = eff_rx.max(eff_ry);
                if e.r.is_finite() && rad.is_finite() && rad > 1e-9 && e.dt != 0.0 {
                    let sgn = e.dt.signum();
                    let dir = if mode_in { 1.0 } else { -1.0 };
                    let step_sign = sgn * dir;
                    let limit = if mode_in {
                        max_t.min((e.dt.abs() * rad - 0.5).max(0.0))
                    } else {
                        let remaining_len = (TAU - e.dt.abs()).max(0.0) * rad;
                        max_t.min(remaining_len)
                    };
                    let max_steps = ((limit + 1e-12) / step).floor().max(0.0) as usize;
                    for step_idx in 1..=max_steps {
                        let t = step_idx as f64 * step;
                        let th = e.t1 + step_sign * (t / rad);
                        let q = arc_at(&e, th);
                        let nd = e.dt - step_sign * (t / rad);
                        if nd.abs() > 0.0
                            && nd.abs() < TAU
                            && (q[0] != other[0] || q[1] != other[1])
                            && ok(q)
                        {
                            cmds[0].a[0] = q[0];
                            cmds[0].a[1] = q[1];
                            cmds[1].a[0] = eff_rx;
                            cmds[1].a[1] = eff_ry;
                            cmds[1].a[3] = if nd.abs() > PI { 1.0 } else { 0.0 };
                            break;
                        }
                    }
                }
            }
        }
    }

    // Move end
    {
        let last_idx = cmds.len() - 1;
        let from = cmds[last_idx - 1].end_xy();
        let p1 = cmds[last_idx].end_xy();
        if near(p1) && !ok(p1) {
            let last = cmds[last_idx];
            if last.c == b'L' {
                let l = (p1[0] - from[0]).hypot(p1[1] - from[1]);
                if l > 1e-9 {
                    let ux = (p1[0] - from[0]) / l;
                    let uy = (p1[1] - from[1]) / l;
                    let dir = if mode_in { -1.0 } else { 1.0 };
                    let vx = dir * ux;
                    let vy = dir * uy;
                    let limit = if mode_in {
                        max_t.min((l - 0.5).max(0.0))
                    } else {
                        max_t
                    };
                    let max_steps = ((limit + 1e-12) / step).floor().max(0.0) as usize;
                    for step_idx in 1..=max_steps {
                        let t = step_idx as f64 * step;
                        let q = [p1[0] + vx * t, p1[1] + vy * t];
                        if ok(q) {
                            cmds[last_idx].a[0] = q[0];
                            cmds[last_idx].a[1] = q[1];
                            break;
                        }
                    }
                }
            } else if last.c == b'A' {
                let e = arc_centre(from[0], from[1], last.args());
                let (eff_rx, eff_ry) = e.ellipse.map_or((e.r, e.r), |el| (el.rx, el.ry));
                let rad = eff_rx.max(eff_ry);
                if e.r.is_finite() && rad.is_finite() && rad > 1e-9 && e.dt != 0.0 {
                    let sgn = e.dt.signum();
                    let dir = if mode_in { -1.0 } else { 1.0 };
                    let step_sign = sgn * dir;
                    let t2 = e.t1 + e.dt;
                    let limit = if mode_in {
                        max_t.min((e.dt.abs() * rad - 0.5).max(0.0))
                    } else {
                        let remaining_len = (TAU - e.dt.abs()).max(0.0) * rad;
                        max_t.min(remaining_len)
                    };
                    let max_steps = ((limit + 1e-12) / step).floor().max(0.0) as usize;
                    for step_idx in 1..=max_steps {
                        let t = step_idx as f64 * step;
                        let th = t2 + step_sign * (t / rad);
                        let q = arc_at(&e, th);
                        let nd = e.dt + step_sign * (t / rad);
                        if nd.abs() > 0.0
                            && nd.abs() < TAU
                            && (q[0] != from[0] || q[1] != from[1])
                            && ok(q)
                        {
                            cmds[last_idx].a[0] = eff_rx;
                            cmds[last_idx].a[1] = eff_ry;
                            cmds[last_idx].a[5] = q[0];
                            cmds[last_idx].a[6] = q[1];
                            cmds[last_idx].a[3] = if nd.abs() > PI { 1.0 } else { 0.0 };
                            break;
                        }
                    }
                }
            }
        }
    }

    write_cmds(&cmds)
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum PathSeg {
    Line {
        a: [f64; 2],
        b: [f64; 2],
    },
    Cubic {
        a: [f64; 2],
        c1: [f64; 2],
        c2: [f64; 2],
        b: [f64; 2],
    },
    Arc {
        o: [f64; 2],
        rx: f64,
        ry: f64,
        rot: f64,
        ph: f64,
        t1: f64,
        dt: f64,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct SubSegs {
    pub segs: Vec<PathSeg>,
    pub closed: bool,
}

fn lerp2(p: [f64; 2], q: [f64; 2], u: f64) -> [f64; 2] {
    [p[0] + (q[0] - p[0]) * u, p[1] + (q[1] - p[1]) * u]
}

pub(crate) fn seg_at(sg: &PathSeg, u: f64) -> [f64; 2] {
    match *sg {
        PathSeg::Line { a, b } => lerp2(a, b, u),
        PathSeg::Arc {
            o,
            rx,
            ry,
            ph,
            t1,
            dt,
            ..
        } => {
            let t = t1 + dt * u;
            let (sn, cs) = ph.sin_cos();
            let (ts, tc) = t.sin_cos();
            [
                o[0] + rx * tc * cs - ry * ts * sn,
                o[1] + rx * tc * sn + ry * ts * cs,
            ]
        }
        PathSeg::Cubic { a, c1, c2, b } => {
            let p = lerp2(a, c1, u);
            let q = lerp2(c1, c2, u);
            let w = lerp2(c2, b, u);
            lerp2(lerp2(p, q, u), lerp2(q, w, u), u)
        }
    }
}

pub(crate) fn seg_len(sg: &PathSeg, u0: f64, u1: f64) -> f64 {
    let mut len = 0.0_f64;
    let mut p = seg_at(sg, u0);
    for j in 1..=16 {
        let q = seg_at(sg, u0 + ((u1 - u0) * j as f64) / 16.0);
        len += (q[0] - p[0]).hypot(q[1] - p[1]);
        p = q;
    }
    len
}

pub(crate) fn seg_piece(sg: &PathSeg, u: f64, v: f64) -> String {
    let end = seg_at(sg, v);
    let mut out = String::with_capacity(48);
    match *sg {
        PathSeg::Line { .. } => {
            out.push('L');
            push_pt(&mut out, end[0], end[1]);
        }
        PathSeg::Arc {
            rx, ry, rot, dt, ..
        } => {
            out.push('A');
            push_num(&mut out, rx);
            out.push(' ');
            push_num(&mut out, ry);
            out.push(' ');
            push_num(&mut out, rot);
            out.push(' ');
            out.push(if (dt * (v - u)).abs() > PI { '1' } else { '0' });
            out.push(' ');
            out.push(if dt > 0.0 { '1' } else { '0' });
            out.push(' ');
            push_pt(&mut out, end[0], end[1]);
        }
        PathSeg::Cubic { a, c1, c2, b } => {
            let st = [a, c1, c2, b];
            let blossom = |u1: f64, u2: f64, u3: f64| {
                let r1 = [
                    lerp2(st[0], st[1], u1),
                    lerp2(st[1], st[2], u1),
                    lerp2(st[2], st[3], u1),
                ];
                let r2 = [lerp2(r1[0], r1[1], u2), lerp2(r1[1], r1[2], u2)];
                lerp2(r2[0], r2[1], u3)
            };
            let p1 = blossom(u, u, v);
            let p2 = blossom(u, v, v);
            out.push('C');
            push_pt(&mut out, p1[0], p1[1]);
            out.push(' ');
            push_pt(&mut out, p2[0], p2[1]);
            out.push(' ');
            push_pt(&mut out, end[0], end[1]);
        }
    }
    out
}

fn make_arc_seg(a: [f64; 2], args: &[f64]) -> PathSeg {
    let (mut rx, mut ry, rot, large, sweep, bx, by) = (
        args[0].abs(),
        args[1].abs(),
        args[2],
        args[3],
        args[4],
        args[5],
        args[6],
    );
    let ph = (rot * PI) / 180.0;
    let (sn, cs) = ph.sin_cos();
    let dx = (a[0] - bx) * 0.5;
    let dy = (a[1] - by) * 0.5;
    let x1 = cs * dx + sn * dy;
    let y1 = -sn * dx + cs * dy;
    if rx > 1e-12 && ry > 1e-12 {
        let lam = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
        if lam > 1.0 {
            let s = lam.sqrt();
            rx *= s;
            ry *= s;
        }
    }
    let num2 = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let co = (if (large != 0.0) == (sweep != 0.0) {
        -1.0
    } else {
        1.0
    }) * (num2 / den.max(1e-12)).max(0.0).sqrt();
    let cxp = if ry > 1e-12 { (co * rx * y1) / ry } else { 0.0 };
    let cyp = if rx > 1e-12 {
        (-co * ry * x1) / rx
    } else {
        0.0
    };
    let ox = cs * cxp - sn * cyp + (a[0] + bx) * 0.5;
    let oy = sn * cxp + cs * cyp + (a[1] + by) * 0.5;
    let ang = |ux: f64, uy: f64, vx: f64, vy: f64| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    let ux = if rx > 1e-12 { (x1 - cxp) / rx } else { 1.0 };
    let uy = if ry > 1e-12 { (y1 - cyp) / ry } else { 0.0 };
    let vx = if rx > 1e-12 { (-x1 - cxp) / rx } else { -1.0 };
    let vy = if ry > 1e-12 { (-y1 - cyp) / ry } else { 0.0 };
    let t1 = ang(1.0, 0.0, ux, uy);
    let mut dt = ang(ux, uy, vx, vy);
    if sweep == 0.0 && dt > 0.0 {
        dt -= TAU;
    } else if sweep != 0.0 && dt < 0.0 {
        dt += TAU;
    }
    PathSeg::Arc {
        o: [ox, oy],
        rx,
        ry,
        rot,
        ph,
        t1,
        dt,
    }
}

/// Direct port of `kit.mjs::segmentsOf` (returns `None` when relative commands exist).
pub(crate) fn segments_of_strict(d: &str) -> Option<Vec<SubSegs>> {
    let toks = lex_svg(d);
    if toks
        .iter()
        .any(|t| matches!(t, RawTok::Cmd(c) if c.is_ascii_lowercase()))
    {
        return None;
    }
    let mut subs = Vec::<SubSegs>::new();
    let mut i = 0usize;
    let mut c = 0u8;
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    let mut x0 = 0.0_f64;
    let mut y0 = 0.0_f64;
    let mut prev_cmd = 0u8;
    let mut prev_c2 = [0.0_f64; 2];
    let mut prev_q = [0.0_f64; 2];
    while i < toks.len() {
        if let RawTok::Cmd(ch) = toks[i] {
            c = ch;
            i += 1;
        }
        let next_num = |idx: &mut usize| -> f64 {
            if *idx < toks.len() {
                let v = match toks[*idx] {
                    RawTok::Num(s) => s.parse::<f64>().unwrap_or(0.0),
                    RawTok::Cmd(_) | RawTok::Comma => 0.0,
                };
                *idx += 1;
                v
            } else {
                0.0
            }
        };
        match c {
            b'M' => {
                x = next_num(&mut i);
                y = next_num(&mut i);
                x0 = x;
                y0 = y;
                subs.push(SubSegs {
                    segs: Vec::new(),
                    closed: false,
                });
                c = b'L';
                prev_cmd = b'M';
            }
            b'L' | b'H' | b'V' => {
                let b = match c {
                    b'L' => [next_num(&mut i), next_num(&mut i)],
                    b'H' => [next_num(&mut i), y],
                    _ => [x, next_num(&mut i)],
                };
                if let Some(cur) = subs.last_mut() {
                    cur.segs.push(PathSeg::Line { a: [x, y], b });
                }
                x = b[0];
                y = b[1];
                prev_cmd = c;
            }
            b'C' => {
                let q = [
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                ];
                if let Some(cur) = subs.last_mut() {
                    cur.segs.push(PathSeg::Cubic {
                        a: [x, y],
                        c1: [q[0], q[1]],
                        c2: [q[2], q[3]],
                        b: [q[4], q[5]],
                    });
                }
                prev_c2 = [q[2], q[3]];
                x = q[4];
                y = q[5];
                prev_cmd = b'C';
            }
            b'S' => {
                let c1 = if matches!(prev_cmd, b'C' | b'S') {
                    [2.0 * x - prev_c2[0], 2.0 * y - prev_c2[1]]
                } else {
                    [x, y]
                };
                let c2 = [next_num(&mut i), next_num(&mut i)];
                let b = [next_num(&mut i), next_num(&mut i)];
                if let Some(cur) = subs.last_mut() {
                    cur.segs.push(PathSeg::Cubic {
                        a: [x, y],
                        c1,
                        c2,
                        b,
                    });
                }
                prev_c2 = c2;
                x = b[0];
                y = b[1];
                prev_cmd = b'S';
            }
            b'Q' => {
                let qx = next_num(&mut i);
                let qy = next_num(&mut i);
                let bx = next_num(&mut i);
                let by = next_num(&mut i);
                if let Some(cur) = subs.last_mut() {
                    cur.segs.push(PathSeg::Cubic {
                        a: [x, y],
                        c1: [x + (2.0 / 3.0) * (qx - x), y + (2.0 / 3.0) * (qy - y)],
                        c2: [bx + (2.0 / 3.0) * (qx - bx), by + (2.0 / 3.0) * (qy - by)],
                        b: [bx, by],
                    });
                }
                prev_q = [qx, qy];
                x = bx;
                y = by;
                prev_cmd = b'Q';
            }
            b'T' => {
                let q = if matches!(prev_cmd, b'Q' | b'T') {
                    [2.0 * x - prev_q[0], 2.0 * y - prev_q[1]]
                } else {
                    [x, y]
                };
                let bx = next_num(&mut i);
                let by = next_num(&mut i);
                if let Some(cur) = subs.last_mut() {
                    cur.segs.push(PathSeg::Cubic {
                        a: [x, y],
                        c1: [x + (2.0 / 3.0) * (q[0] - x), y + (2.0 / 3.0) * (q[1] - y)],
                        c2: [
                            bx + (2.0 / 3.0) * (q[0] - bx),
                            by + (2.0 / 3.0) * (q[1] - by),
                        ],
                        b: [bx, by],
                    });
                }
                prev_q = q;
                x = bx;
                y = by;
                prev_cmd = b'T';
            }
            b'A' => {
                let q = [
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                ];
                let seg = make_arc_seg([x, y], &q);
                if let Some(cur) = subs.last_mut() {
                    cur.segs.push(seg);
                }
                x = q[5];
                y = q[6];
                prev_cmd = b'A';
            }
            b'Z' => {
                if let Some(cur) = subs.last_mut() {
                    if (x - x0).hypot(y - y0) > 1e-6 {
                        cur.segs.push(PathSeg::Line {
                            a: [x, y],
                            b: [x0, y0],
                        });
                    }
                    cur.closed = true;
                }
                x = x0;
                y = y0;
                prev_cmd = b'Z';
                if i < toks.len() && matches!(toks[i], RawTok::Cmd(_)) {
                    continue;
                } else {
                    break;
                }
            }
            _ => {
                return None;
            }
        }
    }
    Some(subs)
}

/// Direct port of `tidy.mjs::segsOf` (supports `Q` & relative commands via `parse_path`).
pub(crate) fn segs_of_normalized(d: &str) -> Vec<SubSegs> {
    let mut subs = Vec::<SubSegs>::new();
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    let mut x0 = 0.0_f64;
    let mut y0 = 0.0_f64;
    for cmd in parse_path(d) {
        let a = cmd.args();
        match cmd.c {
            b'M' => {
                x = a[0];
                y = a[1];
                x0 = x;
                y0 = y;
                subs.push(SubSegs {
                    segs: Vec::new(),
                    closed: false,
                });
            }
            b'Z' => {
                if let Some(cur) = subs.last_mut() {
                    if (x - x0).hypot(y - y0) > 1e-6 {
                        cur.segs.push(PathSeg::Line {
                            a: [x, y],
                            b: [x0, y0],
                        });
                    }
                    cur.closed = true;
                }
                x = x0;
                y = y0;
            }
            b'L' => {
                if let Some(cur) = subs.last_mut() {
                    cur.segs.push(PathSeg::Line {
                        a: [x, y],
                        b: [a[0], a[1]],
                    });
                }
                x = a[0];
                y = a[1];
            }
            b'C' => {
                if let Some(cur) = subs.last_mut() {
                    cur.segs.push(PathSeg::Cubic {
                        a: [x, y],
                        c1: [a[0], a[1]],
                        c2: [a[2], a[3]],
                        b: [a[4], a[5]],
                    });
                }
                x = a[4];
                y = a[5];
            }
            b'Q' => {
                if let Some(cur) = subs.last_mut() {
                    cur.segs.push(PathSeg::Cubic {
                        a: [x, y],
                        c1: [x + (2.0 / 3.0) * (a[0] - x), y + (2.0 / 3.0) * (a[1] - y)],
                        c2: [
                            a[2] + (2.0 / 3.0) * (a[0] - a[2]),
                            a[3] + (2.0 / 3.0) * (a[1] - a[3]),
                        ],
                        b: [a[2], a[3]],
                    });
                }
                x = a[2];
                y = a[3];
            }
            b'A' => {
                let seg = make_arc_seg([x, y], a);
                if let Some(cur) = subs.last_mut() {
                    cur.segs.push(seg);
                }
                x = a[5];
                y = a[6];
            }
            _ => {}
        }
    }
    subs.into_iter().filter(|u| !u.segs.is_empty()).collect()
}

/// Direct port of `kit.mjs::trimForBadge`.
pub(crate) fn trim_for_badge(
    d: &str,
    near: &dyn Fn([f64; 2]) -> bool,
    hook: f64,
    min_len: f64,
) -> Option<String> {
    let subs = segments_of_strict(d)?;
    let mut hit = false;
    #[derive(Clone, Copy)]
    struct PieceRun {
        sg: PathSeg,
        k: usize,
        u0: f64,
        u1: f64,
    }
    let mut pieces = Vec::<Vec<PieceRun>>::new();
    for sub in &subs {
        let from = pieces.len();
        let mut runs = Vec::<Vec<[f64; 2]>>::with_capacity(sub.segs.len());
        for sg in &sub.segs {
            let n = 64usize;
            let mut out = Vec::<[f64; 2]>::new();
            let mut start = if near(seg_at(sg, 0.0)) {
                None
            } else {
                Some(0.0)
            };
            for j in 1..=n {
                let mut u0 = (j - 1) as f64 / n as f64;
                let mut u1 = j as f64 / n as f64;
                let i0 = near(seg_at(sg, u0));
                let i1 = near(seg_at(sg, u1));
                if i0 == i1 {
                    continue;
                }
                hit = true;
                for _ in 0..30 {
                    let um = (u0 + u1) * 0.5;
                    if near(seg_at(sg, um)) == i0 {
                        u0 = um;
                    } else {
                        u1 = um;
                    }
                }
                let u = (u0 + u1) * 0.5;
                if i0 {
                    start = Some(u);
                } else if let Some(s0) = start.take() {
                    out.push([s0, u]);
                }
            }
            if let Some(s0) = start {
                out.push([s0, 1.0]);
            } else if out.is_empty() {
                hit = true;
            }
            runs.push(out);
        }

        for (k, sg) in sub.segs.iter().enumerate() {
            for &[u0, u1] in &runs[k] {
                let r = PieceRun { sg: *sg, k, u0, u1 };
                let append = pieces.last().is_some_and(|cur| {
                    pieces.len() > from
                        && cur.last().is_some_and(|last| {
                            last.u1 > 1.0 - 1e-9 && u0 < 1e-9 && last.k + 1 == k
                        })
                });
                if append {
                    pieces.last_mut().unwrap().push(r);
                } else {
                    pieces.push(vec![r]);
                }
            }
        }
        if sub.closed && pieces.len() > from + 1 {
            let stitch = {
                let first = &pieces[from];
                let last = pieces.last().unwrap();
                first[0].u0 < 1e-9
                    && first[0].k == 0
                    && last.last().unwrap().u1 > 1.0 - 1e-9
                    && last.last().unwrap().k + 1 == sub.segs.len()
            };
            if stitch {
                let first = pieces.remove(from);
                pieces.last_mut().unwrap().extend(first);
            }
        }
    }
    if !hit {
        return None;
    }
    let mut out = String::new();
    for mut p in pieces {
        if p[0].u0 > 1e-9
            && p.len() > 1
            && !matches!(p[0].sg, PathSeg::Line { .. })
            && seg_len(&p[0].sg, p[0].u0, p[0].u1) < hook
        {
            p.remove(0);
        }
        if let Some(e) = p.last().copied()
            && e.u1 < 1.0 - 1e-9
            && p.len() > 1
            && !matches!(e.sg, PathSeg::Line { .. })
            && seg_len(&e.sg, e.u0, e.u1) < hook
        {
            p.pop();
        }
        let total_len: f64 = p.iter().map(|r| seg_len(&r.sg, r.u0, r.u1)).sum();
        if total_len < min_len {
            continue;
        }
        let s0 = seg_at(&p[0].sg, p[0].u0);
        out.push('M');
        push_pt(&mut out, s0[0], s0[1]);
        for r in &p {
            out.push_str(&seg_piece(&r.sg, r.u0, r.u1));
        }
    }
    Some(out)
}

/// Direct port of `variants.mjs::lessDisc`.
pub(crate) fn less_disc(
    d: &str,
    cx: f64,
    cy: f64,
    r: f64,
    main_only: bool,
    styled: bool,
) -> String {
    let Some(subs) = segments_of_strict(d) else {
        return d.to_string();
    };
    let segs: Vec<PathSeg> = subs.iter().flat_map(|u| u.segs.iter().copied()).collect();
    if segs.is_empty() {
        return d.to_string();
    }
    #[derive(Clone, Copy)]
    struct Hit {
        k: usize,
        u: f64,
        out: bool,
    }
    let f = |p: [f64; 2]| (p[0] - cx).hypot(p[1] - cy) - r;
    let mut hits = Vec::<Hit>::new();
    for (k, s) in segs.iter().enumerate() {
        let n = 48usize;
        for j in 1..=n {
            let mut u0 = (j - 1) as f64 / n as f64;
            let mut u1 = j as f64 / n as f64;
            let f0 = f(seg_at(s, u0));
            let f1 = f(seg_at(s, u1));
            if (f0 > 0.0) == (f1 > 0.0) {
                continue;
            }
            for _ in 0..40 {
                let um = (u0 + u1) * 0.5;
                if (f(seg_at(s, um)) > 0.0) == (f0 > 0.0) {
                    u0 = um;
                } else {
                    u1 = um;
                }
            }
            hits.push(Hit {
                k,
                u: (u0 + u1) * 0.5,
                out: f0 <= 0.0,
            });
        }
    }
    let run = |e: Hit, i: Hit| -> String {
        let p0 = seg_at(&segs[e.k], e.u);
        let mut path = String::from("M");
        push_pt(&mut path, p0[0], p0[1]);
        if e.k == i.k && i.u > e.u {
            path.push_str(&seg_piece(&segs[e.k], e.u, i.u));
            return path;
        }
        path.push_str(&seg_piece(&segs[e.k], e.u, 1.0));
        let mut k = (e.k + 1) % segs.len();
        while k != i.k {
            path.push_str(&seg_piece(&segs[k], 0.0, 1.0));
            k = (k + 1) % segs.len();
        }
        path.push_str(&seg_piece(&segs[i.k], 0.0, i.u));
        path
    };

    let m_count = d.as_bytes().iter().filter(|&&b| b == b'M').count();
    if styled
        && hits.len() > 2
        && hits.len() % 2 == 0
        && (0..hits.len()).all(|j| hits[j].out != hits[(j + 1) % hits.len()].out)
        && m_count == 1
    {
        let ring: Vec<[f64; 2]> = segs
            .iter()
            .flat_map(|s| (0..24).map(move |j| seg_at(s, j as f64 / 24.0)))
            .collect();
        let turn: f64 = (0..ring.len())
            .map(|j| {
                let p = ring[j];
                let q = ring[(j + 1) % ring.len()];
                p[0] * q[1] - q[0] * p[1]
            })
            .sum();
        let sweep = if turn > 0.0 { 0 } else { 1 };
        let slen = segs.len() as f64;
        let along = |e: Hit, i: Hit| (i.k as f64 + i.u - e.k as f64 - e.u).rem_euclid(slen);
        let mut pairs: Vec<(Hit, Hit)> = (0..hits.len())
            .filter_map(|j| {
                if hits[j].out {
                    Some((hits[j], hits[(j + 1) % hits.len()]))
                } else {
                    None
                }
            })
            .collect();
        pairs.sort_by(|a, b| {
            along(b.0, b.1)
                .partial_cmp(&along(a.0, a.1))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let take_n = if main_only { 1 } else { pairs.len() };
        let mut out = String::new();
        for (e, i) in pairs.into_iter().take(take_n) {
            let pe = seg_at(&segs[e.k], e.u);
            let pi = seg_at(&segs[i.k], i.u);
            let ai = (pi[1] - cy).atan2(pi[0] - cx);
            let ae = (pe[1] - cy).atan2(pe[0] - cx);
            let span = (if sweep != 0 { ae - ai } else { ai - ae }).rem_euclid(TAU);
            out.push_str(&run(e, i));
            out.push('A');
            push_num(&mut out, r);
            out.push(' ');
            push_num(&mut out, r);
            out.push_str(if span > PI { " 0 1 " } else { " 0 0 " });
            out.push(if sweep != 0 { '1' } else { '0' });
            out.push(' ');
            push_pt(&mut out, pe[0], pe[1]);
            out.push('Z');
        }
        return out;
    }

    if hits.len() != 2 || hits[0].out == hits[1].out {
        return d.to_string();
    }
    let e = *hits.iter().find(|q| q.out).unwrap();
    let i = *hits.iter().find(|q| !q.out).unwrap();
    let pe = seg_at(&segs[e.k], e.u);
    let pi = seg_at(&segs[i.k], i.u);
    let mut path = run(e, i);
    let poly: Vec<[f64; 2]> = segs
        .iter()
        .flat_map(|s| (0..24).map(move |j| seg_at(s, j as f64 / 24.0)))
        .collect();
    let is_inside = |[px, py]: [f64; 2]| {
        let mut w = false;
        let mut m = poly.len() - 1;
        for k in 0..poly.len() {
            let [ax, ay] = poly[k];
            let [bx, by] = poly[m];
            if (ay > py) != (by > py) && px < ax + ((py - ay) * (bx - ax)) / (by - ay) {
                w = !w;
            }
            m = k;
        }
        w
    };
    let ai = (pi[1] - cy).atan2(pi[0] - cx);
    let ae = (pe[1] - cy).atan2(pe[0] - cx);
    let span1 = (ae - ai).rem_euclid(TAU);
    let mid1 = ai + span1 * 0.5;
    let sweep = if is_inside([cx + r * mid1.cos(), cy + r * mid1.sin()]) {
        1
    } else {
        0
    };
    let span = if sweep != 0 { span1 } else { TAU - span1 };
    path.push('A');
    push_num(&mut path, r);
    path.push(' ');
    push_num(&mut path, r);
    path.push_str(if span > PI { " 0 1 " } else { " 0 0 " });
    path.push(if sweep != 0 { '1' } else { '0' });
    path.push(' ');
    push_pt(&mut path, pe[0], pe[1]);
    path.push('Z');
    path
}

pub(crate) fn sample_of(d: &str) -> Vec<[f64; 2]> {
    let mut pts = Vec::new();
    if let Some(subs) = segments_of_strict(d) {
        for sub in subs {
            for sg in sub.segs {
                for j in 0..=24 {
                    pts.push(seg_at(&sg, j as f64 / 24.0));
                }
            }
        }
    }
    pts
}

pub(crate) fn matrix_of(tf: &str) -> [f64; 6] {
    let mut m = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let mul = |p: [f64; 6], q: [f64; 6]| -> [f64; 6] {
        [
            p[0] * q[0] + p[2] * q[1],
            p[1] * q[0] + p[3] * q[1],
            p[0] * q[2] + p[2] * q[3],
            p[1] * q[2] + p[3] * q[3],
            p[0] * q[4] + p[2] * q[5] + p[4],
            p[1] * q[4] + p[3] * q[5] + p[5],
        ]
    };
    let mut rest = tf;
    while let Some(open) = rest.find('(') {
        let name = rest[..open]
            .trim()
            .rsplit_once(|c: char| c.is_whitespace() || c == ')')
            .map_or(rest[..open].trim(), |(_, r)| r);
        let after = &rest[open + 1..];
        let Some(close) = after.find(')') else {
            break;
        };
        let args: Vec<f64> = after[..close]
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f64>().ok())
            .collect();
        match name {
            "translate" if !args.is_empty() => {
                m = mul(
                    m,
                    [
                        1.0,
                        0.0,
                        0.0,
                        1.0,
                        args[0],
                        args.get(1).copied().unwrap_or(0.0),
                    ],
                );
            }
            "scale" if !args.is_empty() => {
                let sx = args[0];
                let sy = args.get(1).copied().unwrap_or(sx);
                m = mul(m, [sx, 0.0, 0.0, sy, 0.0, 0.0]);
            }
            "matrix" if args.len() >= 6 => {
                m = mul(m, [args[0], args[1], args[2], args[3], args[4], args[5]]);
            }
            "rotate" if !args.is_empty() => {
                let t = (args[0] * PI) / 180.0;
                let (sn, cs) = t.sin_cos();
                let x = args.get(1).copied().unwrap_or(0.0);
                let y = args.get(2).copied().unwrap_or(0.0);
                m = mul(
                    m,
                    [cs, sn, -sn, cs, x - cs * x + sn * y, y - sn * x - cs * y],
                );
            }
            _ => {}
        }
        rest = &after[close + 1..];
    }
    m
}

pub(crate) fn placed(tf: Option<&str>, pts: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let Some(tf_str) = tf.filter(|s| !s.is_empty()) else {
        return pts.to_vec();
    };
    let m = matrix_of(tf_str);
    pts.iter()
        .map(|&[x, y]| [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]])
        .collect()
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct LevelEnd {
    pub at: [f64; 2],
    pub u: [f64; 2],
    pub a: usize,
    pub line: f64,
    pub c: f64,
    pub w: f64,
}

impl LevelEnd {
    pub fn corners(&self) -> [[f64; 2]; 2] {
        [-1.0, 1.0].map(|k| {
            if self.a != 0 {
                [self.c + k * self.w, self.line]
            } else {
                [self.line, self.c + k * self.w]
            }
        })
    }
}

pub(crate) fn level_ends_of_layer(l: &RawLayer, s: f64, more: f64) -> Vec<[Option<LevelEnd>; 2]> {
    if !l.level || l.k != "line" || l.cap_butt {
        return Vec::new();
    }
    let sc = l.sc.unwrap_or(1.0);
    let mut out = Vec::new();
    crate::svg_path::for_each_subpath_abs(&l.d, true, |sub| {
        out.push(level_ends_sub(
            &sub.abs,
            sub.start_dec.as_ref().map(|(x, y)| (x, y)),
            s,
            more,
            sc,
        ));
        true
    });
    out
}

pub(crate) fn level_ends_sub(
    sub: &str,
    start_dec: Option<(&crate::svg_path::DecVal, &crate::svg_path::DecVal)>,
    s: f64,
    more: f64,
    sc: f64,
) -> [Option<LevelEnd>; 2] {
    let cmds: Vec<u8> = sub.bytes().filter(|b| b.is_ascii_uppercase()).collect();
    let flat = flatten(sub);
    let Some(p) = flat.first() else {
        return [None, None];
    };
    if ends_with_z(sub) || p.len() <= 1 || cmds.len() < 2 {
        return [None, None];
    }
    let Some(away) = away_from_with_start_dec(sub, start_dec) else {
        return [None, None];
    };
    [0usize, 1usize].map(|e| {
        let u = away[e];
        let cmd_ch = if e != 0 { *cmds.last()? } else { cmds[1] };
        if !matches!(cmd_ch, b'L' | b'H' | b'V') {
            return None;
        }
        let a = usize::from(u[1].abs() >= u[0].abs());
        let k = u[a].abs();
        let at = if e != 0 { *p.last()? } else { p[0] };
        let r = (s * 0.5 + more) / sc;
        if u[1 - a].abs() < 0.02 || u[1 - a].abs() > 0.68 || k < 1e-9 {
            return None;
        }
        Some(LevelEnd {
            at,
            u,
            a,
            line: at[a] + u[a].signum() * r,
            c: at[1 - a] + (u[1 - a] * r) / k,
            w: r / k,
        })
    })
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TrimCorner {
    pub a: usize,
    pub side: f64,
    pub line: f64,
    pub b: f64,
    pub t: f64,
    pub r: f64,
    pub slope: f64,
}

impl TrimCorner {
    pub fn past_cut(&self) -> f64 {
        self.r * ((1.0 + (1.0 + self.slope * self.slope).sqrt()) / self.slope - 1.0)
    }

    pub fn trimmed_pts(&self) -> [[f64; 2]; 2] {
        [0.0, self.past_cut() * self.slope].map(|v| {
            let b = self.b - self.t * (self.r - v);
            if self.a != 0 {
                [b, self.line]
            } else {
                [self.line, b]
            }
        })
    }
}

pub(crate) fn trim_corners_of_layer(
    l: &RawLayer,
    s: f64,
    more: f64,
    style: Option<&ActiveStyle>,
) -> Vec<TrimCorner> {
    if !l.trim || l.k != "line" || !style.is_some_and(|st| st.join_miter) {
        return Vec::new();
    }
    let r = (s * 0.5 + more) / l.sc.unwrap_or(1.0);
    let mut out = Vec::new();
    crate::svg_path::for_each_subpath_abs(&l.d, false, |sub| {
        if !ends_with_z(&sub.abs) {
            out.extend(trim_corners_sub(&sub.abs, r));
        }
        true
    });
    out
}

fn trim_corners_sub(sub: &str, r: f64) -> Vec<TrimCorner> {
    let flat = flatten(sub);
    let Some(raw_pts) = flat.first() else {
        return Vec::new();
    };
    let mut p_filt = Vec::<[f64; 2]>::with_capacity(raw_pts.len());
    for (i, &pt) in raw_pts.iter().enumerate() {
        if i == 0 || (pt[0] - raw_pts[i - 1][0]).hypot(pt[1] - raw_pts[i - 1][1]) > 0.2 {
            p_filt.push(pt);
        }
    }
    if p_filt.len() < 3 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in 0..(p_filt.len() - 2) {
        let p = p_filt[i + 1];
        let dir = [p_filt[i], p_filt[i + 2]].map(|q| {
            let k = (q[0] - p[0]).hypot(q[1] - p[1]).max(1e-12);
            [(q[0] - p[0]) / k, (q[1] - p[1]) / k]
        });
        let Some(flat_one) = dir.iter().position(|u| u[0].abs().min(u[1].abs()) < 0.02) else {
            continue;
        };
        let u = dir[flat_one];
        let v = dir[1 - flat_one];
        let a = usize::from(u[0].abs() <= 0.5);
        if u[0] * v[0] + u[1] * v[1] < 0.17 || v[1 - a].abs() < 0.02 || v[a].abs() < 1e-9 {
            continue;
        }
        let side = -u[a].signum();
        out.push(TrimCorner {
            a,
            side,
            line: p[a] + side * r,
            b: p[1 - a],
            t: v[1 - a].signum(),
            r,
            slope: (v[1 - a] / v[a]).abs(),
        });
    }
    out
}

/// Direct port of `kit.mjs::inkBoxOf`.
pub(crate) fn ink_box_of(
    layers: &[RawLayer],
    s: f64,
    style: Option<&ActiveStyle>,
    mut tips: Option<&mut Vec<[f64; 2]>>,
) -> [f64; 4] {
    let h = s * 0.5;
    let miter = style.is_some_and(|st| st.join_miter);
    let mut bbox = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    let mut add = |x: f64, y: f64, r: f64| {
        bbox[0] = bbox[0].min(x - r);
        bbox[1] = bbox[1].min(y - r);
        bbox[2] = bbox[2].max(x + r);
        bbox[3] = bbox[3].max(y + r);
    };
    let unit = |p: [f64; 2], q: [f64; 2]| -> [f64; 2] {
        let dx = q[0] - p[0];
        let dy = q[1] - p[1];
        let k = (dx * dx + dy * dy).sqrt().max(1e-12);
        [dx / k, dy / k]
    };

    for l in layers {
        if l.ghost || l.d.is_empty() {
            continue;
        }
        let track_dec = l.level
            && style.is_some_and(|st| st.cap_flat)
            && l.tf.is_none()
            && l.k == "line"
            && !l.cap_butt;
        crate::svg_path::for_each_subpath_abs(&l.d, track_dec, |sub_slice| {
            let sub = sub_slice.abs.as_ref();
            let sub_start_dec = sub_slice.start_dec.as_ref().map(|(x, y)| (x, y));
            let flat = flatten(sub);
            let raw_pts = flat.first().map(Vec::as_slice).unwrap_or(&[]);
            let placed_pts = placed(l.tf.as_deref(), raw_pts);
            let mut pts = Vec::<[f64; 2]>::with_capacity(placed_pts.len());
            for &p in &placed_pts {
                if pts.last().is_none_or(|prev| {
                    let dx = p[0] - prev[0];
                    let dy = p[1] - prev[1];
                    dx * dx + dy * dy > 1e-8
                }) {
                    pts.push(p);
                }
            }
            let closed = ends_with_z(sub);
            if closed && pts.len() > 1 {
                let last = *pts.last().unwrap();
                let dx = pts[0][0] - last[0];
                let dy = pts[0][1] - last[1];
                if dx * dx + dy * dy < 1e-8 {
                    pts.pop();
                }
            }

            let trimmed = if l.trim && l.tf.is_none() && miter {
                trim_corners_sub(sub, h / l.sc.unwrap_or(1.0))
            } else {
                Vec::new()
            };
            let is_off = |[x, y]: [f64; 2]| {
                trimmed.iter().any(|q| {
                    let [a, b] = if q.a != 0 { [y, x] } else { [x, y] };
                    (a - q.line + q.side * q.r).abs() < 0.1 && (b - q.b).abs() < 0.1
                })
            };
            for tc in &trimmed {
                for t in tc.trimmed_pts() {
                    add(t[0], t[1], 0.0);
                    if let Some(tp) = tips.as_deref_mut() {
                        tp.push(t);
                    }
                }
            }

            if track_dec {
                for q in level_ends_sub(sub, sub_start_dec, s, 0.0, l.sc.unwrap_or(1.0))
                    .into_iter()
                    .flatten()
                {
                    let joined = layers.iter().any(|o| {
                        if o.ghost || o.k != "line" {
                            return false;
                        }
                        let mut found = false;
                        crate::svg_path::for_each_subpath_abs(&o.d, false, |d_other| {
                            if d_other.abs.as_ref() != sub
                                && distance(q.at, &flatten(&d_other.abs)) <= h + 1e-3
                            {
                                found = true;
                                return false;
                            }
                            true
                        });
                        found
                    });
                    if !joined {
                        for t in q.corners() {
                            add(t[0], t[1], 0.0);
                            if let Some(tp) = tips.as_deref_mut() {
                                tp.push(t);
                            }
                        }
                    }
                }
            }

            if l.k == "solid" || !miter || pts.len() < 3 {
                let rad = if l.k == "solid" { 0.0 } else { h };
                for &[x, y] in &pts {
                    add(x, y, rad);
                }
                return true;
            }

            let st = style.unwrap();
            let point_deg = st.corner.map(|c| c.point).unwrap_or(0.0);
            let miter_lim = st.miter_limit;
            let n = pts.len();
            let far = |i: usize, step: isize| -> Option<[f64; 2]> {
                let pi = pts[i];
                for k in 1..n {
                    let j = i as isize + step * (k as isize);
                    if !closed && (j < 0 || j >= n as isize) {
                        return None;
                    }
                    let idx = j.rem_euclid(n as isize) as usize;
                    let q = pts[idx];
                    let dx = q[0] - pi[0];
                    let dy = q[1] - pi[1];
                    if dx * dx + dy * dy > 0.01 {
                        return Some(q);
                    }
                }
                None
            };

            for (i, &p) in pts.iter().enumerate() {
                if !trimmed.is_empty() && is_off(p) {
                    continue;
                }
                let (Some(pa), Some(pb)) = (far(i, -1), far(i, 1)) else {
                    add(p[0], p[1], h);
                    continue;
                };
                let u = unit(p, pa);
                let v = unit(p, pb);
                let half = (u[0] * v[0] + u[1] * v[1]).clamp(-1.0, 1.0).acos() * 0.5;
                let bx = u[0] + v[0];
                let by = u[1] + v[1];
                let bl = (bx * bx + by * by).sqrt();

                let near_pt = |j: isize| {
                    let q = pts[j.rem_euclid(n as isize) as usize];
                    let dx = q[0] - p[0];
                    let dy = q[1] - p[1];
                    dx * dx + dy * dy < 0.0025
                };
                let through = |j: isize| {
                    let p0 = pts[(j - 1).rem_euclid(n as isize) as usize];
                    let q0 = pts[j.rem_euclid(n as isize) as usize];
                    let r0 = pts[(j + 1).rem_euclid(n as isize) as usize];
                    let a = unit(q0, p0);
                    let b = unit(q0, r0);
                    a[0] * b[0] + a[1] * b[1] < -0.99
                        && (a[0] * (u[0] + v[0]) + a[1] * (u[1] + v[1])).abs() < 0.3 * bl
                };
                let is_cut = || {
                    if half > 1.0 {
                        return false;
                    }
                    for step in [1isize, -1isize] {
                        let mut j = i as isize;
                        while near_pt(j) && (j - i as isize).unsigned_abs() < n {
                            if through(j) {
                                return true;
                            }
                            j += step;
                        }
                    }
                    false
                };

                if bl > 1e-6
                    && point_deg > 0.0
                    && (2.0 * half < (point_deg * PI) / 180.0 || is_cut())
                {
                    let o = [-(u[0] + v[0]) / bl, -(u[1] + v[1]) / bl];
                    let w = h * (1.0 / half.sin() - 1.0) * half.tan();
                    for sg in [1.0, -1.0] {
                        add(
                            p[0] + o[0] * h - o[1] * w * sg,
                            p[1] + o[1] * h + o[0] * w * sg,
                            0.0,
                        );
                    }
                } else if bl > 1e-6 && half.sin() >= 1.0 / miter_lim && half.sin() < 0.999 {
                    let reach = h / half.sin();
                    let tip = [
                        p[0] - ((u[0] + v[0]) / bl) * reach,
                        p[1] - ((u[1] + v[1]) / bl) * reach,
                    ];
                    add(tip[0], tip[1], 0.0);
                    if let Some(tp) = tips.as_deref_mut() {
                        tp.push(tip);
                    }
                }
                for w in [u, v] {
                    add(p[0] - w[1] * h, p[1] + w[0] * h, 0.0);
                    add(p[0] + w[1] * h, p[1] - w[0] * h, 0.0);
                }
            }
            true
        });
    }
    bbox
}

fn fmt_num6(v: f64) -> String {
    let clean = if v.abs() < 1e-9 { 0.0 } else { v };
    let mut s = format!("{clean:.6}");
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    s
}

/// Direct port of `kit.mjs::scalePath` (preserves 6-decimal half-circle arc radii).
pub(crate) fn scale_path_exact(d: &str, k: f64, dx: f64, dy: f64) -> String {
    scale_path_exact_with_precision(d, k, dx, dy, false)
}

pub(crate) fn scale_path_exact_with_precision(
    d: &str,
    k: f64,
    dx: f64,
    dy: f64,
    force_exact: bool,
) -> String {
    if d.is_empty() {
        return String::new();
    }
    let sx = |v: f64| {
        if force_exact {
            v * k + dx
        } else {
            round3(v * k + dx)
        }
    };
    let sy = |v: f64| {
        if force_exact {
            v * k + dy
        } else {
            round3(v * k + dy)
        }
    };
    let emit = |out: &mut String, v: f64| {
        if force_exact {
            push_exact_num(out, v);
        } else {
            push_num(out, v);
        }
    };
    let toks = lex_svg(d);
    let mut out = String::with_capacity(d.len() + 16);
    let mut at = [0.0_f64, 0.0_f64];
    let mut from = [0.0_f64, 0.0_f64];
    let mut i = 0usize;
    while i < toks.len() {
        let RawTok::Cmd(c) = toks[i] else {
            i += 1;
            continue;
        };
        i += 1;
        let mut vals = Vec::<f64>::new();
        while i < toks.len() {
            if let RawTok::Num(s) = toks[i] {
                vals.push(s.parse::<f64>().unwrap_or(0.0));
                i += 1;
            } else {
                break;
            }
        }
        let was = at;
        if c == b'Z' || c == b'z' {
            at = from;
            out.push('Z');
            continue;
        }
        if c == b'H' {
            if let Some(&last) = vals.last() {
                at = [last, at[1]];
            }
            out.push('H');
            for (j, &v) in vals.iter().enumerate() {
                if j > 0 {
                    out.push(' ');
                }
                emit(&mut out, sx(v));
            }
            continue;
        }
        if c == b'V' {
            if let Some(&last) = vals.last() {
                at = [at[0], last];
            }
            out.push('V');
            for (j, &v) in vals.iter().enumerate() {
                if j > 0 {
                    out.push(' ');
                }
                emit(&mut out, sy(v));
            }
            continue;
        }
        if vals.len() > 1 {
            at = [vals[vals.len() - 2], vals[vals.len() - 1]];
        }
        if c == b'M' && vals.len() >= 2 {
            from = [vals[0], vals[1]];
        }
        if c == b'A' {
            out.push('A');
            let count = vals.len() / 7;
            for idx in 0..count {
                if idx > 0 {
                    out.push(' ');
                }
                let a = &vals[idx * 7..idx * 7 + 7];
                let p = if idx > 0 {
                    [vals[idx * 7 - 2], vals[idx * 7 - 1]]
                } else {
                    was
                };
                let x = sx(a[5]);
                let y = sy(a[6]);
                let mx = (p[0] - a[5]) * 0.5;
                let my = (p[1] - a[6]) * 0.5;
                let m = mx.hypot(my);
                let (r0_str, r1_str) =
                    if !force_exact && (a[0] - a[1]).abs() < 1e-9 && m > 0.95 * a[0] && m > 1e-9 {
                        let sign = if (a[3] != 0.0) == (a[4] != 0.0) {
                            -1.0
                        } else {
                            1.0
                        };
                        let f = ((a[0] * a[0]) / (m * m) - 1.0).max(0.0).sqrt() * sign;
                        let cx = ((p[0] + a[5]) * 0.5 + f * my) * k + dx;
                        let cy = ((p[1] + a[6]) * 0.5 - f * mx) * k + dy;
                        let x0 = sx(p[0]);
                        let y0 = sy(p[1]);
                        let far = (cx - (x0 + x) * 0.5).hypot(cy - (y0 + y) * 0.5);
                        let half = (x - x0).hypot(y - y0) * 0.5;
                        let r_exact = if far < 1e-6 {
                            (half * 1e6).floor() / 1e6
                        } else {
                            ((far.hypot(half)) * 1e6).round() / 1e6
                        };
                        let s6 = fmt_num6(r_exact);
                        (s6.clone(), s6)
                    } else if force_exact {
                        let mut s0 = String::new();
                        let mut s1 = String::new();
                        push_exact_num(&mut s0, a[0] * k);
                        push_exact_num(&mut s1, a[1] * k);
                        (s0, s1)
                    } else {
                        (fmt_num(round3(a[0] * k)), fmt_num(round3(a[1] * k)))
                    };
                out.push_str(&r0_str);
                out.push(' ');
                out.push_str(&r1_str);
                out.push(' ');
                emit(&mut out, a[2]);
                out.push(' ');
                emit(&mut out, a[3]);
                out.push(' ');
                emit(&mut out, a[4]);
                out.push(' ');
                emit(&mut out, x);
                out.push(' ');
                emit(&mut out, y);
            }
            continue;
        }
        out.push(c as char);
        for (j, &v) in vals.iter().enumerate() {
            if j > 0 {
                out.push(' ');
            }
            emit(&mut out, if j % 2 == 1 { sy(v) } else { sx(v) });
        }
    }
    out
}

/// Direct port of `kit.mjs::inkMiddle`.
pub(crate) fn ink_middle(layers: &[RawLayer]) -> Option<[f64; 2]> {
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    let mut w = 0.0_f64;
    for l in layers {
        if l.ghost || l.d.is_empty() {
            continue;
        }
        for raw_p in flatten(&l.d) {
            let p = placed(l.tf.as_deref(), &raw_p);
            for i in 1..p.len() {
                let len = (p[i][0] - p[i - 1][0]).hypot(p[i][1] - p[i - 1][1]);
                x += len * (p[i][0] + p[i - 1][0]) * 0.5;
                y += len * (p[i][1] + p[i - 1][1]) * 0.5;
                w += len;
            }
        }
    }
    if w > 0.0 { Some([x / w, y / w]) } else { None }
}

/// Direct port of `kit.mjs::heightsMeet` (triangle orthocenter).
pub(crate) fn heights_meet(l: &RawLayer) -> Option<[f64; 2]> {
    let p_all = flatten(&l.d);
    if p_all.len() != 1 || !ends_with_z(&l.d) {
        return None;
    }
    let placed_pts = placed(l.tf.as_deref(), &p_all[0]);
    let mut pts = Vec::<[f64; 2]>::with_capacity(placed_pts.len());
    for &p in &placed_pts {
        if pts
            .last()
            .is_none_or(|prev| (p[0] - prev[0]).hypot(p[1] - prev[1]) > 1e-6)
        {
            pts.push(p);
        }
    }
    #[derive(Clone, Copy)]
    struct Run {
        a: [f64; 2],
        b: [f64; 2],
    }
    let mut runs = Vec::<Run>::new();
    for i in 1..pts.len() {
        let a = pts[i - 1];
        let b = pts[i];
        if let Some(run) = runs.last_mut() {
            let u = [run.b[0] - run.a[0], run.b[1] - run.a[1]];
            let v = [b[0] - a[0], b[1] - a[1]];
            if (u[0] * v[1] - u[1] * v[0]).abs() < 0.01 * u[0].hypot(u[1]) * v[0].hypot(v[1])
                && u[0] * v[0] + u[1] * v[1] > 0.0
            {
                run.b = b;
                continue;
            }
        }
        runs.push(Run { a, b });
    }
    if runs.is_empty() {
        return None;
    }
    let rlen = |r: &Run| (r.b[0] - r.a[0]).hypot(r.b[1] - r.a[1]);
    let longest = runs.iter().map(rlen).fold(0.0_f64, f64::max);
    let mut sides: Vec<Run> = runs
        .into_iter()
        .filter(|r| rlen(r) > 0.25 * longest)
        .collect();
    if sides.len() == 4 {
        let u = sides[0];
        let v = sides[3];
        let du = [u.b[0] - u.a[0], u.b[1] - u.a[1]];
        let dv = [v.b[0] - v.a[0], v.b[1] - v.a[1]];
        if (du[0] * dv[1] - du[1] * dv[0]).abs() < 0.01 * du[0].hypot(du[1]) * dv[0].hypot(dv[1]) {
            sides = vec![Run { a: v.a, b: u.b }, sides[1], sides[2]];
        }
    }
    if sides.len() != 3 {
        return None;
    }
    let meet = |r: Run, q: Run| -> Option<[f64; 2]> {
        let d1 = [r.b[0] - r.a[0], r.b[1] - r.a[1]];
        let d2 = [q.b[0] - q.a[0], q.b[1] - q.a[1]];
        let den = d1[0] * d2[1] - d1[1] * d2[0];
        if den.abs() < 1e-9 {
            return None;
        }
        let f = ((q.a[0] - r.a[0]) * d2[1] - (q.a[1] - r.a[1]) * d2[0]) / den;
        Some([r.a[0] + d1[0] * f, r.a[1] + d1[1] * f])
    };
    let va = meet(sides[0], sides[1])?;
    let vb = meet(sides[1], sides[2])?;
    let vc = meet(sides[2], sides[0])?;
    let side = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    };
    let turn = side(va, vb, vc).signum();
    if turn == 0.0
        || pts.iter().any(|&p| {
            [(va, vb), (vb, vc), (vc, va)].iter().any(|&(p0, p1)| {
                side(p0, p1, p) * turn < -0.05 * (p1[0] - p0[0]).hypot(p1[1] - p0[1])
            })
        })
    {
        return None;
    }
    let cos_ang = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        let l1 = (q[0] - p[0]).hypot(q[1] - p[1]);
        let l2 = (r[0] - p[0]).hypot(r[1] - p[1]);
        if l1 * l2 < 1e-12 {
            return 0.0;
        }
        ((q[0] - p[0]) * (r[0] - p[0]) + (q[1] - p[1]) * (r[1] - p[1])) / (l1 * l2)
    };
    if [
        cos_ang(va, vb, vc),
        cos_ang(vb, vc, va),
        cos_ang(vc, va, vb),
    ]
    .iter()
    .any(|&c| c < 0.17)
    {
        return None;
    }
    let sq = |p: [f64; 2]| p[0] * p[0] + p[1] * p[1];
    let d = 2.0 * (va[0] * (vb[1] - vc[1]) + vb[0] * (vc[1] - va[1]) + vc[0] * (va[1] - vb[1]));
    if d.abs() < 1e-12 {
        return None;
    }
    let ox = (sq(va) * (vb[1] - vc[1]) + sq(vb) * (vc[1] - va[1]) + sq(vc) * (va[1] - vb[1])) / d;
    let oy = (sq(va) * (vc[0] - vb[0]) + sq(vb) * (va[0] - vc[0]) + sq(vc) * (vb[0] - va[0])) / d;
    Some([
        va[0] + vb[0] + vc[0] - 2.0 * ox,
        va[1] + vb[1] + vc[1] - 2.0 * oy,
    ])
}

/// Direct port of `kit.mjs::massOf`.
pub(crate) fn mass_of(l: &RawLayer, h: f64) -> Option<[f64; 2]> {
    let p_all = flatten(&l.d);
    if p_all.len() != 1 || !ends_with_z(&l.d) {
        return None;
    }
    let pts = placed(l.tf.as_deref(), &p_all[0]);
    if pts.is_empty() {
        return None;
    }
    let mut area = 0.0_f64;
    let mut ax = 0.0_f64;
    let mut ay = 0.0_f64;
    let mut len = 0.0_f64;
    let mut lx = 0.0_f64;
    let mut ly = 0.0_f64;
    for i in 0..pts.len() {
        let p = pts[i];
        let q = pts[(i + 1) % pts.len()];
        let c = p[0] * q[1] - q[0] * p[1];
        let d = (q[0] - p[0]).hypot(q[1] - p[1]);
        area += c * 0.5;
        ax += ((p[0] + q[0]) * c) / 6.0;
        ay += ((p[1] + q[1]) * c) / 6.0;
        len += d;
        lx += d * (p[0] + q[0]) * 0.5;
        ly += d * (p[1] + q[1]) * 0.5;
    }
    if area.abs() < 1e-6 || !(len > 0.0) {
        return None;
    }
    let band = if l.k == "solid" { 0.0 } else { len * h };
    let abs_a = area.abs();
    Some([
        ((ax / area) * abs_a + (lx / len) * band) / (abs_a + band),
        ((ay / area) * abs_a + (ly / len) * band) / (abs_a + band),
    ])
}
