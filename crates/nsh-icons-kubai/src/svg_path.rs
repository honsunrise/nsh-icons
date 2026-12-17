//! Compact SVG path geometry helpers shared by the Duotone and Line renderers:
//! coordinate scaling (`gx`/`gy` depth distortion), bounding-box centering
//! (`oBadge`), and arc-length estimation for portable `stroke-dasharray` without
//! depending on SVG2 `pathLength` support.

use std::fmt::Write as _;

/// Formats a floating-point SVG coordinate rounded to 3 decimal places without
/// trailing zeroes or `-0`.
pub(crate) fn push_num(out: &mut String, value: f64) {
    let rounded = (value * 1000.0).round() / 1000.0;
    let clean = if rounded == 0.0 { 0.0 } else { rounded };
    if (clean - clean.trunc()).abs() < 1e-9 {
        let _ = write!(out, "{}", clean as i64);
    } else {
        let mut buf = format!("{clean:.3}");
        while buf.ends_with('0') {
            buf.pop();
        }
        if buf.ends_with('.') {
            buf.pop();
        }
        out.push_str(&buf);
    }
}

pub(crate) fn fmt_num(value: f64) -> String {
    let mut out = String::new();
    push_num(&mut out, value);
    out
}

#[derive(Clone, Copy)]
enum Token<'a> {
    Cmd(u8),
    Num(&'a str),
}

fn tokenize(d: &str) -> Vec<Token<'_>> {
    let bytes = d.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_alphabetic() {
            tokens.push(Token::Cmd(b));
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
            if i > start {
                tokens.push(Token::Num(&d[start..i]));
                continue;
            }
        }
        i += 1;
    }
    tokens
}

fn arg_count(cmd: u8) -> usize {
    match cmd.to_ascii_lowercase() {
        b'm' | b'l' | b't' => 2,
        b'h' | b'v' => 1,
        b'c' => 6,
        b's' | b'q' => 4,
        b'a' => 7,
        b'z' => 0,
        _ => 0,
    }
}

/// Scales SVG path coordinates by `(kx, ky)` about `(ox, oy)` while preserving
/// stroke width (direct port of upstream `line-motion.js::scalePath`).
pub(crate) fn scale_path(d: &str, kx: f64, ky: f64, ox: f64, oy: f64) -> String {
    let tokens = tokenize(d);
    let mut out = String::with_capacity(d.len() + 16);
    let mut cmd = 0u8;
    let mut i = 0;

    let sx = |v: f64, rel: bool| if rel { v * kx } else { ox + (v - ox) * kx };
    let sy = |v: f64, rel: bool| if rel { v * ky } else { oy + (v - oy) * ky };

    while i < tokens.len() {
        if let Token::Cmd(c) = tokens[i] {
            cmd = c;
            i += 1;
            out.push(c as char);
            if arg_count(cmd) == 0 {
                continue;
            }
            if i >= tokens.len() || matches!(tokens[i], Token::Cmd(_)) {
                continue;
            }
        }
        let n = arg_count(cmd);
        if n == 0 || i + n > tokens.len() {
            break;
        }
        let mut args = [0.0_f64; 7];
        for slot in args.iter_mut().take(n) {
            *slot = match tokens[i] {
                Token::Num(s) => s.parse::<f64>().unwrap_or(0.0),
                Token::Cmd(_) => 0.0,
            };
            i += 1;
        }
        let lower = cmd.to_ascii_lowercase();
        let rel = cmd != cmd.to_ascii_uppercase();
        let last_is_alpha = out.as_bytes().last().is_some_and(u8::is_ascii_alphabetic);
        if !last_is_alpha {
            out.push(' ');
        }
        match lower {
            b'h' => push_num(&mut out, sx(args[0], rel)),
            b'v' => push_num(&mut out, sy(args[0], rel)),
            b'a' => {
                push_num(&mut out, (args[0] * kx).abs());
                out.push(' ');
                push_num(&mut out, (args[1] * ky).abs());
                out.push(' ');
                push_num(&mut out, args[2]);
                out.push(' ');
                push_num(&mut out, args[3]);
                out.push(' ');
                let sweep = if kx * ky < 0.0 { 1.0 - args[4] } else { args[4] };
                push_num(&mut out, sweep);
                out.push(' ');
                push_num(&mut out, sx(args[5], rel));
                out.push(' ');
                push_num(&mut out, sy(args[6], rel));
            }
            _ => {
                for (j, &val) in args.iter().take(n).enumerate() {
                    if j > 0 {
                        out.push(' ');
                    }
                    if j % 2 == 1 {
                        push_num(&mut out, sy(val, rel));
                    } else {
                        push_num(&mut out, sx(val, rel));
                    }
                }
            }
        }
    }
    out
}

