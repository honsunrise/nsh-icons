//! Shared 2D vector geometry primitives (`ends.mjs`, `variants.mjs::lessDisc`,
//! and `kit.mjs` path measurement, bounding boxes, and transformations).

use std::f64::consts::{PI, TAU};

use crate::svg_path::{fmt_num, push_num};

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

pub(crate) fn split_subpaths(d: &str) -> Vec<&str> {
    let bytes = d.as_bytes();
    let mut out = Vec::new();
    let mut start = 0usize;
    for i in 1..bytes.len() {
        if bytes[i] == b'M' {
            let s = &d[start..i];
            if !s.trim().is_empty() {
                out.push(s);
            }
            start = i;
        }
    }
    if start < bytes.len() {
        let s = &d[start..];
        if !s.trim().is_empty() {
            out.push(s);
        }
    }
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
}

fn lex_svg(d: &str) -> Vec<RawTok<'_>> {
    let bytes = d.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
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
            while i < bytes.len() {
                match bytes[i] {
                    b'0'..=b'9' => i += 1,
                    b'.' if !has_dot => {
                        has_dot = true;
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
            if i > start && !(i == start + 1 && matches!(bytes[start], b'-' | b'+' | b'.')) {
                out.push(RawTok::Num(&d[start..i]));
                continue;
            }
        }
        i += 1;
    }
    out
}

fn cmd_arity(c: u8) -> usize {
    match c {
        b'M' | b'L' | b'T' => 2,
        b'H' | b'V' => 1,
        b'C' => 6,
        b'Q' | b'S' => 4,
        b'A' => 7,
        b'Z' => 0,
        _ => 0,
    }
}