/// Computes the midpoint of the control-point bounding box across one or more
/// SVG path strings (direct port of upstream `line-motion.js::pathCenter`).
pub(crate) fn path_center<'a>(paths: impl IntoIterator<Item = &'a str>) -> [f64; 2] {
    let mut x0 = f64::INFINITY;
    let mut y0 = f64::INFINITY;
    let mut x1 = f64::NEG_INFINITY;
    let mut y1 = f64::NEG_INFINITY;
    let mut add = |px: f64, py: f64| {
        if px < x0 {
            x0 = px;
        }
        if px > x1 {
            x1 = px;
        }
        if py < y0 {
            y0 = py;
        }
        if py > y1 {
            y1 = py;
        }
    };

    for d in paths {
        let tokens = tokenize(d);
        let mut cmd = 0u8;
        let mut i = 0;
        let mut x = 0.0;
        let mut y = 0.0;
        let mut sx = 0.0;
        let mut sy = 0.0;
        while i < tokens.len() {
            if let Token::Cmd(c) = tokens[i] {
                cmd = c;
                i += 1;
                if cmd.to_ascii_lowercase() == b'z' {
                    x = sx;
                    y = sy;
                    continue;
                }
                if i >= tokens.len() || matches!(tokens[i], Token::Cmd(_)) {
                    continue;
                }
            }
            let lower = cmd.to_ascii_lowercase();
            let rel = cmd != cmd.to_ascii_uppercase();
            let n = arg_count(cmd);
            if n == 0 || i + n > tokens.len() {
                break;
            }
            let mut args = [0.0_f64; 7];
            for slot in args.iter_mut().take(n) {
                *slot = match tokens[i] {
                    Token::Num(s) => s.parse::<f64>().unwrap_or(0.0),
                    Token::Cmd(_) => 0.0,
                };
                i += 1;
            }
            match lower {
                b'h' => {
                    x = if rel { x + args[0] } else { args[0] };
                    add(x, y);
                }
                b'v' => {
                    y = if rel { y + args[0] } else { args[0] };
                    add(x, y);
                }
                b'a' => {
                    x = if rel { x + args[5] } else { args[5] };
                    y = if rel { y + args[6] } else { args[6] };
                    add(x, y);
                }
                _ => {
                    for j in (0..n).step_by(2) {
                        let px = if rel { x + args[j] } else { args[j] };
                        let py = if rel { y + args[j + 1] } else { args[j + 1] };
                        add(px, py);
                        if j + 2 == n {
                            x = px;
                            y = py;
                        }
                    }
                    if lower == b'm' {
                        sx = x;
                        sy = y;
                        cmd = if rel { b'l' } else { b'L' };
                    }
                }
            }
        }
    }

    if x0 <= x1 && y0 <= y1 {
        let rx = (((x0 + x1) * 0.5) * 1000.0).round() / 1000.0;
        let ry = (((y0 + y1) * 0.5) * 1000.0).round() / 1000.0;
        [rx, ry]
    } else {
        [12.0, 12.0]
    }
}