/// Direct port of `ends.mjs::parse`: normalizes SVG path data into absolute `M L C Q A Z` commands.
pub(crate) fn parse_path(d: &str) -> Vec<SvgCmd> {
    let toks = lex_svg(d);
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    let mut x0 = 0.0_f64;
    let mut y0 = 0.0_f64;
    let mut c = 0u8;
    let mut ctl: Option<(u8, f64, f64)> = None;

    while i < toks.len() {
        if let RawTok::Cmd(ch) = toks[i] {
            c = ch;
            i += 1;
        }
        if c == 0 {
            break;
        }
        let upper = c.to_ascii_uppercase();
        let rel = c != upper;
        let arity = cmd_arity(upper);
        if i + arity > toks.len() {
            break;
        }
        let mut a = [0.0_f64; 7];
        for slot in a.iter_mut().take(arity) {
            *slot = match toks[i] {
                RawTok::Num(s) => s.parse::<f64>().unwrap_or(0.0),
                RawTok::Cmd(_) => 0.0,
            };
            i += 1;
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
                out.push(SvgCmd {
                    c: b'L',
                    a: [a[0], y, 0.0, 0.0, 0.0, 0.0, 0.0],
                    len: 2,
                });
                x = a[0];
                ctl = None;
            }
            b'V' => {
                out.push(SvgCmd {
                    c: b'L',
                    a: [x, a[0], 0.0, 0.0, 0.0, 0.0, 0.0],
                    len: 2,
                });
                y = a[0];
                ctl = None;
            }
            b'Z' => {
                out.push(SvgCmd {
                    c: b'Z',
                    a: [0.0; 7],
                    len: 0,
                });
                x = x0;
                y = y0;
                ctl = None;
                if i < toks.len() && matches!(toks[i], RawTok::Num(_)) {
                    c = b'L';
                }
            }
            b'S' | b'T' => {
                let kind = if upper == b'S' { b'C' } else { b'Q' };
                let (mx, my) = match ctl {
                    Some((ck, cx, cy)) if ck == kind => (2.0 * x - cx, 2.0 * y - cy),
                    _ => (x, y),
                };
                if upper == b'S' {
                    out.push(SvgCmd {
                        c: b'C',
                        a: [mx, my, a[0], a[1], a[2], a[3], 0.0],
                        len: 6,
                    });
                    ctl = Some((b'C', a[0], a[1]));
                    x = a[2];
                    y = a[3];
                } else {
                    out.push(SvgCmd {
                        c: b'Q',
                        a: [mx, my, a[0], a[1], 0.0, 0.0, 0.0],
                        len: 4,
                    });
                    ctl = Some((b'Q', mx, my));
                    x = a[0];
                    y = a[1];
                }
            }
            _ => {
                out.push(SvgCmd {
                    c: upper,
                    a,
                    len: arity as u8,
                });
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
    out
}

pub(crate) fn write_cmds(cmds: &[SvgCmd]) -> String {
    let mut out = String::with_capacity(cmds.len() * 16);
    for cmd in cmds {
        out.push(cmd.c as char);
        for (i, &v) in cmd.args().iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            push_num(&mut out, v);
        }
    }
    out
}

#[derive(Clone, Copy, Debug)]
struct EllipseFrame {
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
    let (rx, ry, turn, large, sweep, x2, y2) = (a[0], a[1], a[2], a[3], a[4], a[5], a[6]);
    if (rx - ry).abs() > 1e-6 && rx.abs() > 1e-9 && ry.abs() > 1e-9 {
        let f = (turn * PI) / 180.0;
        let (sin, cos) = f.sin_cos();
        let into = |x: f64, y: f64| [(x * cos + y * sin) / rx, (y * cos - x * sin) / ry];
        let p1 = into(x1, y1);
        let p2 = into(x2, y2);
        let mut inner = arc_centre(p1[0], p1[1], &[1.0, 1.0, 0.0, large, sweep, p2[0], p2[1]]);
        inner.ellipse = Some(EllipseFrame { rx, ry, cos, sin });
        return inner;
    }
    let mx = (x1 - x2) * 0.5;
    let my = (y1 - y2) * 0.5;
    let d2 = mx * mx + my * my;
    let mut r = rx.abs();
    if d2 > r * r {
        r = d2.sqrt();
    }
    let ratio = if d2 > 1e-15 {
        ((r * r) / d2 - 1.0).max(0.0).sqrt()
    } else {
        0.0
    };
    let sign = if (large != 0.0) == (sweep != 0.0) {
        -1.0
    } else {
        1.0
    };
    let f = ratio * sign;
    let cx = (x1 + x2) * 0.5 + f * my;
    let cy = (y1 + y2) * 0.5 - f * mx;
    let t1 = (y1 - cy).atan2(x1 - cx);
    let mut dt = (y2 - cy).atan2(x2 - cx) - t1;
    if sweep != 0.0 && dt < 0.0 {
        dt += TAU;
    }
    if sweep == 0.0 && dt > 0.0 {
        dt -= TAU;
    }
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
            x * el.rx * el.cos - y * el.ry * el.sin,
            x * el.rx * el.sin + y * el.ry * el.cos,
        ]
    } else {
        [x, y]
    }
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
                let e = arc_centre(x, y, a);
                for k in 1..=24 {
                    pts.push(arc_at(&e, e.t1 + e.dt * (k as f64 / 24.0)));
                }
                x = a[5];
                y = a[6];
            }
            _ => {}
        }
    }
    push_poly(&mut pts, &mut polys);
    polys
}

/// Direct port of `ends.mjs::awayFrom`.
pub(crate) fn away_from(d: &str) -> Option<[[f64; 2]; 2]> {
    struct Seg {
        cmd: SvgCmd,
        from: [f64; 2],
        to: [f64; 2],
    }
    let mut segs = Vec::<Seg>::new();
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    for cmd in parse_path(d) {
        if cmd.c == b'M' {
            x = cmd.a[0];
            y = cmd.a[1];
            continue;
        }
        if cmd.c == b'Z' {
            continue;
        }
        let to = cmd.end_xy();
        if (to[0] - x).hypot(to[1] - y) > 1e-4 {
            segs.push(Seg {
                cmd,
                from: [x, y],
                to,
            });
        }
        x = to[0];
        y = to[1];
    }
    if segs.is_empty() {
        return None;
    }
    let side = |s: &Seg, last: bool| -> Option<[f64; 2]> {
        let p = if last { s.to } else { s.from };
        let q = if s.cmd.c == b'A' {
            let e = arc_centre(s.from[0], s.from[1], s.cmd.args());
            arc_at(&e, e.t1 + e.dt * if last { 0.999 } else { 0.001 })
        } else {
            let a = s.cmd.args();
            let mut pts = Vec::with_capacity(1 + a.len() / 2);
            pts.push(s.from);
            for i in (0..a.len()).step_by(2) {
                pts.push([a[i], a[i + 1]]);
            }
            if last {
                pts.reverse();
            }
            pts.into_iter()
                .find(|q| (q[0] - p[0]).hypot(q[1] - p[1]) > 1e-3)?
        };
        let k = (p[0] - q[0]).hypot(p[1] - q[1]);
        if k > 1e-12 {
            Some([(p[0] - q[0]) / k, (p[1] - q[1]) / k])
        } else {
            None
        }
    };
    Some([side(&segs[0], false)?, side(segs.last()?, true)?])
}

const ACCEL_BLOCK: usize = 8;

#[derive(Clone, Debug)]
struct PolyBlock {
    pts: Vec<[f64; 2]>,
    boxes: Vec<[f64; 4]>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct AccelPolys {
    items: Vec<PolyBlock>,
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
        for p in polys {
            if p.is_empty() {
                continue;
            }
            for &[x, y] in p {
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
            });
        }
        Self { items, bounds }
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn distance(&self, [px, py]: [f64; 2]) -> f64 {
        let mut best = f64::INFINITY;
        let mut bx_best = f64::INFINITY;
        let mut by_best = 0.0_f64;
        for poly in &self.items {
            let m = poly.pts.len();
            for (b, bbox) in poly.boxes.iter().enumerate() {
                let ox = (bbox[0] - px).max(0.0).max(px - bbox[2]);
                let oy = (bbox[1] - py).max(0.0).max(py - bbox[3]);
                if ox * ox + oy * oy > best {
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
                    if d2 < best {
                        best = d2;
                        bx_best = ex;
                        by_best = ey;
                    }
                }
            }
        }
        bx_best.hypot(by_best)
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
    let mut bx_best = f64::INFINITY;
    let mut by_best = 0.0_f64;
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
                bx_best = ex;
                by_best = ey;
            }
        }
    }
    bx_best.hypot(by_best)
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