/// Estimates the geometric total arc length of an SVG path so `stroke-dasharray`
/// works identically across browsers and `resvg` without SVG2 `pathLength`.
pub(crate) fn path_length(d: &str) -> f64 {
    let tokens = tokenize(d);
    let mut cmd = 0u8;
    let mut i = 0;
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    let mut sx = 0.0_f64;
    let mut sy = 0.0_f64;
    let mut last_c2 = None::<(f64, f64)>;
    let mut last_q1 = None::<(f64, f64)>;
    let mut total = 0.0_f64;

    while i < tokens.len() {
        if let Token::Cmd(c) = tokens[i] {
            cmd = c;
            i += 1;
            if cmd.to_ascii_lowercase() == b'z' {
                total += (sx - x).hypot(sy - y);
                x = sx;
                y = sy;
                last_c2 = None;
                last_q1 = None;
                continue;
            }
            if i >= tokens.len() || matches!(tokens[i], Token::Cmd(_)) {
                continue;
            }
        }
        let lower = cmd.to_ascii_lowercase();
        let rel = cmd != cmd.to_ascii_uppercase();
        let n = arg_count(cmd);
        if n == 0 || i + n > tokens.len() {
            break;
        }
        let mut a = [0.0_f64; 7];
        for slot in a.iter_mut().take(n) {
            *slot = match tokens[i] {
                Token::Num(s) => s.parse::<f64>().unwrap_or(0.0),
                Token::Cmd(_) => 0.0,
            };
            i += 1;
        }
        let px = |v: f64| if rel { x + v } else { v };
        let py = |v: f64| if rel { y + v } else { v };

        match lower {
            b'm' => {
                x = px(a[0]);
                y = py(a[1]);
                sx = x;
                sy = y;
                cmd = if rel { b'l' } else { b'L' };
                last_c2 = None;
                last_q1 = None;
            }
            b'l' => {
                let nx = px(a[0]);
                let ny = py(a[1]);
                total += (nx - x).hypot(ny - y);
                x = nx;
                y = ny;
                last_c2 = None;
                last_q1 = None;
            }
            b'h' => {
                let nx = px(a[0]);
                total += (nx - x).abs();
                x = nx;
                last_c2 = None;
                last_q1 = None;
            }
            b'v' => {
                let ny = py(a[0]);
                total += (ny - y).abs();
                y = ny;
                last_c2 = None;
                last_q1 = None;
            }
            b'c' => {
                let (x1, y1, x2, y2, nx, ny) =
                    (px(a[0]), py(a[1]), px(a[2]), py(a[3]), px(a[4]), py(a[5]));
                total += cubic_len(x, y, x1, y1, x2, y2, nx, ny);
                x = nx;
                y = ny;
                last_c2 = Some((x2, y2));
                last_q1 = None;
            }
            b's' => {
                let (x1, y1) = match last_c2 {
                    Some((cx, cy)) => (2.0 * x - cx, 2.0 * y - cy),
                    None => (x, y),
                };
                let (x2, y2, nx, ny) = (px(a[0]), py(a[1]), px(a[2]), py(a[3]));
                total += cubic_len(x, y, x1, y1, x2, y2, nx, ny);
                x = nx;
                y = ny;
                last_c2 = Some((x2, y2));
                last_q1 = None;
            }
            b'q' => {
                let (x1, y1, nx, ny) = (px(a[0]), py(a[1]), px(a[2]), py(a[3]));
                total += quad_len(x, y, x1, y1, nx, ny);
                x = nx;
                y = ny;
                last_q1 = Some((x1, y1));
                last_c2 = None;
            }
            b't' => {
                let (x1, y1) = match last_q1 {
                    Some((qx, qy)) => (2.0 * x - qx, 2.0 * y - qy),
                    None => (x, y),
                };
                let (nx, ny) = (px(a[0]), py(a[1]));
                total += quad_len(x, y, x1, y1, nx, ny);
                x = nx;
                y = ny;
                last_q1 = Some((x1, y1));
                last_c2 = None;
            }
            b'a' => {
                let (rx, ry, rot, large, sweep, nx, ny) = (
                    a[0].abs(),
                    a[1].abs(),
                    a[2],
                    a[3] != 0.0,
                    a[4] != 0.0,
                    px(a[5]),
                    py(a[6]),
                );
                total += arc_len(x, y, rx, ry, rot, large, sweep, nx, ny);
                x = nx;
                y = ny;
                last_c2 = None;
                last_q1 = None;
            }
            _ => {}
        }
    }
    total
}