/// Direct port of `ends.mjs::fitEnds`.
pub(crate) fn fit_ends(
    d: &str,
    host_d: &str,
    host_is_solid: bool,
    s: f64,
    mode_in: bool,
) -> String {
    let h_polys = flatten(host_d);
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
    let mut cmds = parse_path(d);
    if cmds.len() < 2 || cmds[0].c != b'M' || cmds.iter().any(|m| m.c == b'Z') {
        return d.to_string();
    }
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
                    let mut t = step;
                    while t <= max_t + 1e-12 {
                        if mode_in && t > l - 0.5 {
                            break;
                        }
                        let q = [p0[0] + dir * ux * t, p0[1] + dir * uy * t];
                        if ok(q) {
                            cmds[0].a[0] = q[0];
                            cmds[0].a[1] = q[1];
                            break;
                        }
                        t += step;
                    }
                }
            } else if first.c == b'A' {
                let e = arc_centre(p0[0], p0[1], first.args());
                if e.r > 1e-9 {
                    let sgn = e.dt.signum();
                    let dir = if mode_in { 1.0 } else { -1.0 };
                    let mut t = step;
                    while t <= max_t + 1e-12 {
                        if mode_in && t > e.dt.abs() * e.r - 0.5 {
                            break;
                        }
                        let th = e.t1 + sgn * dir * (t / e.r);
                        let q = [e.cx + e.r * th.cos(), e.cy + e.r * th.sin()];
                        if ok(q) {
                            cmds[0].a[0] = q[0];
                            cmds[0].a[1] = q[1];
                            let nd = e.dt - sgn * dir * (t / e.r);
                            cmds[1].a[3] = if nd.abs() > PI { 1.0 } else { 0.0 };
                            break;
                        }
                        t += step;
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
                    let mut t = step;
                    while t <= max_t + 1e-12 {
                        if mode_in && t > l - 0.5 {
                            break;
                        }
                        let q = [p1[0] + dir * ux * t, p1[1] + dir * uy * t];
                        if ok(q) {
                            cmds[last_idx].a[0] = q[0];
                            cmds[last_idx].a[1] = q[1];
                            break;
                        }
                        t += step;
                    }
                }
            } else if last.c == b'A' {
                let e = arc_centre(from[0], from[1], last.args());
                if e.r > 1e-9 {
                    let sgn = e.dt.signum();
                    let dir = if mode_in { -1.0 } else { 1.0 };
                    let t2 = e.t1 + e.dt;
                    let mut t = step;
                    while t <= max_t + 1e-12 {
                        if mode_in && t > e.dt.abs() * e.r - 0.5 {
                            break;
                        }
                        let th = t2 + sgn * dir * (t / e.r);
                        let q = [e.cx + e.r * th.cos(), e.cy + e.r * th.sin()];
                        if ok(q) {
                            cmds[last_idx].a[5] = q[0];
                            cmds[last_idx].a[6] = q[1];
                            let nd = e.dt + sgn * dir * (t / e.r);
                            cmds[last_idx].a[3] = if nd.abs() > PI { 1.0 } else { 0.0 };
                            break;
                        }
                        t += step;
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
            [o[0] + rx * tc * cs - ry * ts * sn, o[1] + rx * tc * sn + ry * ts * cs]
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
    let (mut rx, mut ry, rot, large, sweep, bx, by) =
        (args[0].abs(), args[1].abs(), args[2], args[3], args[4], args[5], args[6]);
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
    let cyp = if rx > 1e-12 { (-co * ry * x1) / rx } else { 0.0 };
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
    if toks.iter().any(|t| matches!(t, RawTok::Cmd(c) if c.is_ascii_lowercase())) {
        return None;
    }
    let mut subs = Vec::<SubSegs>::new();
    let mut i = 0usize;
    let mut c = 0u8;
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    let mut x0 = 0.0_f64;
    let mut y0 = 0.0_f64;
    while i < toks.len() {
        if let RawTok::Cmd(ch) = toks[i] {
            c = ch;
            i += 1;
        }
        let next_num = |idx: &mut usize| -> f64 {
            if *idx < toks.len() {
                let v = match toks[*idx] {
                    RawTok::Num(s) => s.parse::<f64>().unwrap_or(0.0),
                    RawTok::Cmd(_) => 0.0,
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
                x = q[4];
                y = q[5];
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
            let mut start = if near(seg_at(sg, 0.0)) { None } else { Some(0.0) };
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
                let r = PieceRun {
                    sg: *sg,
                    k,
                    u0,
                    u1,
                };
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
        let name = rest[..open].trim().rsplit_once(|c: char| c.is_whitespace() || c == ')').map_or(rest[..open].trim(), |(_, r)| r);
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
                m = mul(m, [1.0, 0.0, 0.0, 1.0, args[0], args.get(1).copied().unwrap_or(0.0)]);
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
                    [
                        cs,
                        sn,
                        -sn,
                        cs,
                        x - cs * x + sn * y,
                        y - sn * x - cs * y,
                    ],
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
    split_subpaths(&l.d)
        .into_iter()
        .map(|sub| level_ends_sub(sub, s, more, sc))
        .collect()
}

pub(crate) fn level_ends_sub(sub: &str, s: f64, more: f64, sc: f64) -> [Option<LevelEnd>; 2] {
    let cmds: Vec<u8> = sub
        .bytes()
        .filter(|b| b.is_ascii_uppercase())
        .collect();
    let flat = flatten(sub);
    let Some(p) = flat.first() else {
        return [None, None];
    };
    if ends_with_z(sub) || p.len() <= 1 || cmds.len() < 2 {
        return [None, None];
    }
    let Some(away) = away_from(sub) else {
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
    split_subpaths(&l.d)
        .into_iter()
        .filter(|sub| !ends_with_z(sub))
        .flat_map(|sub| trim_corners_sub(sub, r))
        .collect()
}

fn trim_corners_sub(sub: &str, r: f64) -> Vec<TrimCorner> {
    let flat = flatten(sub);
    let Some(raw_pts) = flat.first() else {
        return Vec::new();
    };
    let mut p_filt = Vec::<[f64; 2]>::with_capacity(raw_pts.len());
    for &pt in raw_pts {
        if p_filt
            .last()
            .is_none_or(|prev| (pt[0] - prev[0]).hypot(pt[1] - prev[1]) > 0.2)
        {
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
        let Some(flat_one) = dir
            .iter()
            .position(|u| u[0].abs().min(u[1].abs()) < 0.02)
        else {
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
        let k = (q[0] - p[0]).hypot(q[1] - p[1]).max(1e-12);
        [(q[0] - p[0]) / k, (q[1] - p[1]) / k]
    };

    for l in layers {
        if l.ghost || l.d.is_empty() {
            continue;
        }
        for sub in split_subpaths(&l.d) {
            let flat = flatten(sub);
            let raw_pts = flat.first().map(Vec::as_slice).unwrap_or(&[]);
            let placed_pts = placed(l.tf.as_deref(), raw_pts);
            let mut pts = Vec::<[f64; 2]>::with_capacity(placed_pts.len());
            for &p in &placed_pts {
                if pts
                    .last()
                    .is_none_or(|prev| (p[0] - prev[0]).hypot(p[1] - prev[1]) > 1e-4)
                {
                    pts.push(p);
                }
            }
            let closed = ends_with_z(sub);
            if closed
                && pts.len() > 1
                && (pts[0][0] - pts.last().unwrap()[0])
                    .hypot(pts[0][1] - pts.last().unwrap()[1])
                    < 1e-4
            {
                pts.pop();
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

            if l.level && style.is_some_and(|st| st.cap_flat) && l.tf.is_none() && l.k == "line" && !l.cap_butt {
                for q in level_ends_sub(sub, s, 0.0, l.sc.unwrap_or(1.0)).into_iter().flatten() {
                    let joined = layers.iter().any(|o| {
                        !o.ghost
                            && o.k == "line"
                            && split_subpaths(&o.d).into_iter().any(|d_other| {
                                d_other != sub && distance(q.at, &flatten(d_other)) <= h + 1e-3
                            })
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
                continue;
            }

            let st = style.unwrap();
            let point_deg = st.corner.map(|c| c.point).unwrap_or(0.0);
            let miter_lim = st.miter_limit;
            let n = pts.len();
            let far = |i: usize, step: isize| -> Option<[f64; 2]> {
                for k in 1..n {
                    let j = i as isize + step * (k as isize);
                    if !closed && (j < 0 || j >= n as isize) {
                        return None;
                    }
                    let idx = j.rem_euclid(n as isize) as usize;
                    let q = pts[idx];
                    if (q[0] - pts[i][0]).hypot(q[1] - pts[i][1]) > 0.1 {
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
                let bl = (u[0] + v[0]).hypot(u[1] + v[1]);

                let near_pt = |j: isize| {
                    let q = pts[j.rem_euclid(n as isize) as usize];
                    (q[0] - p[0]).hypot(q[1] - p[1]) < 0.05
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
        }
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
    if d.is_empty() {
        return String::new();
    }
    let sx = |v: f64| round3(v * k + dx);
    let sy = |v: f64| round3(v * k + dy);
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
                push_num(&mut out, sx(v));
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
                push_num(&mut out, sy(v));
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
                let (r0_str, r1_str) = if (a[0] - a[1]).abs() < 1e-9 && m > 0.95 * a[0] && m > 1e-9
                {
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
                } else {
                    (fmt_num(round3(a[0] * k)), fmt_num(round3(a[1] * k)))
                };
                out.push_str(&r0_str);
                out.push(' ');
                out.push_str(&r1_str);
                out.push(' ');
                push_num(&mut out, a[2]);
                out.push(' ');
                push_num(&mut out, a[3]);
                out.push(' ');
                push_num(&mut out, a[4]);
                out.push(' ');
                push_num(&mut out, x);
                out.push(' ');
                push_num(&mut out, y);
            }
            continue;
        }
        out.push(c as char);
        for (j, &v) in vals.iter().enumerate() {
            if j > 0 {
                out.push(' ');
            }
            push_num(&mut out, if j % 2 == 1 { sy(v) } else { sx(v) });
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
    let mut sides: Vec<Run> = runs.into_iter().filter(|r| rlen(r) > 0.25 * longest).collect();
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
    if [cos_ang(va, vb, vc), cos_ang(vb, vc, va), cos_ang(vc, va, vb)]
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
    Some([va[0] + vb[0] + vc[0] - 2.0 * ox, va[1] + vb[1] + vc[1] - 2.0 * oy])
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