fn cubic_len(x0: f64, y0: f64, x1: f64, y1: f64, x2: f64, y2: f64, x3: f64, y3: f64) -> f64 {
    const STEPS: usize = 12;
    let mut len = 0.0;
    let mut px = x0;
    let mut py = y0;
    for s in 1..=STEPS {
        let t = s as f64 / STEPS as f64;
        let u = 1.0 - t;
        let nx = u * u * u * x0 + 3.0 * u * u * t * x1 + 3.0 * u * t * t * x2 + t * t * t * x3;
        let ny = u * u * u * y0 + 3.0 * u * u * t * y1 + 3.0 * u * t * t * y2 + t * t * t * y3;
        len += (nx - px).hypot(ny - py);
        px = nx;
        py = ny;
    }
    len
}

fn quad_len(x0: f64, y0: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    const STEPS: usize = 10;
    let mut len = 0.0;
    let mut px = x0;
    let mut py = y0;
    for s in 1..=STEPS {
        let t = s as f64 / STEPS as f64;
        let u = 1.0 - t;
        let nx = u * u * x0 + 2.0 * u * t * x1 + t * t * x2;
        let ny = u * u * y0 + 2.0 * u * t * y1 + t * t * y2;
        len += (nx - px).hypot(ny - py);
        px = nx;
        py = ny;
    }
    len
}

#[allow(clippy::too_many_arguments)]
fn arc_len(
    x1: f64,
    y1: f64,
    mut rx: f64,
    mut ry: f64,
    phi_deg: f64,
    large_arc: bool,
    sweep: bool,
    x2: f64,
    y2: f64,
) -> f64 {
    if (x2 - x1).hypot(y2 - y1) < 1e-9 {
        return 0.0;
    }
    if rx < 1e-9 || ry < 1e-9 {
        return (x2 - x1).hypot(y2 - y1);
    }
    let phi = phi_deg.to_radians();
    let (sin_p, cos_p) = phi.sin_cos();
    let dx = (x1 - x2) * 0.5;
    let dy = (y1 - y2) * 0.5;
    let x1p = cos_p * dx + sin_p * dy;
    let y1p = -sin_p * dx + cos_p * dy;

    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }

    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let num = (rx2 * ry2 - rx2 * y1p * y1p - ry2 * x1p * x1p).max(0.0);
    let den = rx2 * y1p * y1p + ry2 * x1p * x1p;
    let factor = if den > 1e-12 { (num / den).sqrt() } else { 0.0 };
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let cxp = sign * factor * (rx * y1p / ry);
    let cyp = sign * factor * (-ry * x1p / rx);

    let angle = |ux: f64, uy: f64, vx: f64, vy: f64| -> f64 {
        let dot = ux * vx + uy * vy;
        let mag = (ux * ux + uy * uy).sqrt() * (vx * vx + vy * vy).sqrt();
        let cos_a = if mag > 1e-12 {
            (dot / mag).clamp(-1.0, 1.0)
        } else {
            1.0
        };
        let a = cos_a.acos();
        if ux * vy - uy * vx < 0.0 { -a } else { a }
    };

    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;
    let theta1 = angle(1.0, 0.0, ux, uy);
    let mut dtheta = angle(ux, uy, vx, vy);
    if !sweep && dtheta > 0.0 {
        dtheta -= std::f64::consts::TAU;
    } else if sweep && dtheta < 0.0 {
        dtheta += std::f64::consts::TAU;
    }

    let steps = ((dtheta.abs() / 0.25).ceil() as usize).clamp(4, 32);
    let mut len = 0.0;
    let mut px = rx * theta1.cos();
    let mut py = ry * theta1.sin();
    for s in 1..=steps {
        let t = theta1 + dtheta * (s as f64 / steps as f64);
        let nx = rx * t.cos();
        let ny = ry * t.sin();
        len += (nx - px).hypot(ny - py);
        px = nx;
        py = ny;
    }
    len
}
