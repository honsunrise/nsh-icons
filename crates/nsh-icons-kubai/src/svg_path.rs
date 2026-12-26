//! Compact SVG path geometry helpers shared by the Duotone and Line renderers:
//! coordinate scaling (`gx`/`gy` depth distortion), bounding-box centering
//! (`oBadge`), and arc-length estimation for portable `stroke-dasharray` without
//! depending on SVG2 `pathLength` support.

use std::borrow::Cow;
use std::fmt::Write as _;
use std::sync::Arc;

/// Maps non-finite coordinates (`±inf`, `NaN`) and negative zero (`-0.0`) to
/// `+0.0` so arc classification, consumer cursor tracking, and final SVG
/// serialization (`push_exact_num` / `push_num` emitting `"0"`) agree bit-for-bit.
#[inline]
pub(crate) fn sanitize_svg_coord(v: f64) -> f64 {
    if !v.is_finite() || v == 0.0 { 0.0 } else { v }
}

/// Formats a floating-point SVG coordinate rounded to 3 decimal places without
/// trailing zeroes or `-0`, preserving large magnitudes in scientific notation.
pub(crate) fn push_num(out: &mut String, value: f64) {
    if !value.is_finite() || value == 0.0 {
        out.push('0');
        return;
    }
    if value.abs() >= 1e15 {
        let _ = write!(out, "{value:e}");
        return;
    }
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

/// Formats a floating-point SVG number without 3-decimal truncation, using
/// scientific notation for very small or very large magnitudes.
pub(crate) fn push_exact_num(out: &mut String, v: f64) {
    if !v.is_finite() || v == 0.0 {
        out.push('0');
    } else if v.abs() < 1e-6 || v.abs() >= 1e15 {
        let _ = write!(out, "{v:e}");
    } else {
        let _ = write!(out, "{v}");
    }
}

/// Rounds `value` to the exact `f64` produced by `push_num(value).parse::<f64>()`
/// without allocating temporary strings for normal coordinates.
#[inline]
pub(crate) fn round_svg_num(value: f64) -> f64 {
    if !value.is_finite() || value == 0.0 {
        return 0.0;
    }
    let abs = value.abs();
    if abs >= 1e15 {
        return value;
    }
    if abs < 4e12 {
        let rounded = (value * 1000.0).round() / 1000.0;
        let clean = if rounded == 0.0 { 0.0 } else { rounded };
        return if (clean - clean.trunc()).abs() < 1e-9 {
            (clean as i64) as f64
        } else {
            clean
        };
    }
    let mut buf = String::with_capacity(24);
    push_num(&mut buf, value);
    buf.parse::<f64>().unwrap_or(0.0)
}

pub(crate) fn fmt_num(value: f64) -> String {
    let mut out = String::new();
    push_num(&mut out, value);
    out
}

/// Preserves finite `-0.0` while mapping non-finite coordinates (`±inf`, `NaN`)
/// to `+0.0` for verbatim-spliced path edits (`rewrite_path_arc_budget`).
#[inline]
fn sanitize_svg_coord_signed(v: f64) -> f64 {
    if !v.is_finite() { 0.0 } else { v }
}

/// Formats a floating-point SVG number without 3-decimal truncation while
/// preserving `-0` so emitted text and consumer `f64` cursor match bit-for-bit.
fn push_exact_signed_num(out: &mut String, v: f64) {
    if !v.is_finite() {
        out.push('0');
    } else if v == 0.0 {
        if v.is_sign_negative() {
            out.push_str("-0");
        } else {
            out.push('0');
        }
    } else {
        push_exact_num(out, v);
    }
}

#[derive(Clone, Copy)]
enum Token<'a> {
    Cmd(u8),
    Num(&'a str),
}

#[derive(Clone, Copy)]
struct SpannedToken<'a> {
    tok: Token<'a>,
    start: usize,
    end: usize,
}

fn next_spanned_token<'a>(d: &'a str, i: &mut usize) -> Option<SpannedToken<'a>> {
    let bytes = d.as_bytes();
    while *i < bytes.len() {
        let b = bytes[*i];
        if b.is_ascii_alphabetic() {
            let start = *i;
            *i += 1;
            return Some(SpannedToken {
                tok: Token::Cmd(b),
                start,
                end: *i,
            });
        }
        if b == b'-' || b == b'+' || b == b'.' || b.is_ascii_digit() {
            let start = *i;
            if b == b'-' || b == b'+' {
                *i += 1;
            }
            let mut has_dot = false;
            while *i < bytes.len() {
                match bytes[*i] {
                    b'0'..=b'9' => *i += 1,
                    b'.' if !has_dot => {
                        has_dot = true;
                        *i += 1;
                    }
                    b'e' | b'E' => {
                        *i += 1;
                        if *i < bytes.len() && (bytes[*i] == b'+' || bytes[*i] == b'-') {
                            *i += 1;
                        }
                        while *i < bytes.len() && bytes[*i].is_ascii_digit() {
                            *i += 1;
                        }
                        break;
                    }
                    _ => break,
                }
            }
            if *i > start {
                return Some(SpannedToken {
                    tok: Token::Num(&d[start..*i]),
                    start,
                    end: *i,
                });
            }
        }
        *i += 1;
    }
    None
}

fn tokenize_spanned(d: &str) -> Vec<SpannedToken<'_>> {
    let mut tokens = Vec::new();
    let mut i = 0;
    while let Some(st) = next_spanned_token(d, &mut i) {
        tokens.push(st);
    }
    tokens
}

/// Rewrites a subpath's leading `M`/`m` moveto so it continues smoothly after
/// a prepended `M <cap_x> <cap_y>` start-cap segment.
///
/// Emits `L <x0> <y0>` followed by the remaining commands verbatim, preserving
/// high-precision coordinates, packed arc flags, and relative semantics for any
/// implicit coordinate pairs following a lowercase `m` (by inserting `l`).
/// Returns `false` without mutating `out` if `sub` does not begin with a valid
/// `M`/`m` and at least one coordinate pair.
pub(crate) fn push_subpath_after_start_cap(out: &mut String, sub: &str) -> bool {
    let mut i = 0;
    let Some(SpannedToken {
        tok: Token::Cmd(c), ..
    }) = next_spanned_token(sub, &mut i)
    else {
        return false;
    };
    if !matches!(c, b'M' | b'm') {
        return false;
    }
    let Some(SpannedToken {
        tok: Token::Num(_),
        start: x_start,
        ..
    }) = next_spanned_token(sub, &mut i)
    else {
        return false;
    };
    let Some(SpannedToken {
        tok: Token::Num(_),
        end: y_end,
        ..
    }) = next_spanned_token(sub, &mut i)
    else {
        return false;
    };
    out.push('L');
    out.push_str(&sub[x_start..y_end]);
    if c == b'm'
        && let Some(SpannedToken {
            tok: Token::Num(_),
            start: next_start,
            ..
        }) = next_spanned_token(sub, &mut i)
    {
        out.push('l');
        out.push_str(&sub[next_start..]);
    } else {
        out.push_str(&sub[y_end..]);
    }
    true
}

/// Materializes an embedded relative `m dx dy ...` subpath as an absolute
/// `M <base_x+dx> <base_y+dy> [l] ...` subpath anchored at `base`, preserving
/// high-precision coordinates, packed arc flags, and implicit relative `l`.
pub(crate) fn materialize_rel_m_at(raw: &str, base: [f64; 2]) -> Option<String> {
    if !(base[0].is_finite() && base[1].is_finite()) {
        return None;
    }
    let mut i = 0;
    let SpannedToken {
        tok: Token::Cmd(b'm'),
        ..
    } = next_spanned_token(raw, &mut i)?
    else {
        return None;
    };
    let SpannedToken {
        tok: Token::Num(dx_s),
        ..
    } = next_spanned_token(raw, &mut i)?
    else {
        return None;
    };
    let SpannedToken {
        tok: Token::Num(dy_s),
        end: y_end,
        ..
    } = next_spanned_token(raw, &mut i)?
    else {
        return None;
    };
    let abs_x = base[0] + dx_s.parse::<f64>().ok()?;
    let abs_y = base[1] + dy_s.parse::<f64>().ok()?;
    if !(abs_x.is_finite() && abs_y.is_finite()) {
        return None;
    }
    let mut out = String::with_capacity(raw.len() + 24);
    out.push('M');
    push_exact_num(&mut out, abs_x);
    out.push(' ');
    push_exact_num(&mut out, abs_y);
    if let Some(SpannedToken {
        tok: Token::Num(_),
        start: next_start,
        ..
    }) = next_spanned_token(raw, &mut i)
    {
        out.push('l');
        out.push_str(&raw[next_start..]);
    } else if y_end < raw.len() {
        out.push_str(&raw[y_end..]);
    }
    Some(out)
}

/// Returns `true` when `d` contains a lowercase relative `m` after its leading
/// command (after trimming surrounding whitespace).
#[inline]
pub(crate) fn has_embedded_rel_m(d: &str) -> bool {
    let d = d.trim();
    d.len() > 1 && d.as_bytes()[1..].contains(&b'm')
}

/// Returns `true` when `d` contains a `Z`/`z` closepath command followed by a
/// drawing command (any SVG command other than `M`/`m`/`Z`/`z`), which
/// `svgtypes::SimplifyingPathParser` turns into an implicit `MoveTo` subpath.
pub(crate) fn has_interior_z(d: &str) -> bool {
    let mut after_z = false;
    for &b in d.as_bytes() {
        if matches!(b, b'Z' | b'z') {
            after_z = true;
        } else if after_z {
            if matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0c) {
                continue;
            }
            if matches!(b, b'M' | b'm') {
                after_z = false;
            } else if matches!(
                b,
                b'L' | b'l'
                    | b'H'
                    | b'h'
                    | b'V'
                    | b'v'
                    | b'C'
                    | b'c'
                    | b'S'
                    | b's'
                    | b'Q'
                    | b'q'
                    | b'T'
                    | b't'
                    | b'A'
                    | b'a'
            ) {
                return true;
            } else {
                after_z = false;
            }
        }
    }
    false
}

/// Per-subpath Flat endcap insertion plan applied directly during scaled path
/// emission (`scale_path_with_arcs_and_caps`) so embedded relative commands
/// and post-`Z` implicit subpaths retain exact base-10 history and scaled
/// relative displacements without lossy string rewriting.
#[derive(Clone, Copy, Default)]
pub(crate) struct SubpathCapPlan {
    pub(crate) start_cap: Option<[f64; 2]>,
    pub(crate) end_cap: Option<[f64; 2]>,
    pub(crate) dot_span: Option<([f64; 2], [f64; 2])>,
}

/// One SVG subpath separated at every `M`, embedded `m`, and post-`Z`/`z`
/// implicit `MoveTo` boundary, carrying both the verbatim slice (`raw`) and an
/// absolute-origin equivalent (`abs`) for nominal geometry analysis and static
/// cap rewriting.
pub(crate) struct SubpathSlice<'a> {
    pub(crate) raw: &'a str,
    pub(crate) abs: Cow<'a, str>,
    pub(crate) is_rel_m: bool,
    pub(crate) is_implicit_after_z: bool,
    pub(crate) start_dec: Option<(DecVal, DecVal)>,
}

/// Streams each SVG subpath separated at every `M`, embedded lowercase `m`,
/// and post-`Z`/`z` implicit `MoveTo` boundary into `visit` without retaining
/// all subpaths or decimal start snapshots simultaneously. When `track_dec` is
/// `false`, exact decimal cursor tracking is skipped completely. Returning
/// `false` from `visit` stops iteration early.
pub(crate) fn for_each_subpath_abs<'a>(
    d: &'a str,
    track_dec: bool,
    mut visit: impl FnMut(SubpathSlice<'a>) -> bool,
) {
    let d = d.trim();
    if d.is_empty() {
        return;
    }
    if !has_embedded_rel_m(d) && !has_interior_z(d) {
        let bytes = d.as_bytes();
        let mut start = 0usize;
        for i in 1..bytes.len() {
            if bytes[i] == b'M' {
                let s = &d[start..i];
                if !s.trim().is_empty()
                    && !visit(SubpathSlice {
                        raw: s,
                        abs: Cow::Borrowed(s),
                        is_rel_m: false,
                        is_implicit_after_z: false,
                        start_dec: None,
                    })
                {
                    return;
                }
                start = i;
            }
        }
        if start < bytes.len() {
            let s = &d[start..];
            if !s.trim().is_empty() {
                let _ = visit(SubpathSlice {
                    raw: s,
                    abs: Cow::Borrowed(s),
                    is_rel_m: false,
                    is_implicit_after_z: false,
                    start_dec: None,
                });
            }
        }
        return;
    }

    enum SubpathOrigin {
        ExplicitAbs,
        RelM {
            abs_x: f64,
            abs_y: f64,
            start_dec: Option<(DecVal, DecVal)>,
            y_end: usize,
            implicit_l_start: Option<usize>,
        },
        ImplicitAfterZ {
            abs_x: f64,
            abs_y: f64,
            start_dec: Option<(DecVal, DecVal)>,
        },
    }

    fn emit_sub<'a>(
        d: &'a str,
        visit: &mut impl FnMut(SubpathSlice<'a>) -> bool,
        start: usize,
        end: usize,
        origin: SubpathOrigin,
    ) -> bool {
        let raw_slice = &d[start..end];
        let trimmed_start = raw_slice
            .bytes()
            .position(|b| !b.is_ascii_whitespace())
            .map(|o| start + o);
        let Some(ts) = trimmed_start else {
            return true;
        };
        let raw = d[ts..end].trim_end();
        let trim_end = ts + raw.len();
        let slice = match origin {
            SubpathOrigin::RelM {
                abs_x,
                abs_y,
                start_dec,
                y_end,
                implicit_l_start,
            } if abs_x.is_finite() && abs_y.is_finite() => {
                let mut abs_s = String::with_capacity(raw.len() + 24);
                abs_s.push('M');
                push_exact_num(&mut abs_s, abs_x);
                abs_s.push(' ');
                push_exact_num(&mut abs_s, abs_y);
                if let Some(l_start) = implicit_l_start {
                    if l_start < trim_end {
                        abs_s.push('l');
                        abs_s.push_str(&d[l_start..trim_end]);
                    }
                } else if y_end < trim_end {
                    abs_s.push_str(&d[y_end..trim_end]);
                }
                SubpathSlice {
                    raw,
                    abs: Cow::Owned(abs_s),
                    is_rel_m: true,
                    is_implicit_after_z: false,
                    start_dec,
                }
            }
            SubpathOrigin::ImplicitAfterZ {
                abs_x,
                abs_y,
                start_dec,
            } if abs_x.is_finite() && abs_y.is_finite() => {
                let mut abs_s = String::with_capacity(raw.len() + 24);
                abs_s.push('M');
                push_exact_num(&mut abs_s, abs_x);
                abs_s.push(' ');
                push_exact_num(&mut abs_s, abs_y);
                abs_s.push_str(raw);
                SubpathSlice {
                    raw,
                    abs: Cow::Owned(abs_s),
                    is_rel_m: false,
                    is_implicit_after_z: true,
                    start_dec,
                }
            }
            _ => SubpathSlice {
                raw,
                abs: Cow::Borrowed(raw),
                is_rel_m: false,
                is_implicit_after_z: matches!(origin, SubpathOrigin::ImplicitAfterZ { .. }),
                start_dec: None,
            },
        };
        visit(slice)
    }

    let tokens = tokenize_spanned(d);
    let mut cur_start: Option<usize> = None;
    let mut cur_origin = SubpathOrigin::ExplicitAbs;
    let mut after_z = false;

    let mut i = 0usize;
    let mut pending: Option<&str> = None;
    let mut cmd = 0u8;
    let mut has_point = false;
    let mut nx = 0.0_f64;
    let mut ny = 0.0_f64;
    let mut nsx = 0.0_f64;
    let mut nsy = 0.0_f64;
    let mut dec_x = AxisCoord::default();
    let mut dec_y = AxisCoord::default();

    while i < tokens.len() || pending.is_some() {
        if pending.is_none()
            && let Token::Cmd(c) = tokens[i].tok
        {
            let cmd_start = tokens[i].start;
            if matches!(c, b'M' | b'm') {
                if let Some(prev_start) = cur_start.take() {
                    let prev_origin =
                        std::mem::replace(&mut cur_origin, SubpathOrigin::ExplicitAbs);
                    if !emit_sub(d, &mut visit, prev_start, cmd_start, prev_origin) {
                        return;
                    }
                }
                cur_start = Some(cmd_start);
                cur_origin = SubpathOrigin::ExplicitAbs;
                after_z = false;
            } else if matches!(c, b'Z' | b'z') {
                if cur_start.is_none() {
                    cur_start = Some(cmd_start);
                    cur_origin = SubpathOrigin::ExplicitAbs;
                }
            } else if after_z {
                if let Some(prev_start) = cur_start.take() {
                    let prev_origin =
                        std::mem::replace(&mut cur_origin, SubpathOrigin::ExplicitAbs);
                    if !emit_sub(d, &mut visit, prev_start, cmd_start, prev_origin) {
                        return;
                    }
                }
                cur_start = Some(cmd_start);
                cur_origin = SubpathOrigin::ImplicitAfterZ {
                    abs_x: nsx,
                    abs_y: nsy,
                    start_dec: track_dec.then(|| (dec_x.cur.clone(), dec_y.cur.clone())),
                };
                after_z = false;
            } else if cur_start.is_none() {
                cur_start = Some(cmd_start);
                cur_origin = SubpathOrigin::ExplicitAbs;
            }
            cmd = c;
            i += 1;
        }
        if cmd == 0 {
            break;
        }
        let upper = cmd.to_ascii_uppercase();
        let rel = cmd != upper;
        let arity = arg_count(cmd);
        if arity == 0 {
            if upper == b'Z' && pending.is_none() {
                nx = nsx;
                ny = nsy;
                if track_dec {
                    dec_x.close_subpath();
                    dec_y.close_subpath();
                }
                after_z = true;
                if i < tokens.len() && matches!(tokens[i].tok, Token::Num(_)) {
                    break;
                }
                continue;
            }
            break;
        }
        let mut a = [0.0_f64; 7];
        let mut a_toks = [""; 7];
        let mut last_end = 0usize;
        let mut valid_args = true;
        for (slot_idx, slot) in a.iter_mut().take(arity).enumerate() {
            let s = if let Some(rest) = pending.take() {
                rest
            } else if i < tokens.len() {
                match tokens[i].tok {
                    Token::Num(num_s) => {
                        last_end = tokens[i].end;
                        i += 1;
                        num_s
                    }
                    Token::Cmd(_) => {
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
                a_toks[slot_idx] = &s[..1];
                if bytes.len() > 1 {
                    pending = Some(&s[1..]);
                }
            } else if let Ok(v) = s.parse::<f64>() {
                *slot = v;
                a_toks[slot_idx] = s;
            } else {
                valid_args = false;
                break;
            }
        }
        if !valid_args {
            break;
        }
        let use_rel = if upper == b'M' && !has_point {
            false
        } else {
            rel
        };
        has_point = true;

        match upper {
            b'M' => {
                if use_rel {
                    nx += a[0];
                    ny += a[1];
                    if track_dec {
                        dec_x.move_rel(a_toks[0], a[0]);
                        dec_y.move_rel(a_toks[1], a[1]);
                    }
                    let implicit_l_start = (i < tokens.len())
                        .then(|| tokens[i])
                        .and_then(|st| matches!(st.tok, Token::Num(_)).then_some(st.start));
                    cur_origin = SubpathOrigin::RelM {
                        abs_x: nx,
                        abs_y: ny,
                        start_dec: track_dec.then(|| (dec_x.cur.clone(), dec_y.cur.clone())),
                        y_end: last_end,
                        implicit_l_start,
                    };
                } else {
                    nx = a[0];
                    ny = a[1];
                    if track_dec {
                        dec_x.move_abs(a_toks[0], a[0]);
                        dec_y.move_abs(a_toks[1], a[1]);
                    }
                    cur_origin = SubpathOrigin::ExplicitAbs;
                }
                nsx = nx;
                nsy = ny;
                cmd = if rel { b'l' } else { b'L' };
            }
            b'H' => {
                nx = if use_rel {
                    if track_dec {
                        dec_x.push_rel(a_toks[0], a[0]);
                    }
                    nx + a[0]
                } else {
                    if track_dec {
                        dec_x.set_abs(a_toks[0], a[0]);
                    }
                    a[0]
                };
            }
            b'V' => {
                ny = if use_rel {
                    if track_dec {
                        dec_y.push_rel(a_toks[0], a[0]);
                    }
                    ny + a[0]
                } else {
                    if track_dec {
                        dec_y.set_abs(a_toks[0], a[0]);
                    }
                    a[0]
                };
            }
            b'L' | b'T' => {
                if use_rel {
                    if track_dec {
                        dec_x.push_rel(a_toks[0], a[0]);
                        dec_y.push_rel(a_toks[1], a[1]);
                    }
                    nx += a[0];
                    ny += a[1];
                } else {
                    if track_dec {
                        dec_x.set_abs(a_toks[0], a[0]);
                        dec_y.set_abs(a_toks[1], a[1]);
                    }
                    nx = a[0];
                    ny = a[1];
                }
            }
            b'S' | b'Q' => {
                if use_rel {
                    if track_dec {
                        dec_x.push_rel(a_toks[2], a[2]);
                        dec_y.push_rel(a_toks[3], a[3]);
                    }
                    nx += a[2];
                    ny += a[3];
                } else {
                    if track_dec {
                        dec_x.set_abs(a_toks[2], a[2]);
                        dec_y.set_abs(a_toks[3], a[3]);
                    }
                    nx = a[2];
                    ny = a[3];
                }
            }
            b'C' => {
                if use_rel {
                    if track_dec {
                        dec_x.push_rel(a_toks[4], a[4]);
                        dec_y.push_rel(a_toks[5], a[5]);
                    }
                    nx += a[4];
                    ny += a[5];
                } else {
                    if track_dec {
                        dec_x.set_abs(a_toks[4], a[4]);
                        dec_y.set_abs(a_toks[5], a[5]);
                    }
                    nx = a[4];
                    ny = a[5];
                }
            }
            b'A' => {
                if use_rel {
                    if track_dec {
                        dec_x.push_rel(a_toks[5], a[5]);
                        dec_y.push_rel(a_toks[6], a[6]);
                    }
                    nx += a[5];
                    ny += a[6];
                } else {
                    if track_dec {
                        dec_x.set_abs(a_toks[5], a[5]);
                        dec_y.set_abs(a_toks[6], a[6]);
                    }
                    nx = a[5];
                    ny = a[6];
                }
            }
            _ => {}
        }
    }
    if let Some(prev_start) = cur_start {
        let _ = emit_sub(d, &mut visit, prev_start, d.len(), cur_origin);
    }
}

fn tokenize(d: &str) -> Vec<Token<'_>> {
    tokenize_spanned(d).into_iter().map(|st| st.tok).collect()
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

fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let s = a + b;
    if !s.is_finite() {
        return (s, 0.0);
    }
    let bb = s - a;
    let e = (a - (s - bb)) + (b - bb);
    (s, e)
}

fn two_prod(a: f64, b: f64) -> (f64, f64) {
    let p = a * b;
    if !p.is_finite() {
        return (p, 0.0);
    }
    let e = a.mul_add(b, -p);
    (p, e)
}

fn sum_exact_5(terms: [f64; 5]) -> f64 {
    let mut exp = [0.0_f64; 5];
    let mut len = 0usize;
    for x in terms {
        if x == 0.0 {
            continue;
        }
        let mut q = x;
        let mut out = 0usize;
        for i in 0..len {
            let (s, e) = two_sum(q, exp[i]);
            q = s;
            if e != 0.0 {
                exp[out] = e;
                out += 1;
            }
        }
        if q != 0.0 {
            exp[out] = q;
            out += 1;
        }
        len = out;
    }
    let mut acc = 0.0;
    for &v in &exp[..len] {
        acc += v;
    }
    acc
}

/// Evaluates `o + (v - o) * k` using error-free transformations so opposite-sign
/// cancellation and large finite origins never collapse distinct coordinates.
fn affine_scale(v: f64, o: f64, k: f64) -> f64 {
    if k == 1.0 {
        return v;
    }
    if k == 0.0 {
        return o;
    }
    let (d_hi, d_lo) = two_sum(v, -o);
    let (p_hi, p_lo) = two_prod(d_hi, k);
    let (q_hi, q_lo) = two_prod(d_lo, k);
    if d_hi.is_finite()
        && d_lo.is_finite()
        && p_hi.is_finite()
        && p_lo.is_finite()
        && q_hi.is_finite()
        && q_lo.is_finite()
    {
        let res = sum_exact_5([o, p_hi, p_lo, q_hi, q_lo]);
        if res.is_finite() {
            return res;
        }
    }
    let (vk_hi, vk_lo) = two_prod(v, k);
    let (ok_hi, ok_lo) = two_prod(-o, k);
    if vk_hi.is_finite() && vk_lo.is_finite() && ok_hi.is_finite() && ok_lo.is_finite() {
        let res = sum_exact_5([o, vk_hi, ok_hi, vk_lo, ok_lo]);
        if res.is_finite() {
            return res;
        }
    }
    o + (v - o) * k
}

const DEC_BASE: i64 = 1_000_000_000_000_000_000;
const DEC_DIGITS: i32 = 18;
const DEC_SHIFT: i32 = 9;
const POW10: [i64; 18] = [
    1,
    10,
    100,
    1_000,
    10_000,
    100_000,
    1_000_000,
    10_000_000,
    100_000_000,
    1_000_000_000,
    10_000_000_000,
    100_000_000_000,
    1_000_000_000_000,
    10_000_000_000_000,
    100_000_000_000_000,
    1_000_000_000_000_000,
    10_000_000_000_000_000,
    100_000_000_000_000_000,
];

/// Exact radix-`10^18` representation (scaled by `10^9`) of `2^-1075 = 5^1075 * 10^-1075`,
/// the exact IEEE-754 round-to-nearest-ties-to-even threshold for `f64` zero:
/// `|x| <= 2^-1075` rounds to `0.0_f64`, while `|x| > 2^-1075` rounds to `>= 2^-1074`.
const HALF_MIN_SUBNORMAL_LIMBS: [(i32, i64); 43] = [
    (-60, 812_500_000_000_000_000),
    (-59, 209_859_132_766_723_632),
    (-58, 282_614_543_769_341_253),
    (-57, 318_545_139_621_383_772),
    (-56, 832_404_970_582_102_851),
    (-55, 477_918_694_866_799_496),
    (-54, 725_518_931_369_083_625),
    (-53, 275_599_565_752_445_550),
    (-52, 986_338_858_792_562_830),
    (-51, 867_234_849_766_823_508),
    (-50, 623_937_328_042_389_101),
    (-49, 491_262_365_388_187_963),
    (-48, 171_138_659_164_623_952),
    (-47, 5_753_084_904_876_539),
    (-46, 191_446_729_184_030_053),
    (-45, 667_860_416_215_968_046),
    (-44, 745_851_666_113_422_376),
    (-43, 360_096_895_134_053_553),
    (-42, 57_750_674_017_632_467),
    (-41, 73_633_900_796_776_193),
    (-40, 816_622_623_785_739_345),
    (-39, 709_659_947_045_402_082),
    (-38, 5_637_400_648_549_997),
    (-37, 462_276_646_527_282_722),
    (-36, 553_124_659_726_357_957),
    (-35, 783_433_840_935_197_801),
    (-34, 192_827_955_855_133_292),
    (-33, 158_576_926_990_370_631),
    (-32, 366_986_365_848_075_700),
    (-31, 45_767_824_921_936_562),
    (-30, 993_653_615_250_031_937),
    (-29, 910_518_443_593_180_284),
    (-28, 22_639_229_085_839_244),
    (-27, 390_631_503_565_951_557),
    (-26, 981_993_873_980_053_909),
    (-25, 654_633_283_551_779_698),
    (-24, 898_982_823_477_228_588),
    (-23, 326_499_181_808_179_961),
    (-22, 503_377_536_351_043_759),
    (-21, 71_623_822_127_928_412),
    (-20, 341_106_861_825_299_013),
    (-19, 206_232_720_882_843_964),
    (-18, 2_470_328_229),
];

/// Strict per-limb bound for all balanced decimal limbs (`0.625 * DEC_BASE`).
/// Because every limb satisfies `0 < |v| < 0.625 * DEC_BASE`, lower chunks sum
/// strictly to `< 0.625` units of any higher chunk and can never borrow-cancel
/// or flip the sign of a higher chunk.
const START_BOUND: i64 = 625_000_000_000_000_000;

/// Persistent AVL tree node for sparse balanced radix-`10^18` decimal limbs.
/// Structural sharing makes cloning `O(1)`, single-limb updates `O(log K)` time
/// and space, and subtree-shared diffs `O(d log K)` via `Arc::ptr_eq`.
#[derive(Debug)]
pub(crate) struct LimbNode {
    chunk: i32,
    val: i64,
    height: u8,
    len: usize,
    high_count: usize,
    left: Option<Arc<LimbNode>>,
    right: Option<Arc<LimbNode>>,
}

#[inline]
fn node_height(n: &Option<Arc<LimbNode>>) -> u8 {
    n.as_ref().map_or(0, |x| x.height)
}

#[inline]
fn node_len(n: &Option<Arc<LimbNode>>) -> usize {
    n.as_ref().map_or(0, |x| x.len)
}

#[inline]
fn node_high(n: &Option<Arc<LimbNode>>) -> usize {
    n.as_ref().map_or(0, |x| x.high_count)
}

fn make_limb_node(
    chunk: i32,
    val: i64,
    left: Option<Arc<LimbNode>>,
    right: Option<Arc<LimbNode>>,
) -> Arc<LimbNode> {
    debug_assert!(val != 0 && val.abs() < START_BOUND);
    let hl = node_height(&left);
    let hr = node_height(&right);
    Arc::new(LimbNode {
        chunk,
        val,
        height: hl.max(hr) + 1,
        len: 1 + node_len(&left) + node_len(&right),
        high_count: usize::from(chunk > -18) + node_high(&left) + node_high(&right),
        left,
        right,
    })
}

fn limb_balance(
    chunk: i32,
    val: i64,
    left: Option<Arc<LimbNode>>,
    right: Option<Arc<LimbNode>>,
) -> Arc<LimbNode> {
    let hl = node_height(&left);
    let hr = node_height(&right);
    if hl > hr + 1 {
        let ln = left.unwrap();
        if node_height(&ln.left) >= node_height(&ln.right) {
            let new_r = make_limb_node(chunk, val, ln.right.clone(), right);
            make_limb_node(ln.chunk, ln.val, ln.left.clone(), Some(new_r))
        } else {
            let lr = ln.right.as_ref().unwrap();
            let new_l = make_limb_node(ln.chunk, ln.val, ln.left.clone(), lr.left.clone());
            let new_r = make_limb_node(chunk, val, lr.right.clone(), right);
            make_limb_node(lr.chunk, lr.val, Some(new_l), Some(new_r))
        }
    } else if hr > hl + 1 {
        let rn = right.unwrap();
        if node_height(&rn.right) >= node_height(&rn.left) {
            let new_l = make_limb_node(chunk, val, left, rn.left.clone());
            make_limb_node(rn.chunk, rn.val, Some(new_l), rn.right.clone())
        } else {
            let rl = rn.left.as_ref().unwrap();
            let new_l = make_limb_node(chunk, val, left, rl.left.clone());
            let new_r = make_limb_node(rn.chunk, rn.val, rl.right.clone(), rn.right.clone());
            make_limb_node(rl.chunk, rl.val, Some(new_l), Some(new_r))
        }
    } else {
        make_limb_node(chunk, val, left, right)
    }
}

fn limb_join(
    left: Option<Arc<LimbNode>>,
    chunk: i32,
    val: i64,
    right: Option<Arc<LimbNode>>,
) -> Arc<LimbNode> {
    let hl = node_height(&left);
    let hr = node_height(&right);
    if hl > hr + 1 {
        let ln = left.unwrap();
        let new_r = limb_join(ln.right.clone(), chunk, val, right);
        limb_balance(ln.chunk, ln.val, ln.left.clone(), Some(new_r))
    } else if hr > hl + 1 {
        let rn = right.unwrap();
        let new_l = limb_join(left, chunk, val, rn.left.clone());
        limb_balance(rn.chunk, rn.val, Some(new_l), rn.right.clone())
    } else {
        make_limb_node(chunk, val, left, right)
    }
}

fn limb_split(
    tree: Option<&Arc<LimbNode>>,
    key: i32,
) -> (Option<Arc<LimbNode>>, Option<i64>, Option<Arc<LimbNode>>) {
    let Some(n) = tree else {
        return (None, None, None);
    };
    match key.cmp(&n.chunk) {
        std::cmp::Ordering::Equal => (n.left.clone(), Some(n.val), n.right.clone()),
        std::cmp::Ordering::Less => {
            let (ll, eq, lr) = limb_split(n.left.as_ref(), key);
            (ll, eq, Some(limb_join(lr, n.chunk, n.val, n.right.clone())))
        }
        std::cmp::Ordering::Greater => {
            let (rl, eq, rr) = limb_split(n.right.as_ref(), key);
            (Some(limb_join(n.left.clone(), n.chunk, n.val, rl)), eq, rr)
        }
    }
}

fn limb_get(tree: Option<&Arc<LimbNode>>, key: i32) -> Option<i64> {
    let mut cur = tree;
    while let Some(n) = cur {
        match key.cmp(&n.chunk) {
            std::cmp::Ordering::Equal => return Some(n.val),
            std::cmp::Ordering::Less => cur = n.left.as_ref(),
            std::cmp::Ordering::Greater => cur = n.right.as_ref(),
        }
    }
    None
}

fn limb_insert(tree: Option<&Arc<LimbNode>>, chunk: i32, val: i64) -> Arc<LimbNode> {
    let Some(n) = tree else {
        return make_limb_node(chunk, val, None, None);
    };
    match chunk.cmp(&n.chunk) {
        std::cmp::Ordering::Equal => make_limb_node(chunk, val, n.left.clone(), n.right.clone()),
        std::cmp::Ordering::Less => limb_balance(
            n.chunk,
            n.val,
            Some(limb_insert(n.left.as_ref(), chunk, val)),
            n.right.clone(),
        ),
        std::cmp::Ordering::Greater => limb_balance(
            n.chunk,
            n.val,
            n.left.clone(),
            Some(limb_insert(n.right.as_ref(), chunk, val)),
        ),
    }
}

fn limb_remove_min(n: &Arc<LimbNode>) -> (i32, i64, Option<Arc<LimbNode>>) {
    if let Some(l) = &n.left {
        let (mc, mv, new_l) = limb_remove_min(l);
        (
            mc,
            mv,
            Some(limb_balance(n.chunk, n.val, new_l, n.right.clone())),
        )
    } else {
        (n.chunk, n.val, n.right.clone())
    }
}

fn limb_remove(tree: Option<&Arc<LimbNode>>, key: i32) -> Option<Arc<LimbNode>> {
    let n = tree?;
    match key.cmp(&n.chunk) {
        std::cmp::Ordering::Less => Some(limb_balance(
            n.chunk,
            n.val,
            limb_remove(n.left.as_ref(), key),
            n.right.clone(),
        )),
        std::cmp::Ordering::Greater => Some(limb_balance(
            n.chunk,
            n.val,
            n.left.clone(),
            limb_remove(n.right.as_ref(), key),
        )),
        std::cmp::Ordering::Equal => match (&n.left, &n.right) {
            (None, r) => r.clone(),
            (l, None) => l.clone(),
            (Some(_), Some(r)) => {
                let (mc, mv, new_r) = limb_remove_min(r);
                Some(limb_balance(mc, mv, n.left.clone(), new_r))
            }
        },
    }
}

fn limb_min_chunk(mut n: &Arc<LimbNode>) -> i32 {
    while let Some(l) = &n.left {
        n = l;
    }
    n.chunk
}

fn limb_max_entry(mut n: &Arc<LimbNode>) -> (i32, i64) {
    while let Some(r) = &n.right {
        n = r;
    }
    (n.chunk, n.val)
}

fn limb_max_entry_lt(tree: Option<&Arc<LimbNode>>, bound: i32) -> Option<(i32, i64)> {
    let mut cur = tree;
    let mut best: Option<(i32, i64)> = None;
    while let Some(n) = cur {
        if n.chunk < bound {
            best = Some((n.chunk, n.val));
            cur = n.right.as_ref();
        } else {
            cur = n.left.as_ref();
        }
    }
    best
}

fn limb_collect_range_ge(
    tree: Option<&Arc<LimbNode>>,
    lo: i32,
    out: &mut [(i32, i64)],
    wlen: &mut usize,
) {
    let Some(n) = tree else {
        return;
    };
    if n.chunk > lo {
        limb_collect_range_ge(n.left.as_ref(), lo, out, wlen);
    }
    if n.chunk >= lo && *wlen < out.len() {
        out[*wlen] = (n.chunk, n.val);
        *wlen += 1;
    }
    limb_collect_range_ge(n.right.as_ref(), lo, out, wlen);
}

fn limb_for_each_asc(n: &Arc<LimbNode>, f: &mut impl FnMut(i32, i64) -> bool) -> bool {
    if let Some(l) = &n.left
        && !limb_for_each_asc(l, f)
    {
        return false;
    }
    if !f(n.chunk, n.val) {
        return false;
    }
    if let Some(r) = &n.right
        && !limb_for_each_asc(r, f)
    {
        return false;
    }
    true
}

fn diff_limb_trees(
    a: Option<&Arc<LimbNode>>,
    sa: i64,
    b: Option<&Arc<LimbNode>>,
    sb: i64,
    out: &mut DecVal,
) {
    if matches!(out, DecVal::Invalid) {
        return;
    }
    match (a, b) {
        (None, None) => {}
        (Some(na), Some(nb)) if sa == sb && Arc::ptr_eq(na, nb) => {}
        (Some(na), None) => {
            limb_for_each_asc(na, &mut |c, v| {
                out.add_limb(c, v * sa, START_BOUND);
                !matches!(out, DecVal::Invalid)
            });
        }
        (None, Some(nb)) => {
            limb_for_each_asc(nb, &mut |c, v| {
                out.add_limb(c, -v * sb, START_BOUND);
                !matches!(out, DecVal::Invalid)
            });
        }
        (Some(na), Some(nb)) => {
            if na.chunk == nb.chunk {
                diff_limb_trees(na.left.as_ref(), sa, nb.left.as_ref(), sb, out);
                let dv = na.val * sa - nb.val * sb;
                if dv != 0 {
                    out.add_limb(na.chunk, dv, START_BOUND);
                }
                diff_limb_trees(na.right.as_ref(), sa, nb.right.as_ref(), sb, out);
            } else {
                let (b_lo, b_eq, b_hi) = limb_split(Some(nb), na.chunk);
                diff_limb_trees(na.left.as_ref(), sa, b_lo.as_ref(), sb, out);
                let dv = na.val * sa - b_eq.unwrap_or(0) * sb;
                if dv != 0 {
                    out.add_limb(na.chunk, dv, START_BOUND);
                }
                diff_limb_trees(na.right.as_ref(), sa, b_hi.as_ref(), sb, out);
            }
        }
    }
}

/// Exact signed base-10 value represented as sparse redundant balanced
/// radix-`10^18` limbs scaled by `10^9` (`value * 10^9 = sum(val_i * (10^18)^chunk_i)`),
/// with `0 < |val_i| < START_BOUND` and `O(1)` structural-sharing `Clone`.
#[derive(Clone, Debug, Default)]
pub(crate) enum DecVal {
    #[default]
    Zero,
    /// Single non-zero limb `(chunk, val)` with `0 < |val| < START_BOUND`.
    One(i32, i64),
    /// Persistent AVL tree of limbs (`len >= 2`), optionally sign-flipped via `neg`.
    Map {
        root: Arc<LimbNode>,
        neg: bool,
    },
    Invalid,
}

enum ParsedLimbs {
    Zero,
    One(i32, i64),
    /// Strictly ascending `(chunk, signed_val)` limbs.
    Many(Vec<(i32, i64)>),
}

impl ParsedLimbs {
    fn len(&self) -> usize {
        match self {
            ParsedLimbs::Zero => 0,
            ParsedLimbs::One(_, _) => 1,
            ParsedLimbs::Many(v) => v.len(),
        }
    }
}

enum LimbBuf {
    Empty,
    One([(i32, i64); 1]),
    Owned(Vec<(i32, i64)>),
}

impl LimbBuf {
    fn as_slice(&self) -> &[(i32, i64)] {
        match self {
            LimbBuf::Empty => &[],
            LimbBuf::One(arr) => arr,
            LimbBuf::Owned(v) => v,
        }
    }
}

/// Reduces `sum` modulo `DEC_BASE` into `(-threshold, threshold)` with carry in `{-2, -1, 0, 1, 2}`.
#[inline]
fn reduce_limb(sum: i64, threshold: i64) -> (i64, i64) {
    if sum >= threshold {
        if sum - DEC_BASE >= threshold {
            (sum - 2 * DEC_BASE, 2)
        } else {
            (sum - DEC_BASE, 1)
        }
    } else if sum <= -threshold {
        if sum + DEC_BASE <= -threshold {
            (sum + 2 * DEC_BASE, -2)
        } else {
            (sum + DEC_BASE, -1)
        }
    } else {
        (sum, 0)
    }
}

fn add_limb_to_tree(
    mut root: Option<Arc<LimbNode>>,
    mut chunk: i32,
    mut carry: i64,
    threshold: i64,
) -> Option<Option<Arc<LimbNode>>> {
    while carry != 0 {
        let old = limb_get(root.as_ref(), chunk).unwrap_or(0);
        let (rem, next_carry) = reduce_limb(old + carry, threshold);
        debug_assert!(rem.abs() < threshold);
        root = if rem == 0 {
            limb_remove(root.as_ref(), chunk)
        } else {
            Some(limb_insert(root.as_ref(), chunk, rem))
        };
        carry = next_carry;
        if carry != 0 {
            chunk = chunk.checked_add(1)?;
        }
    }
    Some(root)
}

/// Streams the ascending merge of `a` and `b_sign * b` with carry propagation
/// and returns the exact sign (`-1`, `0`, or `+1`) of `a + b_sign * b` without
/// heap allocations.
fn merge_sign_scaled(a: &[(i32, i64)], b: &[(i32, i64)], b_sign: i64) -> Option<i8> {
    let mut ia = 0usize;
    let mut ib = 0usize;
    let mut carry_chunk: i32 = 0;
    let mut carry_val: i64 = 0;
    let mut last_sign: i8 = 0;

    while ia < a.len() || ib < b.len() || carry_val != 0 {
        let mut next_chunk = i32::MAX;
        let mut have_chunk = false;
        if ia < a.len() {
            next_chunk = a[ia].0;
            have_chunk = true;
        }
        if ib < b.len() && (!have_chunk || b[ib].0 < next_chunk) {
            next_chunk = b[ib].0;
            have_chunk = true;
        }
        if carry_val != 0 && (!have_chunk || carry_chunk < next_chunk) {
            next_chunk = carry_chunk;
        }

        let mut sum: i64 = 0;
        if ia < a.len() && a[ia].0 == next_chunk {
            sum += a[ia].1;
            ia += 1;
        }
        if ib < b.len() && b[ib].0 == next_chunk {
            sum += b[ib].1 * b_sign;
            ib += 1;
        }
        if carry_val != 0 && carry_chunk == next_chunk {
            sum += carry_val;
            carry_val = 0;
        }

        let rem = if sum >= DEC_BASE {
            carry_chunk = next_chunk.checked_add(1)?;
            carry_val = 1;
            sum - DEC_BASE
        } else if sum <= -DEC_BASE {
            carry_chunk = next_chunk.checked_add(1)?;
            carry_val = -1;
            sum + DEC_BASE
        } else {
            sum
        };
        if rem != 0 {
            last_sign = if rem > 0 { 1 } else { -1 };
        }
    }
    Some(last_sign)
}

/// Exact IEEE-754 zero-rounding test on balanced limbs (`|v_i| < 0.75 * DEC_BASE`):
/// returns `Some(true)` iff `|value| <= 2^-1075`.
fn limbs_abs_le_half_min_subnormal(limbs: &[(i32, i64)]) -> Option<bool> {
    let Some(&(c_max, v_max)) = limbs.last() else {
        return Some(true);
    };
    if c_max < -18 {
        return Some(true);
    }
    if c_max > -18 {
        return Some(false);
    }
    let abs_max = v_max.abs();
    if abs_max <= 2_470_328_228 {
        return Some(true);
    }
    if abs_max >= 2_470_328_231 {
        return Some(false);
    }
    let s: i8 = if v_max > 0 { 1 } else { -1 };
    let diff_sign = merge_sign_scaled(limbs, &HALF_MIN_SUBNORMAL_LIMBS, -i64::from(s))?;
    Some(diff_sign == 0 || diff_sign != s)
}

/// Exact `|tree| <= 2^-1075` check on a persistent balanced `LimbNode` tree
/// in `O(log n)` time and zero heap allocations: any tree with `high_count > 0`
/// has `|tree| >= 0.375 * 10^-315 >> 2^-1075`, and otherwise at most 43 entries
/// lie in `-60..=-18` while all entries `< -60` reduce to `(-61, sign)`.
fn tree_abs_le_half_min_subnormal(root: &Arc<LimbNode>) -> Option<bool> {
    if root.high_count > 0 {
        return Some(false);
    }
    let mut window = [(0i32, 0i64); 44];
    let mut wlen = 0usize;
    if let Some((_, v)) = limb_max_entry_lt(Some(root), -60) {
        window[wlen] = (-61, v.signum());
        wlen += 1;
    }
    limb_collect_range_ge(Some(root), -60, &mut window, &mut wlen);
    limbs_abs_le_half_min_subnormal(&window[..wlen])
}

impl DecVal {
    fn len(&self) -> usize {
        match self {
            DecVal::Zero | DecVal::Invalid => 0,
            DecVal::One(_, _) => 1,
            DecVal::Map { root, .. } => root.len,
        }
    }

    fn set_token(&mut self, tok: &str, f64_val: f64, threshold: i64) {
        *self = DecVal::Zero;
        self.add_token(tok, f64_val, threshold);
    }

    fn add_token(&mut self, tok: &str, f64_val: f64, threshold: i64) {
        if !f64_val.is_finite() {
            *self = DecVal::Invalid;
            return;
        }
        // Any token whose IEEE-754 `f64` parse is `0.0` (`|tok| <= 2^-1075`)
        // belongs to the exact zero equivalence class `canon(tok) == 0`.
        if f64_val == 0.0 || matches!(self, DecVal::Invalid) {
            return;
        }
        if !for_each_dec_limb(tok, false, |chunk, val| {
            self.add_limb(chunk, val, threshold);
            !matches!(self, DecVal::Invalid)
        }) {
            *self = DecVal::Invalid;
        }
    }

    fn add_limb(&mut self, chunk: i32, carry: i64, threshold: i64) {
        if carry == 0 {
            return;
        }
        match self {
            DecVal::Invalid => {}
            DecVal::Zero => {
                let (rem, next_carry) = reduce_limb(carry, threshold);
                if next_carry == 0 {
                    *self = DecVal::One(chunk, rem);
                    return;
                }
                let Some(next_chunk) = chunk.checked_add(1) else {
                    *self = DecVal::Invalid;
                    return;
                };
                if rem == 0 {
                    *self = DecVal::One(next_chunk, next_carry);
                } else {
                    let root = make_limb_node(
                        chunk,
                        rem,
                        None,
                        Some(make_limb_node(next_chunk, next_carry, None, None)),
                    );
                    *self = DecVal::Map { root, neg: false };
                }
            }
            DecVal::One(c, v) => {
                if *c == chunk {
                    let sum = *v + carry;
                    if sum == 0 {
                        *self = DecVal::Zero;
                        return;
                    }
                    let (rem, next_carry) = reduce_limb(sum, threshold);
                    if next_carry == 0 {
                        *v = rem;
                        return;
                    }
                    let Some(next_chunk) = chunk.checked_add(1) else {
                        *self = DecVal::Invalid;
                        return;
                    };
                    if rem == 0 {
                        *self = DecVal::One(next_chunk, next_carry);
                    } else {
                        let root = make_limb_node(
                            chunk,
                            rem,
                            None,
                            Some(make_limb_node(next_chunk, next_carry, None, None)),
                        );
                        *self = DecVal::Map { root, neg: false };
                    }
                    return;
                }
                let init = Some(make_limb_node(*c, *v, None, None));
                let Some(next_root) = add_limb_to_tree(init, chunk, carry, threshold) else {
                    *self = DecVal::Invalid;
                    return;
                };
                match next_root {
                    None => *self = DecVal::Zero,
                    Some(n) if n.len == 1 => *self = DecVal::One(n.chunk, n.val),
                    Some(root) => *self = DecVal::Map { root, neg: false },
                }
            }
            DecVal::Map { root, neg } => {
                let s = if *neg { -1 } else { 1 };
                let Some(next_root) =
                    add_limb_to_tree(Some(Arc::clone(root)), chunk, carry * s, threshold)
                else {
                    *self = DecVal::Invalid;
                    return;
                };
                match next_root {
                    None => *self = DecVal::Zero,
                    Some(n) if n.len == 1 => *self = DecVal::One(n.chunk, n.val * s),
                    Some(new_root) => *root = new_root,
                }
            }
        }
    }

    fn abs_le_half_min_subnormal(&self) -> Option<bool> {
        match self {
            DecVal::Zero => Some(true),
            DecVal::One(c, v) => limbs_abs_le_half_min_subnormal(&[(*c, *v)]),
            DecVal::Map { root, .. } => tree_abs_le_half_min_subnormal(root),
            DecVal::Invalid => None,
        }
    }

    fn to_limb_buf(&self) -> Option<LimbBuf> {
        match self {
            DecVal::Zero => Some(LimbBuf::Empty),
            DecVal::One(c, v) => Some(LimbBuf::One([(*c, *v)])),
            DecVal::Map { root, neg } => {
                let s = if *neg { -1 } else { 1 };
                let mut out = Vec::with_capacity(root.len);
                limb_for_each_asc(root, &mut |c, v| {
                    out.push((c, v * s));
                    true
                });
                Some(LimbBuf::Owned(out))
            }
            DecVal::Invalid => None,
        }
    }

    pub(crate) fn from_token(tok: &str, f64_val: f64) -> Self {
        let mut v = DecVal::Zero;
        v.set_token(tok, f64_val, START_BOUND);
        v
    }

    pub(crate) fn is_zero(&self) -> bool {
        matches!(self, DecVal::Zero)
    }

    fn negated(&self) -> Self {
        match self {
            DecVal::Zero => DecVal::Zero,
            DecVal::Invalid => DecVal::Invalid,
            DecVal::One(c, v) => DecVal::One(*c, -*v),
            DecVal::Map { root, neg } => DecVal::Map {
                root: Arc::clone(root),
                neg: !*neg,
            },
        }
    }

    fn add_dec(&mut self, other: &DecVal, sign: i64, threshold: i64) {
        if matches!(self, DecVal::Invalid) || matches!(other, DecVal::Invalid) {
            *self = DecVal::Invalid;
            return;
        }
        if matches!(self, DecVal::Zero) && threshold == START_BOUND {
            *self = if sign >= 0 {
                other.clone()
            } else {
                other.negated()
            };
            return;
        }
        match other {
            DecVal::Zero => {}
            DecVal::One(c, v) => self.add_limb(*c, (*v) * sign, threshold),
            DecVal::Map { root, neg } => {
                let eff_sign = if *neg { -sign } else { sign };
                limb_for_each_asc(root, &mut |c, v| {
                    self.add_limb(c, v * eff_sign, threshold);
                    !matches!(self, DecVal::Invalid)
                });
            }
            DecVal::Invalid => unreachable!(),
        }
    }

    pub(crate) fn add_rel_token(&self, tok: &str, f64_val: f64) -> Self {
        let mut r = self.clone();
        r.add_token(tok, f64_val, START_BOUND);
        r
    }

    fn ptr_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (DecVal::Zero, DecVal::Zero) => true,
            (DecVal::One(c1, v1), DecVal::One(c2, v2)) => c1 == c2 && v1 == v2,
            (DecVal::Map { root: r1, neg: n1 }, DecVal::Map { root: r2, neg: n2 }) => {
                n1 == n2 && Arc::ptr_eq(r1, r2)
            }
            _ => false,
        }
    }

    /// Adds `x * sum_k(d_k * (10^18)^k)` into `self` with exact sparse base-`10^18`
    /// arithmetic across arbitrary chunk exponents (bounded at `x.len() <= 4096`).
    fn add_scaled_base18_limbs(&mut self, x: &DecVal, scale_limbs: &[(i32, u64)]) -> bool {
        if matches!(self, DecVal::Invalid) || matches!(x, DecVal::Invalid) || x.len() > 4096 {
            return false;
        }
        if x.is_zero() || scale_limbs.is_empty() {
            return true;
        }
        let mut ok = true;
        let mut visit_limb = |c: i32, v: i64| -> bool {
            for &(k, d) in scale_limbs {
                let prod = i128::from(v) * i128::from(d);
                let lo = (prod % 1_000_000_000_000_000_000i128) as i64;
                let hi = (prod / 1_000_000_000_000_000_000i128) as i64;
                if lo != 0 {
                    let Some(c_lo) = c.checked_add(k) else {
                        ok = false;
                        return false;
                    };
                    self.add_limb(c_lo, lo, START_BOUND);
                }
                if hi != 0 {
                    let Some(c_hi) = c.checked_add(k).and_then(|s| s.checked_add(1)) else {
                        ok = false;
                        return false;
                    };
                    self.add_limb(c_hi, hi, START_BOUND);
                }
                if matches!(self, DecVal::Invalid) {
                    ok = false;
                    return false;
                }
            }
            true
        };
        match x {
            DecVal::Zero => {}
            DecVal::One(c, v) => {
                visit_limb(*c, *v);
            }
            DecVal::Map { root, neg } => {
                let s = if *neg { -1 } else { 1 };
                limb_for_each_asc(root, &mut |c, v| visit_limb(c, v * s));
            }
            DecVal::Invalid => return false,
        }
        ok && !matches!(self, DecVal::Invalid)
    }

    fn add_scaled_f64(&mut self, x: &DecVal, scale: f64) -> bool {
        if !(scale.is_finite() && scale >= 0.0) {
            return false;
        }
        if scale == 0.0 || x.is_zero() {
            return true;
        }
        if scale == 1.0 {
            self.add_dec(x, 1, START_BOUND);
            return !matches!(self, DecVal::Invalid);
        }
        let Some(s_limbs) = f64_to_exact_base18_limbs(scale) else {
            return false;
        };
        self.add_scaled_base18_limbs(x, &s_limbs)
    }

    /// Exact unshifted sparse product `sum (a_i * b_j) * (10^18)^(c_i + c_j)`
    /// (scaled by `10^18` relative to the product of the represented decimals),
    /// bounded to `<= 64` limbs per operand for exact cubic discriminant signs
    /// across arbitrary chunk spans.
    fn mul_raw(a: &DecVal, b: &DecVal) -> Option<DecVal> {
        if matches!(a, DecVal::Invalid)
            || matches!(b, DecVal::Invalid)
            || a.len() > 64
            || b.len() > 64
        {
            return None;
        }
        if a.is_zero() || b.is_zero() {
            return Some(DecVal::Zero);
        }
        let a_limbs = a.to_limb_buf()?;
        let b_limbs = b.to_limb_buf()?;
        let mut out = DecVal::Zero;
        for &(ca, va) in a_limbs.as_slice() {
            for &(cb, vb) in b_limbs.as_slice() {
                let prod = i128::from(va) * i128::from(vb);
                let lo = (prod % 1_000_000_000_000_000_000i128) as i64;
                let hi = (prod / 1_000_000_000_000_000_000i128) as i64;
                if lo != 0 {
                    out.add_limb(ca.checked_add(cb)?, lo, START_BOUND);
                }
                if hi != 0 {
                    out.add_limb(ca.checked_add(cb)?.checked_add(1)?, hi, START_BOUND);
                }
                if matches!(out, DecVal::Invalid) {
                    return None;
                }
            }
        }
        Some(out)
    }

    pub(crate) fn diff(&self, other: &DecVal) -> Self {
        match (self, other) {
            (DecVal::Invalid, _) | (_, DecVal::Invalid) => DecVal::Invalid,
            (DecVal::Zero, _) => other.negated(),
            (_, DecVal::Zero) => self.clone(),
            (DecVal::One(c1, a), DecVal::One(c2, b)) if c1 == c2 => {
                let mut r = DecVal::Zero;
                r.add_limb(*c1, *a - *b, START_BOUND);
                r
            }
            (DecVal::Map { .. }, DecVal::One(c, b)) => {
                let mut r = self.clone();
                r.add_limb(*c, -*b, START_BOUND);
                r
            }
            (DecVal::One(c, a), DecVal::Map { .. }) => {
                let mut r = other.clone();
                r.add_limb(*c, -*a, START_BOUND);
                r.negated()
            }
            (DecVal::Map { root: ra, neg: na }, DecVal::Map { root: rb, neg: nb }) => {
                if na == nb && Arc::ptr_eq(ra, rb) {
                    return DecVal::Zero;
                }
                let mut out = DecVal::Zero;
                let sa = if *na { -1 } else { 1 };
                let sb = if *nb { -1 } else { 1 };
                diff_limb_trees(Some(ra), sa, Some(rb), sb, &mut out);
                out
            }
            _ => {
                let mut r = self.clone();
                r.add_dec(other, -1, START_BOUND);
                r
            }
        }
    }

    pub(crate) fn reflect(&self, prev: &DecVal) -> Self {
        let delta = self.diff(prev);
        let mut r = self.clone();
        r.add_dec(&delta, 1, START_BOUND);
        r
    }

    fn sign(&self) -> Option<i8> {
        match self {
            DecVal::Zero => Some(0),
            DecVal::One(_, v) => Some(if *v > 0 { 1 } else { -1 }),
            DecVal::Map { root, neg } => {
                let (_, v) = limb_max_entry(root);
                Some(if (v > 0) != *neg { 1 } else { -1 })
            }
            DecVal::Invalid => None,
        }
    }

    fn add_abs(&mut self, other: &DecVal) {
        match other.sign() {
            Some(1) => self.add_dec(other, 1, START_BOUND),
            Some(-1) => self.add_dec(other, -1, START_BOUND),
            Some(0) => {}
            _ => *self = DecVal::Invalid,
        }
    }

    fn abs_val(&self) -> Self {
        match self {
            DecVal::Zero => DecVal::Zero,
            DecVal::Invalid => DecVal::Invalid,
            DecVal::One(c, v) => DecVal::One(*c, v.abs()),
            DecVal::Map { root, neg } => {
                let (_, v) = limb_max_entry(root);
                DecVal::Map {
                    root: Arc::clone(root),
                    neg: if (v > 0) != *neg { *neg } else { !*neg },
                }
            }
        }
    }

    fn chunk_bounds(&self) -> Option<(i32, i32)> {
        match self {
            DecVal::Zero => Some((0, 0)),
            DecVal::One(c, _) => Some((*c, *c)),
            DecVal::Map { root, .. } => Some((limb_min_chunk(root), limb_max_entry(root).0)),
            DecVal::Invalid => None,
        }
    }

    pub(crate) fn to_f64(&self) -> Option<f64> {
        match self {
            DecVal::Zero => Some(0.0),
            DecVal::Invalid => None,
            DecVal::One(0, v) if v.abs() <= (1i64 << 53) => Some((*v as f64) / 1_000_000_000.0),
            DecVal::One(c, v) => {
                let exp = i64::from(*c) * 18 - 9;
                format!("{v}e{exp}").parse::<f64>().ok()
            }
            DecVal::Map { root, neg } => {
                let s_neg: i64 = if *neg { -1 } else { 1 };
                let (c_hi, raw_hi) = limb_max_entry(root);
                let v_hi = raw_hi * s_neg;
                if c_hi > 18 {
                    return Some(if v_hi > 0 {
                        f64::INFINITY
                    } else {
                        f64::NEG_INFINITY
                    });
                }
                if c_hi < -19 {
                    return Some(0.0);
                }
                let s: i64 = if v_hi > 0 { 1 } else { -1 };
                let c0 = c_hi - 2;
                let mut d0 = s * (limb_get(Some(root), c0).unwrap_or(0) * s_neg);
                let mut d1 = s * (limb_get(Some(root), c_hi - 1).unwrap_or(0) * s_neg);
                let mut d2 = s * v_hi;
                let tail_sign: i8 = limb_max_entry_lt(Some(root), c0)
                    .map_or(0, |(_, v)| if (v * s_neg > 0) == (s > 0) { 1 } else { -1 });
                let sticky = if tail_sign > 0 {
                    "1"
                } else if tail_sign < 0 {
                    d0 -= 1;
                    "9"
                } else {
                    ""
                };
                if d0 < 0 {
                    d0 += DEC_BASE;
                    d1 -= 1;
                } else if d0 >= DEC_BASE {
                    d0 -= DEC_BASE;
                    d1 += 1;
                }
                if d1 < 0 {
                    d1 += DEC_BASE;
                    d2 -= 1;
                } else if d1 >= DEC_BASE {
                    d1 -= DEC_BASE;
                    d2 += 1;
                }
                let sign_ch = if s < 0 { "-" } else { "" };
                let exp = i64::from(c0) * 18 - 9 - if sticky.is_empty() { 0 } else { 1 };
                format!("{sign_ch}{d2}{d1:018}{d0:018}{sticky}e{exp}")
                    .parse::<f64>()
                    .ok()
            }
        }
    }
}

fn exact_abs_cmp_scaled(val: &DecVal, t_scaled: i64) -> Option<i8> {
    match val {
        DecVal::Zero => Some(-1),
        DecVal::Invalid => None,
        DecVal::One(c, v) => {
            if *c > 0 {
                Some(1)
            } else if *c < 0 {
                Some(-1)
            } else {
                Some(match v.abs().cmp(&t_scaled) {
                    std::cmp::Ordering::Less => -1,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                })
            }
        }
        DecVal::Map { root, .. } => {
            let (c_hi, raw_hi) = limb_max_entry(root);
            if c_hi > 0 {
                return Some(1);
            }
            if c_hi < 0 {
                return Some(-1);
            }
            // Every lower limb satisfies `|v| < 0.625 * DEC_BASE`, so chunks `< 0`
            // sum strictly to `< 0.625` units of chunk `0` and can never cross an
            // integer step of `t_scaled` or reverse the sign of the highest limb `< 0`.
            match raw_hi.abs().cmp(&t_scaled) {
                std::cmp::Ordering::Greater => Some(1),
                std::cmp::Ordering::Less => Some(-1),
                std::cmp::Ordering::Equal => {
                    let s_hi: i64 = if raw_hi > 0 { 1 } else { -1 };
                    let tail = limb_max_entry_lt(Some(root), 0)
                        .map_or(0, |(_, v)| if v > 0 { 1 } else { -1 });
                    Some((s_hi * tail) as i8)
                }
            }
        }
    }
}

fn exact_abs_gt_scaled(val: &DecVal, t_scaled: i64) -> Option<bool> {
    exact_abs_cmp_scaled(val, t_scaled).map(|c| c > 0)
}

fn add_half_limb(
    limbs: &mut std::collections::BTreeMap<i32, i64>,
    mut idx: i32,
    mut carry: i64,
) -> bool {
    const HALF_BASE: i64 = 1_000_000_000;
    const HALF_BOUND: i64 = 750_000_000;
    while carry != 0 {
        let old = limbs.get(&idx).copied().unwrap_or(0);
        let sum = old + carry;
        let (rem, next_carry) = if sum >= HALF_BOUND {
            if sum - HALF_BASE >= HALF_BOUND {
                (sum - 2 * HALF_BASE, 2)
            } else {
                (sum - HALF_BASE, 1)
            }
        } else if sum <= -HALF_BOUND {
            if sum + HALF_BASE <= -HALF_BOUND {
                (sum + 2 * HALF_BASE, -2)
            } else {
                (sum + HALF_BASE, -1)
            }
        } else {
            (sum, 0)
        };
        if rem == 0 {
            limbs.remove(&idx);
        } else {
            limbs.insert(idx, rem);
        }
        carry = next_carry;
        if carry != 0 {
            let Some(next) = idx.checked_add(1) else {
                return false;
            };
            idx = next;
        }
    }
    true
}

fn exact_dist_gt_scaled(dx: &DecVal, dy: &DecVal, t_scaled: i64) -> Option<bool> {
    if matches!(dx, DecVal::Invalid) || matches!(dy, DecVal::Invalid) {
        return None;
    }
    if dy.is_zero() {
        return exact_abs_gt_scaled(dx, t_scaled);
    }
    if dx.is_zero() {
        return exact_abs_gt_scaled(dy, t_scaled);
    }
    // Both components are strictly non-zero, so `|dx| >= T` or `|dy| >= T`
    // guarantees `dx^2 + dy^2 > T^2` regardless of the other axis's exponent.
    if exact_abs_cmp_scaled(dx, t_scaled)? >= 0 || exact_abs_cmp_scaled(dy, t_scaled)? >= 0 {
        return Some(true);
    }
    if let (DecVal::One(0, vx), DecVal::One(0, vy)) = (dx, dy) {
        let lhs = i128::from(*vx) * i128::from(*vx) + i128::from(*vy) * i128::from(*vy);
        let rhs = i128::from(t_scaled) * i128::from(t_scaled);
        return Some(lhs > rhs);
    }
    let ex = dx.to_f64()?;
    let ey = dy.to_f64()?;
    let t_f64 = (t_scaled as f64) / 1_000_000_000.0;
    let d = ex.hypot(ey);
    if d.is_finite() && (d - t_f64).abs() > 1e-12 * t_f64 {
        return Some(d > t_f64);
    }
    // Exact sparse balanced radix-10^9 square-sum comparison (`dx^2 + dy^2 - T^2 > 0`)
    // supporting arbitrary decimal exponents without a dense chunk bound.
    const HALF_BASE: i64 = 1_000_000_000;
    let extract_half_limbs = |v: &DecVal| -> Option<Vec<(i32, i64)>> {
        let mut out = Vec::new();
        let mut push_chunk = |c: i32, val: i64| -> bool {
            let Some(idx) = c.checked_mul(2) else {
                return false;
            };
            let lo = val % HALF_BASE;
            let hi = val / HALF_BASE;
            if lo != 0 {
                out.push((idx, lo));
            }
            if hi != 0 {
                let Some(idx_hi) = idx.checked_add(1) else {
                    return false;
                };
                out.push((idx_hi, hi));
            }
            true
        };
        match v {
            DecVal::One(c, val) => {
                if !push_chunk(*c, *val) {
                    return None;
                }
            }
            DecVal::Map { root, neg } => {
                let s = if *neg { -1 } else { 1 };
                let mut ok = true;
                limb_for_each_asc(root, &mut |c, val| {
                    if !push_chunk(c, val * s) {
                        ok = false;
                        return false;
                    }
                    true
                });
                if !ok {
                    return None;
                }
            }
            DecVal::Zero | DecVal::Invalid => {}
        }
        Some(out)
    };
    let hx = extract_half_limbs(dx)?;
    let hy = extract_half_limbs(dy)?;
    let mut acc = std::collections::BTreeMap::<i32, i64>::new();
    let hb = i128::from(HALF_BASE);
    let add_i128_term =
        |acc: &mut std::collections::BTreeMap<i32, i64>, mut pos: i32, mut prod: i128| -> bool {
            while prod != 0 {
                let rem = (prod % hb) as i64;
                prod /= hb;
                if rem != 0 && !add_half_limb(acc, pos, rem) {
                    return false;
                }
                if prod != 0 {
                    let Some(next) = pos.checked_add(1) else {
                        return false;
                    };
                    pos = next;
                }
            }
            true
        };
    for hs in [&hx, &hy] {
        for (i, &(ci, vi)) in hs.iter().enumerate() {
            let p_diag = i128::from(vi) * i128::from(vi);
            let pos = ci.checked_add(ci)?;
            if !add_i128_term(&mut acc, pos, p_diag) {
                return None;
            }
            for &(cj, vj) in &hs[i + 1..] {
                let p_cross = 2 * i128::from(vi) * i128::from(vj);
                let pos = ci.checked_add(cj)?;
                if !add_i128_term(&mut acc, pos, p_cross) {
                    return None;
                }
            }
        }
    }
    let neg_t2 = -(i128::from(t_scaled) * i128::from(t_scaled));
    if !add_i128_term(&mut acc, 0, neg_t2) {
        return None;
    }
    Some(acc.iter().next_back().is_some_and(|(_, &v)| v > 0))
}

/// Evaluates `hypot(dx, dy) > thresh_f64` using exact base-10 arithmetic
/// whenever `f64` coordinates remain distinguishable (`hypot > 1e-12`) and
/// neither axis collapsed a threshold-scale displacement to zero in `f64`
/// (preserving sub-ULP `f64` collapse semantics at extreme coordinates such as
/// `B = 2^58` while remaining invariant to normal `f64` coordinate rounding).
pub(crate) fn dist_gt_exact_pow10(
    dx_f64: f64,
    dy_f64: f64,
    dx_dec: Option<&DecVal>,
    dy_dec: Option<&DecVal>,
    thresh_scaled: i64,
    thresh_f64: f64,
) -> bool {
    let d_f64 = dx_f64.hypot(dy_f64);
    if d_f64.is_finite()
        && d_f64 > 1e-12
        && let (Some(ddx), Some(ddy)) = (dx_dec, dy_dec)
        && let (Some(ex), Some(ey)) = (ddx.to_f64(), ddy.to_f64())
        && (dx_f64 != 0.0 || ex.abs() < 0.5 * thresh_f64)
        && (dy_f64 != 0.0 || ey.abs() < 0.5 * thresh_f64)
        && let Some(gt) = exact_dist_gt_scaled(ddx, ddy, thresh_scaled)
    {
        return gt;
    }
    d_f64.is_finite() && d_f64 > thresh_f64
}

/// Tracks both subpath start and current exact base-10 coordinate along one
/// axis in `O(N log N)` worst-case time and `O(N log N)` worst-case space via
/// persistent structural-sharing `DecVal` (`O(1)` snapshot/restore on `M`/`Z`).
/// Evaluates endpoint coincidence via the exact IEEE-754 zero-clamped
/// equivalence `canon(X) == canon(Y)` where `canon(v) = 0` iff `|v| <= 2^-1075`.
#[derive(Clone, Debug, Default)]
pub(crate) struct AxisCoord {
    cur: DecVal,
    start: DecVal,
}

impl AxisCoord {
    pub(crate) fn cur_dec(&self) -> &DecVal {
        &self.cur
    }

    pub(crate) fn move_dec(&mut self, val: DecVal) {
        self.start = val.clone();
        self.cur = val;
    }

    pub(crate) fn move_abs(&mut self, tok: &str, f64_val: f64) {
        self.cur.set_token(tok, f64_val, START_BOUND);
        self.start = self.cur.clone();
    }

    pub(crate) fn move_rel(&mut self, tok: &str, f64_val: f64) {
        self.cur.add_token(tok, f64_val, START_BOUND);
        self.start = self.cur.clone();
    }

    pub(crate) fn set_abs(&mut self, tok: &str, f64_val: f64) {
        self.cur.set_token(tok, f64_val, START_BOUND);
    }

    pub(crate) fn set_cur(&mut self, val: DecVal) {
        self.cur = val;
    }

    pub(crate) fn cur_ptr_eq(&self, other: &Self) -> bool {
        self.cur.ptr_eq(&other.cur)
    }

    pub(crate) fn push_rel(&mut self, tok: &str, f64_val: f64) {
        self.cur.add_token(tok, f64_val, START_BOUND);
    }

    pub(crate) fn close_subpath(&mut self) {
        self.cur = self.start.clone();
    }

    /// Exact base-10 coordinate equality (`self.cur == target`) without IEEE-754
    /// zero clamping, used by preprocessing passes (`drop_empty`, `cut_points`)
    /// so float-coincident tokens carrying sub-ULP decimal precision are preserved.
    pub(crate) fn exact_dec_eq(&self, target_tok: &str, target_val: f64) -> Option<bool> {
        if !target_val.is_finite() || matches!(self.cur, DecVal::Invalid) {
            return None;
        }
        let target = DecVal::from_token(target_tok, target_val);
        if matches!(target, DecVal::Invalid) {
            return None;
        }
        if self.cur.len() > target.len().saturating_mul(2)
            || target.len() > self.cur.len().saturating_mul(2)
        {
            return Some(false);
        }
        Some(self.cur.diff(&target).is_zero())
    }

    fn exact_eq(&self, target_tok: &str, target_val: f64) -> Option<bool> {
        if !target_val.is_finite() {
            return None;
        }
        let y_is_f64_zero = target_val == 0.0;

        // Zero-allocation stack fast paths for common single-limb coordinates.
        match &self.cur {
            DecVal::Invalid => return None,
            DecVal::Zero => return Some(y_is_f64_zero),
            DecVal::One(c1, v1) if *c1 > -18 => {
                if y_is_f64_zero {
                    return Some(false);
                }
                return match parse_dec_limbs(target_tok, true)? {
                    ParsedLimbs::Zero => Some(false),
                    ParsedLimbs::One(c2, v2) => Some(*c1 == c2 && *v1 + v2 == 0),
                    ParsedLimbs::Many(neg_target) => {
                        Some(merge_sign_scaled(&[(*c1, *v1)], &neg_target, 1)? == 0)
                    }
                };
            }
            _ => {}
        }

        // Case 1: Target rounds to `0.0_f64` (`canon(Y) == 0`).
        // `canon(X) == 0` iff exact `|X| <= 2^-1075`.
        if y_is_f64_zero {
            return self.cur.abs_le_half_min_subnormal();
        }

        // Case 2: Target is non-zero in `f64` (`|Y| > 2^-1075`, so `canon(Y) = Y != 0`).
        // `canon(X) == canon(Y)` holds iff exact `X == Y`.
        let neg_target = parse_dec_limbs(target_tok, true)?;
        let t_len = neg_target.len();
        // Every limb of `self.cur` satisfies `|v| < 0.75 * DEC_BASE`, so carries
        // in `cur - target = 0` cannot propagate across chunks absent from `target`.
        // Therefore `cur == target` requires `cur.len() <= 2 * t_len`.
        if self.cur.len() > t_len.saturating_mul(2) {
            return Some(false);
        }
        let single_rhs;
        let rhs_slice: &[(i32, i64)] = match &neg_target {
            ParsedLimbs::Zero => &[],
            ParsedLimbs::One(c, v) => {
                single_rhs = [(*c, *v)];
                &single_rhs
            }
            ParsedLimbs::Many(v) => v.as_slice(),
        };
        let lhs = self.cur.to_limb_buf()?;
        Some(merge_sign_scaled(lhs.as_slice(), rhs_slice, 1)? == 0)
    }
}

/// Parses an SVG decimal token into strictly-ascending non-zero radix-`10^18`
/// limbs (shifted by `10^9`) without counting leading or trailing zeros against
/// any digit budget. Returns `None` if syntax is invalid or exponents overflow
/// `i32`.
fn parse_dec_limbs(tok: &str, negate: bool) -> Option<ParsedLimbs> {
    let mut first: Option<(i32, i64)> = None;
    let mut many: Option<Vec<(i32, i64)>> = None;
    let ok = for_each_dec_limb(tok, negate, |chunk, val| {
        if let Some(ref mut v) = many {
            v.push((chunk, val));
        } else if let Some(prev) = first {
            many = Some(vec![prev, (chunk, val)]);
        } else {
            first = Some((chunk, val));
        }
        true
    });
    if !ok {
        return None;
    }
    if let Some(mut v) = many {
        v.reverse();
        Some(ParsedLimbs::Many(v))
    } else if let Some((c, v)) = first {
        Some(ParsedLimbs::One(c, v))
    } else {
        Some(ParsedLimbs::Zero)
    }
}

/// Streams non-zero `(chunk, signed_val)` radix-`10^18` limbs (shifted by `10^9`)
/// for an SVG decimal token without counting leading or trailing zeros against
/// any digit budget. Returns `false` if syntax is invalid, exponents overflow
/// `i32`, or `emit` rejects a limb.
fn for_each_dec_limb(tok: &str, negate: bool, mut emit: impl FnMut(i32, i64) -> bool) -> bool {
    let b = tok.as_bytes();
    if b.is_empty() {
        return false;
    }
    let mut i = 0usize;
    let mut neg = negate;
    if b[i] == b'-' {
        neg = !neg;
        i += 1;
    } else if b[i] == b'+' {
        i += 1;
    }
    let mant_start = i;
    let mut dot_pos: Option<usize> = None;
    let mut any_digit = false;
    let mut has_nonzero = false;
    while i < b.len() {
        match b[i] {
            b'0' => {
                any_digit = true;
                i += 1;
            }
            b'1'..=b'9' => {
                any_digit = true;
                has_nonzero = true;
                i += 1;
            }
            b'.' if dot_pos.is_none() => {
                dot_pos = Some(i);
                i += 1;
            }
            b'e' | b'E' => break,
            _ => return false,
        }
    }
    let mant_end = i;
    if !any_digit {
        return false;
    }
    let mut exp10: i32 = 0;
    if i < b.len() {
        i += 1;
        let exp_neg = if i < b.len() && b[i] == b'-' {
            i += 1;
            true
        } else if i < b.len() && b[i] == b'+' {
            i += 1;
            false
        } else {
            false
        };
        if i >= b.len() {
            return false;
        }
        let mut e: i32 = 0;
        while i < b.len() {
            if !b[i].is_ascii_digit() {
                return false;
            }
            if has_nonzero {
                let Some(next) = e
                    .checked_mul(10)
                    .and_then(|v| v.checked_add((b[i] - b'0') as i32))
                else {
                    return false;
                };
                e = next;
            }
            i += 1;
        }
        if has_nonzero {
            let Some(signed_e) = (if exp_neg { e.checked_neg() } else { Some(e) }) else {
                return false;
            };
            exp10 = signed_e;
        }
    }
    if !has_nonzero {
        return true;
    }

    let int_end = dot_pos.unwrap_or(mant_end);
    let mut cur_chunk: Option<i32> = None;
    let mut cur_val: i64 = 0;
    for (idx, &byte) in b[mant_start..mant_end].iter().enumerate() {
        if !(b'1'..=b'9').contains(&byte) {
            continue;
        }
        let pos = mant_start + idx;
        let rel_p = if pos < int_end {
            let Ok(v) = i32::try_from(int_end - 1 - pos) else {
                return false;
            };
            v
        } else {
            let Ok(v) = i32::try_from(pos - int_end) else {
                return false;
            };
            let Some(nv) = v.checked_neg() else {
                return false;
            };
            nv
        };
        let Some(shifted) = exp10
            .checked_add(rel_p)
            .and_then(|p| p.checked_add(DEC_SHIFT))
        else {
            return false;
        };
        let chunk = shifted.div_euclid(DEC_DIGITS);
        let offset = shifted.rem_euclid(DEC_DIGITS) as usize;
        let contrib = (byte - b'0') as i64 * POW10[offset];
        if cur_chunk == Some(chunk) {
            cur_val += contrib;
        } else {
            if let Some(ch) = cur_chunk
                && !emit(ch, if neg { -cur_val } else { cur_val })
            {
                return false;
            }
            cur_chunk = Some(chunk);
            cur_val = contrib;
        }
    }
    if let Some(ch) = cur_chunk
        && !emit(ch, if neg { -cur_val } else { cur_val })
    {
        return false;
    }
    true
}

/// Maximum cubic-Bezier segments permitted for a single emitted elliptical arc
/// (`kurbo::Arc::append_iter(0.1)`). Covers full-circle radii up to `~4.2e20`
/// while preventing extreme exact-serialized radii from triggering unbounded
/// Bezier expansion in `svgtypes` / `kurbo`.
const MAX_KURBO_ARC_SEGMENTS: usize = 4_096;

#[derive(Clone, Copy, Debug)]
enum KurboArcKind {
    Coincident,
    Line(f64),
    ZeroSegments {
        underflow: bool,
    },
    Arc {
        end: [f64; 2],
        len: f64,
        over_budget: bool,
        start_dir: Option<[f64; 2]>,
        end_dir: Option<[f64; 2]>,
    },
}

/// Cursor-update and omission outcome matching `svgtypes 0.16.2` + `kurbo 0.13.2`.
#[derive(Clone, Copy, Debug)]
pub(crate) enum KurboArcStep {
    OmitUnderflow,
    DegradeToLine,
    KeepNoAdvance,
    KeepAdvance([f64; 2]),
}

#[inline]
fn sample_kurbo_ellipse(rx: f64, ry: f64, x_rotation: f64, angle: f64) -> [f64; 2] {
    let (a_sin, a_cos) = angle.sin_cos();
    let u = rx * a_cos;
    let v = ry * a_sin;
    let (r_sin, r_cos) = x_rotation.sin_cos();
    [u * r_cos - v * r_sin, u * r_sin + v * r_cos]
}

fn kurbo_arc_tangent(rx: f64, ry: f64, x_rotation: f64, angle: f64, sign: f64) -> Option<[f64; 2]> {
    let t = sample_kurbo_ellipse(rx, ry, x_rotation, angle + std::f64::consts::FRAC_PI_2);
    let dx = t[0] * sign;
    let dy = t[1] * sign;
    if !(dx.is_finite() && dy.is_finite()) {
        return None;
    }
    let scale = dx.abs().max(dy.abs());
    if scale == 0.0 {
        return None;
    }
    let nx = dx / scale;
    let ny = dy / scale;
    let len = nx.hypot(ny);
    if len > 0.0 && len.is_finite() {
        Some([nx / len, ny / len])
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArcLenMode {
    None,
    Coarse,
    Exact,
}

/// Mirrors `usvg 0.48.1` / `svgtypes 0.16.2` / `kurbo 0.13.2`
/// (`kurbo::Arc::from_svg_arc` and `Arc::append_iter(0.1)`) so length estimation,
/// consumer cursor tracking, and emitted SVG arcs agree on straight-line
/// degradation, zero-segment arcs, `sum_of_sq == 0.0` underflow, actual first
/// cubic-Bezier cursor geometry, and final cubic-Bezier endpoint coordinates.
#[allow(clippy::too_many_arguments)]
fn classify_kurbo_arc(
    x1: f64,
    y1: f64,
    rx_in: f64,
    ry_in: f64,
    rot_deg: f64,
    large_arc: bool,
    sweep: bool,
    x2: f64,
    y2: f64,
    len_mode: ArcLenMode,
) -> KurboArcKind {
    use std::f64::consts::{FRAC_PI_2, TAU};

    if x1 == x2 && y1 == y2 {
        return KurboArcKind::Coincident;
    }
    let mut rx = rx_in.abs();
    let mut ry = ry_in.abs();
    if rx <= 1e-5 || ry <= 1e-5 {
        return KurboArcKind::Line((x2 - x1).hypot(y2 - y1));
    }
    let x_rotation = rot_deg.to_radians();
    let xr = x_rotation % TAU;
    let (sin_phi, cos_phi) = xr.sin_cos();
    let hd_x = (x1 - x2) * 0.5;
    let hd_y = (y1 - y2) * 0.5;
    let hs_x = (x1 + x2) * 0.5;
    let hs_y = (y1 + y2) * 0.5;
    let px = cos_phi * hd_x + sin_phi * hd_y;
    let py = -sin_phi * hd_x + cos_phi * hd_y;
    let rf = px * px / (rx * rx) + py * py / (ry * ry);
    if rf > 1.0 {
        let scale = rf.sqrt();
        rx *= scale;
        ry *= scale;
    }
    let rxry = rx * ry;
    let rxpy = rx * py;
    let rypx = ry * px;
    let sum_of_sq = rxpy * rxpy + rypx * rypx;
    if sum_of_sq == 0.0 {
        return KurboArcKind::ZeroSegments { underflow: true };
    }
    if !sum_of_sq.is_finite() {
        return KurboArcKind::ZeroSegments { underflow: false };
    }
    let sign_coe = if large_arc == sweep { -1.0 } else { 1.0 };
    let coe = sign_coe * ((rxry * rxry - sum_of_sq) / sum_of_sq).abs().sqrt();
    let tcx = coe * rxpy / ry;
    let tcy = -coe * rypx / rx;
    let cx = cos_phi * tcx - sin_phi * tcy + hs_x;
    let cy = sin_phi * tcx + cos_phi * tcy + hs_y;
    let start_angle = ((py - tcy) / ry).atan2((px - tcx) / rx);
    let end_angle = ((-py - tcy) / ry).atan2((-px - tcx) / rx);
    let mut sweep_angle = (end_angle - start_angle) % TAU;
    if sweep && sweep_angle < 0.0 {
        sweep_angle += TAU;
    } else if !sweep && sweep_angle > 0.0 {
        sweep_angle -= TAU;
    }
    if !rx.is_finite()
        || !ry.is_finite()
        || !start_angle.is_finite()
        || !sweep_angle.is_finite()
        || sweep_angle == 0.0
    {
        return KurboArcKind::ZeroSegments { underflow: false };
    }
    let scaled_err = rx.max(ry) / 0.1;
    let n_err = (1.1163 * scaled_err).powf(1.0 / 6.0).max(3.999_999);
    let n_f = (n_err * sweep_angle.abs() * (1.0 / TAU)).ceil();
    if !n_f.is_finite() || n_f <= 0.0 {
        return KurboArcKind::ZeroSegments { underflow: false };
    }
    let over_budget = n_f > MAX_KURBO_ARC_SEGMENTS as f64;
    if over_budget {
        let len = if len_mode != ArcLenMode::None {
            sample_arc_len(rx, ry, start_angle, sweep_angle)
        } else {
            0.0
        };
        return KurboArcKind::Arc {
            end: [x2, y2],
            len,
            over_budget: true,
            start_dir: None,
            end_dir: None,
        };
    }
    let n = n_f as usize;
    if n == 0 {
        return KurboArcKind::ZeroSegments { underflow: false };
    }
    let angle_step = sweep_angle / n_f;
    let dir_sign = sweep_angle.signum();
    if len_mode == ArcLenMode::None {
        let mut angle = start_angle;
        for _ in 0..n {
            angle += angle_step;
        }
        let p3 = sample_kurbo_ellipse(rx, ry, x_rotation, angle);
        return KurboArcKind::Arc {
            end: [cx + p3[0], cy + p3[1]],
            len: 0.0,
            over_budget: false,
            start_dir: kurbo_arc_tangent(rx, ry, x_rotation, start_angle, -dir_sign),
            end_dir: kurbo_arc_tangent(rx, ry, x_rotation, angle, dir_sign),
        };
    }

    let arm_len = (4.0 / 3.0) * (0.25 * angle_step).abs().tan() * dir_sign;
    if n <= 32 {
        let mut angle0 = start_angle;
        let mut p0 = sample_kurbo_ellipse(rx, ry, x_rotation, angle0);
        let mut cur = [x1, y1];
        let mut acc_coarse = 0.0_f64;
        let mut acc_exact = ExactSum::default();
        for _ in 0..n {
            let angle1 = angle0 + angle_step;
            let t0 = sample_kurbo_ellipse(rx, ry, x_rotation, angle0 + FRAC_PI_2);
            let p3 = sample_kurbo_ellipse(rx, ry, x_rotation, angle1);
            let t1 = sample_kurbo_ellipse(rx, ry, x_rotation, angle1 + FRAC_PI_2);
            let cp1 = [
                cx + (p0[0] + arm_len * t0[0]),
                cy + (p0[1] + arm_len * t0[1]),
            ];
            let cp2 = [
                cx + (p3[0] - arm_len * t1[0]),
                cy + (p3[1] - arm_len * t1[1]),
            ];
            let cp3 = [cx + p3[0], cy + p3[1]];
            if len_mode == ArcLenMode::Exact {
                acc_exact.add(cubic_rel_arclen(
                    [cp1[0] - cur[0], cp1[1] - cur[1]],
                    [cp2[0] - cur[0], cp2[1] - cur[1]],
                    [cp3[0] - cur[0], cp3[1] - cur[1]],
                ));
            } else {
                acc_coarse += cubic_len(
                    cur[0], cur[1], cp1[0], cp1[1], cp2[0], cp2[1], cp3[0], cp3[1],
                );
            }
            angle0 = angle1;
            p0 = p3;
            cur = cp3;
        }
        let len = if len_mode == ArcLenMode::Exact {
            acc_exact.total()
        } else if acc_coarse.is_finite() {
            acc_coarse
        } else {
            0.0
        };
        return KurboArcKind::Arc {
            end: cur,
            len,
            over_budget: false,
            start_dir: kurbo_arc_tangent(rx, ry, x_rotation, start_angle, -dir_sign),
            end_dir: kurbo_arc_tangent(rx, ry, x_rotation, angle0, dir_sign),
        };
    }

    // For `32 < n <= MAX_KURBO_ARC_SEGMENTS`, evaluate segment 0 with the exact
    // consumer cubic starting at `(x1, y1)` so any `x_rotation` vs `xr` jump is
    // captured, then sample the continuous remainder `angle1..angle_end` in 32 steps.
    let angle1 = start_angle + angle_step;
    let p0 = sample_kurbo_ellipse(rx, ry, x_rotation, start_angle);
    let t0 = sample_kurbo_ellipse(rx, ry, x_rotation, start_angle + FRAC_PI_2);
    let p3_0 = sample_kurbo_ellipse(rx, ry, x_rotation, angle1);
    let t1_0 = sample_kurbo_ellipse(rx, ry, x_rotation, angle1 + FRAC_PI_2);
    let cp1_0 = [
        cx + (p0[0] + arm_len * t0[0]),
        cy + (p0[1] + arm_len * t0[1]),
    ];
    let cp2_0 = [
        cx + (p3_0[0] - arm_len * t1_0[0]),
        cy + (p3_0[1] - arm_len * t1_0[1]),
    ];
    let cp3_0 = [cx + p3_0[0], cy + p3_0[1]];
    let mut acc = if len_mode == ArcLenMode::Exact {
        cubic_rel_arclen(
            [cp1_0[0] - x1, cp1_0[1] - y1],
            [cp2_0[0] - x1, cp2_0[1] - y1],
            [cp3_0[0] - x1, cp3_0[1] - y1],
        )
    } else {
        cubic_len(
            x1, y1, cp1_0[0], cp1_0[1], cp2_0[0], cp2_0[1], cp3_0[0], cp3_0[1],
        )
    };
    let mut angle_end = angle1;
    for _ in 1..n {
        angle_end += angle_step;
    }
    let p_end = sample_kurbo_ellipse(rx, ry, x_rotation, angle_end);
    let end = [cx + p_end[0], cy + p_end[1]];
    let rem_sweep = angle_end - angle1;
    const REM_STEPS: usize = 32;
    let mut prev = cp3_0;
    for s in 1..=REM_STEPS {
        let pt = if s == REM_STEPS {
            end
        } else {
            let t = angle1 + rem_sweep * (s as f64 / REM_STEPS as f64);
            let p = sample_kurbo_ellipse(rx, ry, x_rotation, t);
            [cx + p[0], cy + p[1]]
        };
        acc += (pt[0] - prev[0]).hypot(pt[1] - prev[1]);
        prev = pt;
    }
    KurboArcKind::Arc {
        end,
        len: if acc.is_finite() {
            acc
        } else if len_mode == ArcLenMode::Exact {
            f64::INFINITY
        } else {
            0.0
        },
        over_budget: false,
        start_dir: kurbo_arc_tangent(rx, ry, x_rotation, start_angle, -dir_sign),
        end_dir: kurbo_arc_tangent(rx, ry, x_rotation, angle_end, dir_sign),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn kurbo_arc_step(
    x1: f64,
    y1: f64,
    rx: f64,
    ry: f64,
    rot_deg: f64,
    large_arc: bool,
    sweep: bool,
    x2: f64,
    y2: f64,
) -> KurboArcStep {
    match classify_kurbo_arc(
        x1,
        y1,
        rx,
        ry,
        rot_deg,
        large_arc,
        sweep,
        x2,
        y2,
        ArcLenMode::None,
    ) {
        KurboArcKind::ZeroSegments { underflow: true } => KurboArcStep::OmitUnderflow,
        KurboArcKind::ZeroSegments { underflow: false } => KurboArcStep::KeepNoAdvance,
        KurboArcKind::Coincident | KurboArcKind::Line(_) => KurboArcStep::KeepAdvance([x2, y2]),
        KurboArcKind::Arc {
            over_budget: true, ..
        } => KurboArcStep::DegradeToLine,
        KurboArcKind::Arc {
            end,
            over_budget: false,
            ..
        } => KurboArcStep::KeepAdvance(end),
    }
}

/// Advances consumer and nominal cursors across an absolute `A ...` command
/// slice using `kurbo_arc_step`, matching `svgtypes 0.16.2` + `kurbo 0.13.2`
/// (including packed 1-char SVG arc flags). Returns `([NaN; 2], [NaN; 2])`
/// whenever the cursor is unknown, malformed, any arc degrades
/// (`DegradeToLine`), or `has_geo_scale` is true on a non-zero-radius arc
/// (whose `kurbo` classification can change under `gx`/`gy` animation scaling),
/// so downstream pruning conservatively keeps subsequent positioning lines.
pub(crate) fn advance_arc_cmd_cursor(
    mut cx: f64,
    mut cy: f64,
    cmd_str: &str,
    has_geo_scale: bool,
) -> ([f64; 2], [f64; 2]) {
    if !cx.is_finite() || !cy.is_finite() {
        return ([f64::NAN, f64::NAN], [f64::NAN, f64::NAN]);
    }
    let tokens = tokenize(cmd_str);
    if !matches!(tokens.first(), Some(Token::Cmd(b'A'))) {
        return ([f64::NAN, f64::NAN], [f64::NAN, f64::NAN]);
    }
    let mut i = 1usize;
    let mut pending: Option<&str> = None;
    let mut groups = 0usize;
    let mut nx = f64::NAN;
    let mut ny = f64::NAN;
    while i < tokens.len() || pending.is_some() {
        let mut a = [0.0_f64; 7];
        for (slot_idx, slot) in a.iter_mut().enumerate() {
            let s = if let Some(rest) = pending.take() {
                rest
            } else if i < tokens.len() {
                match tokens[i] {
                    Token::Num(num_s) => {
                        i += 1;
                        num_s
                    }
                    Token::Cmd(_) => return ([f64::NAN, f64::NAN], [f64::NAN, f64::NAN]),
                }
            } else {
                return ([f64::NAN, f64::NAN], [f64::NAN, f64::NAN]);
            };
            if slot_idx == 3 || slot_idx == 4 {
                let bytes = s.as_bytes();
                if bytes.is_empty() || !matches!(bytes[0], b'0' | b'1') {
                    return ([f64::NAN, f64::NAN], [f64::NAN, f64::NAN]);
                }
                *slot = if bytes[0] == b'1' { 1.0 } else { 0.0 };
                if bytes.len() > 1 {
                    pending = Some(&s[1..]);
                }
            } else if let Ok(v) = s.parse::<f64>() {
                *slot = v;
            } else {
                return ([f64::NAN, f64::NAN], [f64::NAN, f64::NAN]);
            }
        }
        groups += 1;
        nx = a[5];
        ny = a[6];
        if has_geo_scale && a[0] != 0.0 && a[1] != 0.0 {
            return ([f64::NAN, f64::NAN], [f64::NAN, f64::NAN]);
        }
        match kurbo_arc_step(
            cx,
            cy,
            a[0],
            a[1],
            a[2],
            a[3] != 0.0,
            a[4] != 0.0,
            a[5],
            a[6],
        ) {
            KurboArcStep::KeepAdvance(end) => {
                cx = end[0];
                cy = end[1];
            }
            KurboArcStep::KeepNoAdvance | KurboArcStep::OmitUnderflow => {}
            KurboArcStep::DegradeToLine => return ([f64::NAN, f64::NAN], [f64::NAN, f64::NAN]),
        }
    }
    if groups == 0 {
        ([f64::NAN, f64::NAN], [f64::NAN, f64::NAN])
    } else {
        ([cx, cy], [nx, ny])
    }
}

fn thresh_scaled_for(min_dist: f64) -> Option<i64> {
    if min_dist == 1e-3 {
        Some(1_000_000)
    } else if min_dist == 1e-4 {
        Some(100_000)
    } else {
        None
    }
}

fn poly_tangent(
    pts: &[[f64; 2]],
    dec_pts: Option<&[[DecVal; 2]]>,
    from_end: bool,
    min_dist: f64,
) -> Option<[f64; 2]> {
    if !pts.iter().all(|pt| pt[0].is_finite() && pt[1].is_finite()) {
        return None;
    }
    let n = pts.len();
    if n < 2 {
        return None;
    }
    let end_i = if from_end { n - 1 } else { 0 };
    let p = pts[end_i];
    let t_scaled = thresh_scaled_for(min_dist);
    let mut picked = None;
    for step in 1..n {
        let idx = if from_end { n - 1 - step } else { step };
        let q = pts[idx];
        let distinct = if let (Some(dp), Some(ts)) = (dec_pts, t_scaled) {
            let ddx = dp[idx][0].diff(&dp[end_i][0]);
            let ddy = dp[idx][1].diff(&dp[end_i][1]);
            dist_gt_exact_pow10(
                q[0] - p[0],
                q[1] - p[1],
                Some(&ddx),
                Some(&ddy),
                ts,
                min_dist,
            )
        } else {
            let d = (p[0] - q[0]).hypot(p[1] - q[1]);
            d.is_finite() && d > min_dist
        };
        if distinct {
            picked = Some(q);
            break;
        }
    }
    let q = picked?;
    let dx = p[0] - q[0];
    let dy = p[1] - q[1];
    let len = dx.hypot(dy);
    if len > 1e-12 && len.is_finite() {
        Some([dx / len, dy / len])
    } else {
        None
    }
}

#[derive(Clone, Default)]
struct ExactSum {
    exp: Vec<f64>,
    overflow: bool,
}

impl ExactSum {
    fn add(&mut self, x: f64) {
        if self.overflow || x == 0.0 {
            return;
        }
        if !x.is_finite() {
            self.overflow = true;
            return;
        }
        let mut q = x;
        let mut out = 0usize;
        for i in 0..self.exp.len() {
            let (s, e) = two_sum(q, self.exp[i]);
            if !s.is_finite() {
                self.overflow = true;
                return;
            }
            q = s;
            if e != 0.0 {
                self.exp[out] = e;
                out += 1;
            }
        }
        self.exp.truncate(out);
        if q != 0.0 {
            self.exp.push(q);
        }
    }

    fn total(&self) -> f64 {
        if self.overflow {
            return f64::INFINITY;
        }
        let mut acc = 0.0_f64;
        for &v in &self.exp {
            acc += v;
        }
        acc
    }

    fn total_with(&self, a: f64, b: f64) -> f64 {
        if self.overflow || !a.is_finite() || !b.is_finite() {
            return f64::INFINITY;
        }
        if self.exp.is_empty() {
            return a + b;
        }
        let mut tmp = self.clone();
        tmp.add(a);
        tmp.add(b);
        tmp.total()
    }
}

const MAX_RAT_BITS: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
struct BigUint {
    limbs: Vec<u32>,
}

impl BigUint {
    fn zero() -> Self {
        Self { limbs: Vec::new() }
    }

    fn from_u64(v: u64) -> Self {
        if v == 0 {
            Self::zero()
        } else if v <= u64::from(u32::MAX) {
            Self {
                limbs: vec![v as u32],
            }
        } else {
            Self {
                limbs: vec![v as u32, (v >> 32) as u32],
            }
        }
    }

    fn is_zero(&self) -> bool {
        self.limbs.is_empty()
    }

    fn trim(&mut self) {
        while self.limbs.last() == Some(&0) {
            self.limbs.pop();
        }
    }

    fn bit_len(&self) -> usize {
        let Some(&hi) = self.limbs.last() else {
            return 0;
        };
        (self.limbs.len() - 1) * 32 + (32 - hi.leading_zeros() as usize)
    }

    fn trailing_zeros(&self) -> usize {
        for (i, &w) in self.limbs.iter().enumerate() {
            if w != 0 {
                return i * 32 + w.trailing_zeros() as usize;
            }
        }
        0
    }

    fn get_bit(&self, bit: usize) -> bool {
        let w = bit / 32;
        w < self.limbs.len() && ((self.limbs[w] >> (bit % 32)) & 1) != 0
    }

    fn set_bit(&mut self, bit: usize) {
        let w = bit / 32;
        if w >= self.limbs.len() {
            self.limbs.resize(w + 1, 0);
        }
        self.limbs[w] |= 1u32 << (bit % 32);
    }

    fn to_u64(&self) -> u64 {
        let lo = u64::from(self.limbs.first().copied().unwrap_or(0));
        let hi = u64::from(self.limbs.get(1).copied().unwrap_or(0));
        lo | (hi << 32)
    }

    fn cmp_mag(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        match self.limbs.len().cmp(&other.limbs.len()) {
            Ordering::Equal => {
                for (&a, &b) in self.limbs.iter().rev().zip(other.limbs.iter().rev()) {
                    let ord = a.cmp(&b);
                    if ord != Ordering::Equal {
                        return ord;
                    }
                }
                Ordering::Equal
            }
            ord => ord,
        }
    }

    fn add(&self, other: &Self) -> Self {
        let n = self.limbs.len().max(other.limbs.len());
        let mut out = Vec::with_capacity(n + 1);
        let mut carry = 0u64;
        for i in 0..n {
            let a = u64::from(self.limbs.get(i).copied().unwrap_or(0));
            let b = u64::from(other.limbs.get(i).copied().unwrap_or(0));
            let s = a + b + carry;
            out.push(s as u32);
            carry = s >> 32;
        }
        if carry != 0 {
            out.push(carry as u32);
        }
        Self { limbs: out }
    }

    fn sub(&self, other: &Self) -> Self {
        let mut out = Vec::with_capacity(self.limbs.len());
        let mut borrow = 0i64;
        for i in 0..self.limbs.len() {
            let a = i64::from(self.limbs[i]);
            let b = i64::from(other.limbs.get(i).copied().unwrap_or(0));
            let mut d = a - b - borrow;
            if d < 0 {
                d += 1i64 << 32;
                borrow = 1;
            } else {
                borrow = 0;
            }
            out.push(d as u32);
        }
        let mut res = Self { limbs: out };
        res.trim();
        res
    }

    fn mul_u32(&self, m: u32) -> Self {
        if m == 0 || self.is_zero() {
            return Self::zero();
        }
        let mut out = Vec::with_capacity(self.limbs.len() + 1);
        let mut carry = 0u64;
        let m64 = u64::from(m);
        for &w in &self.limbs {
            let p = u64::from(w) * m64 + carry;
            out.push(p as u32);
            carry = p >> 32;
        }
        if carry != 0 {
            out.push(carry as u32);
        }
        Self { limbs: out }
    }

    fn mul_u64(&self, m: u64) -> Self {
        if m == 0 || self.is_zero() {
            return Self::zero();
        }
        if m <= u64::from(u32::MAX) {
            return self.mul_u32(m as u32);
        }
        self.mul(&Self::from_u64(m))
    }

    fn mul(&self, other: &Self) -> Self {
        if self.is_zero() || other.is_zero() {
            return Self::zero();
        }
        let mut out = vec![0u32; self.limbs.len() + other.limbs.len()];
        for (i, &a) in self.limbs.iter().enumerate() {
            let a64 = u64::from(a);
            let mut carry = 0u64;
            for (j, &b) in other.limbs.iter().enumerate() {
                let p = a64 * u64::from(b) + u64::from(out[i + j]) + carry;
                out[i + j] = p as u32;
                carry = p >> 32;
            }
            if carry != 0 {
                out[i + other.limbs.len()] = carry as u32;
            }
        }
        let mut res = Self { limbs: out };
        res.trim();
        res
    }

    fn shl(&self, bits: usize) -> Self {
        if self.is_zero() || bits == 0 {
            return self.clone();
        }
        let ws = bits / 32;
        let bs = bits % 32;
        let mut out = vec![0u32; ws + self.limbs.len() + usize::from(bs != 0)];
        if bs == 0 {
            out[ws..ws + self.limbs.len()].copy_from_slice(&self.limbs);
        } else {
            let mut carry = 0u32;
            for (i, &w) in self.limbs.iter().enumerate() {
                out[ws + i] = (w << bs) | carry;
                carry = w >> (32 - bs);
            }
            if carry != 0 {
                out[ws + self.limbs.len()] = carry;
            }
        }
        let mut res = Self { limbs: out };
        res.trim();
        res
    }

    fn shr(&self, bits: usize) -> Self {
        if self.is_zero() || bits == 0 {
            return self.clone();
        }
        let ws = bits / 32;
        if ws >= self.limbs.len() {
            return Self::zero();
        }
        let bs = bits % 32;
        let mut out = Vec::with_capacity(self.limbs.len() - ws);
        if bs == 0 {
            out.extend_from_slice(&self.limbs[ws..]);
        } else {
            for i in ws..self.limbs.len() {
                let lo = self.limbs[i] >> bs;
                let hi = self
                    .limbs
                    .get(i + 1)
                    .copied()
                    .unwrap_or(0)
                    .wrapping_shl((32 - bs) as u32);
                out.push(lo | hi);
            }
        }
        let mut res = Self { limbs: out };
        res.trim();
        res
    }

    fn div_rem(&self, d: &Self) -> (Self, Self) {
        use std::cmp::Ordering;
        debug_assert!(!d.is_zero());
        match self.cmp_mag(d) {
            Ordering::Less => return (Self::zero(), self.clone()),
            Ordering::Equal => return (Self::from_u64(1), Self::zero()),
            Ordering::Greater => {}
        }
        let mut q = Self::zero();
        let mut r = Self::zero();
        for bit in (0..self.bit_len()).rev() {
            r = r.shl(1);
            if self.get_bit(bit) {
                if r.limbs.is_empty() {
                    r.limbs.push(1);
                } else {
                    r.limbs[0] |= 1;
                }
            }
            if r.cmp_mag(d) != Ordering::Less {
                r = r.sub(d);
                q.set_bit(bit);
            }
        }
        q.trim();
        r.trim();
        (q, r)
    }

    fn gcd(mut a: Self, mut b: Self) -> Self {
        use std::cmp::Ordering;
        if a.is_zero() {
            return b;
        }
        if b.is_zero() {
            return a;
        }
        let shift = a.trailing_zeros().min(b.trailing_zeros());
        a = a.shr(a.trailing_zeros());
        loop {
            b = b.shr(b.trailing_zeros());
            if a.cmp_mag(&b) == Ordering::Greater {
                std::mem::swap(&mut a, &mut b);
            }
            b = b.sub(&a);
            if b.is_zero() {
                return a.shl(shift);
            }
        }
    }

    fn isqrt(&self) -> Self {
        use std::cmp::Ordering;
        if self.is_zero() {
            return Self::zero();
        }
        let half_bits = self.bit_len().div_ceil(2);
        let mut x = Self::zero();
        x.set_bit(half_bits);
        loop {
            let (q, _) = self.div_rem(&x);
            let next = x.add(&q).shr(1);
            if next.cmp_mag(&x) != Ordering::Less {
                return x;
            }
            x = next;
        }
    }

    fn mul_pow10(&self, mut n: u32) -> Self {
        let mut acc = self.clone();
        while n >= 9 {
            acc = acc.mul_u32(1_000_000_000);
            n -= 9;
        }
        if n > 0 {
            acc = acc.mul_u32(10u32.pow(n));
        }
        acc
    }

    fn mul_pow5(&self, mut n: u32) -> Self {
        let mut acc = self.clone();
        while n >= 13 {
            acc = acc.mul_u32(1_220_703_125);
            n -= 13;
        }
        if n > 0 {
            acc = acc.mul_u32(5u32.pow(n));
        }
        acc
    }

    fn div_rem_u32(&self, d: u32) -> (Self, u32) {
        debug_assert!(d != 0);
        if self.is_zero() {
            return (Self::zero(), 0);
        }
        let d64 = u64::from(d);
        let mut out = vec![0u32; self.limbs.len()];
        let mut rem = 0u64;
        for i in (0..self.limbs.len()).rev() {
            let cur = (rem << 32) | u64::from(self.limbs[i]);
            out[i] = (cur / d64) as u32;
            rem = cur % d64;
        }
        let mut q = Self { limbs: out };
        q.trim();
        (q, rem as u32)
    }
}

fn biguint_to_base18_limbs(v: &BigUint) -> Option<Vec<(i32, u64)>> {
    let mut rem = v.clone();
    let mut chunk = 0i32;
    let mut out = Vec::new();
    while !rem.is_zero() {
        let (q1, r1) = rem.div_rem_u32(1_000_000_000);
        let (q2, r2) = q1.div_rem_u32(1_000_000_000);
        let digit = u64::from(r2) * 1_000_000_000 + u64::from(r1);
        if digit != 0 {
            out.push((chunk, digit));
        }
        rem = q2;
        if !rem.is_zero() {
            chunk = chunk.checked_add(1)?;
        }
    }
    Some(out)
}

fn biguint_to_dec(v: &BigUint) -> Option<DecVal> {
    let limbs = biguint_to_base18_limbs(v)?;
    let mut out = DecVal::Zero;
    for (chunk, digit) in limbs {
        out.add_limb(chunk, digit as i64, START_BOUND);
        if matches!(out, DecVal::Invalid) {
            return None;
        }
    }
    Some(out)
}

fn f64_to_exact_base18_limbs(v: f64) -> Option<Vec<(i32, u64)>> {
    if !(v.is_finite() && v >= 0.0) {
        return None;
    }
    if v == 0.0 {
        return Some(Vec::new());
    }
    let bits = v.to_bits();
    let exp_bits = ((bits >> 52) & 0x7ff) as i32;
    let frac = bits & ((1u64 << 52) - 1);
    let (mant, mut exp2) = if exp_bits == 0 {
        (frac, -1074i32)
    } else {
        ((1u64 << 52) | frac, exp_bits - 1023 - 52)
    };
    let tz = mant.trailing_zeros() as i32;
    let m = mant >> tz;
    exp2 += tz;
    if exp2.abs() > 256 {
        return None;
    }
    let (d_val, pow10) = if exp2 >= 0 {
        (BigUint::from_u64(m).shl(exp2 as usize), 0i32)
    } else {
        let k = (-exp2) as u32;
        (BigUint::from_u64(m).mul_pow5(k), -(k as i32))
    };
    let mut chunk = pow10.div_euclid(18);
    let rem10 = pow10.rem_euclid(18) as u32;
    let mut rem = d_val.mul_pow10(rem10);
    let mut out = Vec::new();
    while !rem.is_zero() {
        let (q1, r1) = rem.div_rem_u32(1_000_000_000);
        let (q2, r2) = q1.div_rem_u32(1_000_000_000);
        let digit = u64::from(r2) * 1_000_000_000 + u64::from(r1);
        if digit != 0 {
            out.push((chunk, digit));
        }
        rem = q2;
        if !rem.is_zero() {
            chunk = chunk.checked_add(1)?;
        }
    }
    Some(out)
}

fn dec_scaled_cmp_1e4(d: &DecVal, scale: f64) -> Option<std::cmp::Ordering> {
    let mut diff = DecVal::Zero;
    if !diff.add_scaled_f64(&d.abs_val(), scale) {
        return None;
    }
    diff.add_limb(0, -100_000, START_BOUND);
    Some(diff.sign()?.cmp(&0))
}

fn exact_axes_cmp_1e4(
    dec_x: &DecVal,
    rat_x: &Option<ExactRat>,
    scale_ax: f64,
    dec_y: &DecVal,
    rat_y: &Option<ExactRat>,
    scale_ay: f64,
) -> Option<std::cmp::Ordering> {
    use std::cmp::Ordering;
    let mut diff = DecVal::Zero;
    if !diff.add_scaled_f64(dec_x, scale_ax) || !diff.add_scaled_f64(dec_y, scale_ay) {
        return None;
    }
    diff.add_limb(0, -100_000, START_BOUND);
    let diff_s = diff.sign()?;
    let rat_x_scaled = match rat_x {
        Some(r) if scale_ax > 0.0 && !r.num.is_zero() => {
            if scale_ax == 1.0 {
                Some(r.clone())
            } else {
                Some(r.mul(&ExactRat::from_f64(scale_ax)?)?)
            }
        }
        _ => None,
    };
    let rat_y_scaled = match rat_y {
        Some(r) if scale_ay > 0.0 && !r.num.is_zero() => {
            if scale_ay == 1.0 {
                Some(r.clone())
            } else {
                Some(r.mul(&ExactRat::from_f64(scale_ay)?)?)
            }
        }
        _ => None,
    };
    let rat_sum = match (rat_x_scaled, rat_y_scaled) {
        (None, None) => return Some(diff_s.cmp(&0)),
        (Some(rx), None) => rx,
        (None, Some(ry)) => ry,
        (Some(rx), Some(ry)) => rx.add(&ry)?,
    };
    if diff_s >= 0 {
        return Some(Ordering::Greater);
    }
    let neg_diff = diff.negated();
    let num_dec = biguint_to_dec(&rat_sum.num.mul_pow10(9))?;
    let den_limbs = biguint_to_base18_limbs(&rat_sum.den)?;
    let mut den_diff = DecVal::Zero;
    if !den_diff.add_scaled_base18_limbs(&neg_diff, &den_limbs) {
        return None;
    }
    Some(num_dec.diff(&den_diff).sign()?.cmp(&0))
}

#[derive(Clone, Debug)]
struct BigInt {
    neg: bool,
    mag: BigUint,
}

impl BigInt {
    fn zero() -> Self {
        Self {
            neg: false,
            mag: BigUint::zero(),
        }
    }

    fn from_i64(v: i64) -> Self {
        if v == 0 {
            Self::zero()
        } else {
            Self {
                neg: v < 0,
                mag: BigUint::from_u64(v.unsigned_abs()),
            }
        }
    }

    fn is_zero(&self) -> bool {
        self.mag.is_zero()
    }

    fn sign(&self) -> i8 {
        if self.mag.is_zero() {
            0
        } else if self.neg {
            -1
        } else {
            1
        }
    }

    fn neg(&self) -> Self {
        Self {
            neg: !self.mag.is_zero() && !self.neg,
            mag: self.mag.clone(),
        }
    }

    fn add(&self, other: &Self) -> Self {
        use std::cmp::Ordering;
        if self.neg == other.neg {
            let mag = self.mag.add(&other.mag);
            Self {
                neg: !mag.is_zero() && self.neg,
                mag,
            }
        } else {
            match self.mag.cmp_mag(&other.mag) {
                Ordering::Equal => Self::zero(),
                Ordering::Greater => Self {
                    neg: self.neg,
                    mag: self.mag.sub(&other.mag),
                },
                Ordering::Less => Self {
                    neg: other.neg,
                    mag: other.mag.sub(&self.mag),
                },
            }
        }
    }

    fn sub(&self, other: &Self) -> Self {
        self.add(&other.neg())
    }

    fn mul(&self, other: &Self) -> Self {
        let mag = self.mag.mul(&other.mag);
        Self {
            neg: !mag.is_zero() && (self.neg != other.neg),
            mag,
        }
    }

    fn mul_i64(&self, m: i64) -> Self {
        if m == 0 || self.is_zero() {
            return Self::zero();
        }
        let mag = self.mag.mul_u64(m.unsigned_abs());
        Self {
            neg: !mag.is_zero() && (self.neg != (m < 0)),
            mag,
        }
    }
}

#[derive(Clone, Debug)]
struct ExactRat {
    num: BigUint,
    den: BigUint,
}

impl ExactRat {
    fn zero() -> Self {
        Self {
            num: BigUint::zero(),
            den: BigUint::from_u64(1),
        }
    }

    fn from_reduced(num: BigUint, den: BigUint) -> Option<Self> {
        if den.is_zero() {
            return None;
        }
        if num.is_zero() {
            return Some(Self::zero());
        }
        let g = BigUint::gcd(num.clone(), den.clone());
        let (n, _) = num.div_rem(&g);
        let (d, _) = den.div_rem(&g);
        if n.bit_len() > MAX_RAT_BITS || d.bit_len() > MAX_RAT_BITS {
            return None;
        }
        Some(Self { num: n, den: d })
    }

    fn from_f64(v: f64) -> Option<Self> {
        if !(v.is_finite() && v >= 0.0) {
            return None;
        }
        if v == 0.0 {
            return Some(Self::zero());
        }
        let bits = v.to_bits();
        let exp_bits = ((bits >> 52) & 0x7ff) as i32;
        let frac = bits & ((1u64 << 52) - 1);
        let (mant, mut exp2) = if exp_bits == 0 {
            (frac, -1074i32)
        } else {
            ((1u64 << 52) | frac, exp_bits - 1023 - 52)
        };
        let tz = mant.trailing_zeros() as i32;
        let m = mant >> tz;
        exp2 += tz;
        if exp2.abs() > 256 {
            return None;
        }
        let (num, den) = if exp2 >= 0 {
            (
                BigUint::from_u64(m).shl(exp2 as usize),
                BigUint::from_u64(1),
            )
        } else {
            (
                BigUint::from_u64(m),
                BigUint::from_u64(1).shl((-exp2) as usize),
            )
        };
        Self::from_reduced(num, den)
    }

    fn from_scaled(mut num: BigUint, mut den: BigUint, pow10_exp: i32) -> Option<Self> {
        if pow10_exp.abs() > 200 {
            return None;
        }
        if pow10_exp > 0 {
            num = num.mul_pow10(pow10_exp as u32);
        } else if pow10_exp < 0 {
            den = den.mul_pow10((-pow10_exp) as u32);
        }
        Self::from_reduced(num, den)
    }

    fn from_dec_abs(v: &DecVal) -> Option<Self> {
        if v.is_zero() {
            return Some(Self::zero());
        }
        let (lo, hi) = v.chunk_bounds()?;
        if hi - lo > 8 || lo < -10 || hi > 10 {
            return None;
        }
        let bi = dec_to_scaled_bigint(v, lo)?;
        let exp = lo.checked_mul(18)?.checked_sub(9)?;
        Self::from_scaled(bi.mag, BigUint::from_u64(1), exp)
    }

    /// Returns `(lower_bound, upper_bound, has_pos_tail)` for a non-negative
    /// `DecVal` within `hi <= 10`. When all limbs fit inside the exact rational
    /// budget, `lower_bound == upper_bound == v` and `has_pos_tail == false`.
    /// When lower limbs extend below `cut = (hi - 8).max(-10)`, splits the
    /// persistent AVL tree in `O(log K)` time to bracket `v` strictly between
    /// `lower_bound` and `upper_bound` (`has_pos_tail == true`).
    fn from_dec_abs_bounds(v: &DecVal) -> Option<(Self, Option<Self>, bool)> {
        if v.is_zero() {
            let z = Self::zero();
            return Some((z.clone(), Some(z), false));
        }
        if v.sign()? < 0 {
            return None;
        }
        let (lo, hi) = v.chunk_bounds()?;
        if hi > 10 {
            return None;
        }
        if hi < -10 {
            let ub = Self::from_scaled(BigUint::from_u64(1), BigUint::from_u64(1), -189);
            return Some((Self::zero(), ub, true));
        }
        if lo >= -10 && hi - lo <= 8 {
            let r = Self::from_dec_abs(v)?;
            return Some((r.clone(), Some(r), false));
        }
        let cut = (hi - 8).max(-10);
        let DecVal::Map { root, neg } = v else {
            return None;
        };
        let (low_tree, eq_val, hi_tree) = limb_split(Some(root), cut);
        let low_node = low_tree.as_ref()?;
        let (_, low_raw) = limb_max_entry(low_node);
        let s = if *neg { -1 } else { 1 };
        let low_neg = (low_raw * s) < 0;
        let mut acc = match eq_val {
            Some(ev) => BigInt::from_i64(ev * s),
            None => BigInt::zero(),
        };
        let mut ok = true;
        if let Some(ref hn) = hi_tree {
            limb_for_each_asc(hn, &mut |c, val| {
                let Some(shift) = c.checked_sub(cut) else {
                    ok = false;
                    return false;
                };
                if !(0..=10).contains(&shift) {
                    ok = false;
                    return false;
                }
                let mut term = BigInt::from_i64(val * s);
                if shift > 0 {
                    term.mag = term.mag.mul_pow10((shift as u32) * 18);
                }
                acc = acc.add(&term);
                true
            });
        }
        if !ok || acc.sign() <= 0 {
            return None;
        }
        let one = BigUint::from_u64(1);
        let (lb_mag, ub_mag) = if low_neg {
            (acc.mag.sub(&one), acc.mag)
        } else {
            let ub = acc.mag.add(&one);
            (acc.mag, ub)
        };
        let exp = cut.checked_mul(18)?.checked_sub(9)?;
        let lb = Self::from_scaled(lb_mag, BigUint::from_u64(1), exp)?;
        let ub = Self::from_scaled(ub_mag, BigUint::from_u64(1), exp);
        Some((lb, ub, true))
    }

    fn add(&self, other: &Self) -> Option<Self> {
        if self.num.is_zero() {
            return Some(other.clone());
        }
        if other.num.is_zero() {
            return Some(self.clone());
        }
        let n = self.num.mul(&other.den).add(&other.num.mul(&self.den));
        let d = self.den.mul(&other.den);
        Self::from_reduced(n, d)
    }

    fn mul(&self, other: &Self) -> Option<Self> {
        if self.num.is_zero() || other.num.is_zero() {
            return Some(Self::zero());
        }
        let n = self.num.mul(&other.num);
        let d = self.den.mul(&other.den);
        Self::from_reduced(n, d)
    }

    fn cmp_1e4(&self) -> std::cmp::Ordering {
        self.num.mul_u32(10_000).cmp_mag(&self.den)
    }

    fn gt_1e4(&self) -> bool {
        self.cmp_1e4() == std::cmp::Ordering::Greater
    }

    fn to_f64(&self) -> f64 {
        use std::cmp::Ordering;
        if self.num.is_zero() {
            return 0.0;
        }
        let nb = self.num.bit_len() as i32;
        let db = self.den.bit_len() as i32;
        let mut e = nb - db;
        let less = if e >= 0 {
            self.num.cmp_mag(&self.den.shl(e as usize)) == Ordering::Less
        } else {
            self.num.shl((-e) as usize).cmp_mag(&self.den) == Ordering::Less
        };
        if less {
            e -= 1;
        }
        if e > 1023 {
            return f64::INFINITY;
        }
        if e < -1075 {
            return 0.0;
        }
        let shift = if e >= -1022 { 52 - e } else { 1074 };
        let (q_big, rem, d_eff) = if shift >= 0 {
            let (q, r) = self.num.shl(shift as usize).div_rem(&self.den);
            (q, r, self.den.clone())
        } else {
            let d_sh = self.den.shl((-shift) as usize);
            let (q, r) = self.num.div_rem(&d_sh);
            (q, r, d_sh)
        };
        let mut q = q_big.to_u64();
        let twice_rem = rem.shl(1);
        match twice_rem.cmp_mag(&d_eff) {
            Ordering::Greater => q += 1,
            Ordering::Equal if (q & 1) == 1 => q += 1,
            _ => {}
        }
        if e < -1022 {
            if q == (1u64 << 52) {
                f64::from_bits(1u64 << 52)
            } else {
                f64::from_bits(q)
            }
        } else {
            if q == (1u64 << 53) {
                q >>= 1;
                e += 1;
            }
            if e > 1023 {
                return f64::INFINITY;
            }
            let exp_bits = ((e + 1023) as u64) << 52;
            let mant_bits = q & ((1u64 << 52) - 1);
            f64::from_bits(exp_bits | mant_bits)
        }
    }
}

fn dec_to_scaled_bigint(v: &DecVal, c_min: i32) -> Option<BigInt> {
    match v {
        DecVal::Zero => Some(BigInt::zero()),
        DecVal::Invalid => None,
        DecVal::One(c, val) => {
            let shift = (*c).checked_sub(c_min)?;
            if !(0..=10).contains(&shift) {
                return None;
            }
            let mut bi = BigInt::from_i64(*val);
            if shift > 0 {
                bi.mag = bi.mag.mul_pow10((shift as u32) * 18);
            }
            Some(bi)
        }
        DecVal::Map { root, neg } => {
            let s = if *neg { -1 } else { 1 };
            let mut acc = BigInt::zero();
            let mut ok = true;
            limb_for_each_asc(root, &mut |c, val| {
                let Some(shift) = c.checked_sub(c_min) else {
                    ok = false;
                    return false;
                };
                if !(0..=10).contains(&shift) {
                    ok = false;
                    return false;
                }
                let mut term = BigInt::from_i64(val * s);
                if shift > 0 {
                    term.mag = term.mag.mul_pow10((shift as u32) * 18);
                }
                acc = acc.add(&term);
                true
            });
            ok.then_some(acc)
        }
    }
}

enum Exact1dCurve {
    Monotone,
    Rat(ExactRat),
    IrrationalFoldback,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AxisMonoState {
    ProvenMonotone,
    ProvenNonMonotone,
    Unknown,
}

/// Computes the exact rational total variation of a 1D quadratic or cubic
/// Bézier curve with exact base-10 control points `cp_ds` and endpoint `end_d`
/// whenever its turning points are rational (always true for quadratics, and
/// true for cubics with `A == 0`, `Δ <= 0`, or perfect-square `Δ`).
fn exact_1d_curve_variation(cp_ds: &[DecVal], end_d: &DecVal) -> Option<Exact1dCurve> {
    let mut lo = i32::MAX;
    let mut hi = i32::MIN;
    let mut any_nz = false;
    for d in cp_ds.iter().chain(std::iter::once(end_d)) {
        if d.is_zero() {
            continue;
        }
        let (d_lo, d_hi) = d.chunk_bounds()?;
        lo = lo.min(d_lo);
        hi = hi.max(d_hi);
        any_nz = true;
    }
    if !any_nz {
        return Some(Exact1dCurve::Monotone);
    }
    if hi - lo > 8 || lo < -10 || hi > 10 {
        return None;
    }
    let exp = lo.checked_mul(18)?.checked_sub(9)?;
    match cp_ds {
        [c1] => {
            let p1 = dec_to_scaled_bigint(c1, lo)?;
            let p2 = dec_to_scaled_bigint(end_d, lo)?;
            let v = p2.sub(&p1);
            if p1.sign() * v.sign() >= 0 {
                return Some(Exact1dCurve::Monotone);
            }
            let a = p1.mag;
            let b = v.mag;
            let num = a.mul(&a).add(&b.mul(&b));
            let den = a.add(&b);
            ExactRat::from_scaled(num, den, exp).map(Exact1dCurve::Rat)
        }
        [c1, c2] => {
            let p1 = dec_to_scaled_bigint(c1, lo)?;
            let p2 = dec_to_scaled_bigint(c2, lo)?;
            let p3 = dec_to_scaled_bigint(end_d, lo)?;
            let a = p3.sub(&p2.mul_i64(3)).add(&p1.mul_i64(3));
            let b_c = p2.sub(&p1.mul_i64(2));
            let c = p1;
            let mut roots: Vec<(BigInt, BigInt)> = Vec::new();
            let push_interior =
                |mut num: BigInt, mut den: BigInt, roots: &mut Vec<(BigInt, BigInt)>| {
                    if den.is_zero() {
                        return;
                    }
                    if den.neg {
                        num = num.neg();
                        den = den.neg();
                    }
                    if !num.neg
                        && !num.is_zero()
                        && num.mag.cmp_mag(&den.mag) == std::cmp::Ordering::Less
                    {
                        let g = BigUint::gcd(num.mag.clone(), den.mag.clone());
                        let (n_mag, _) = num.mag.div_rem(&g);
                        let (d_mag, _) = den.mag.div_rem(&g);
                        roots.push((
                            BigInt {
                                neg: false,
                                mag: n_mag,
                            },
                            BigInt {
                                neg: false,
                                mag: d_mag,
                            },
                        ));
                    }
                };
            if a.is_zero() {
                if b_c.is_zero() {
                    return Some(Exact1dCurve::Monotone);
                }
                push_interior(c.neg(), b_c.mul_i64(2), &mut roots);
            } else {
                let disc = b_c.mul(&b_c).sub(&a.mul(&c));
                if disc.neg || disc.is_zero() {
                    return Some(Exact1dCurve::Monotone);
                }
                let s_mag = disc.mag.isqrt();
                if s_mag.mul(&s_mag) != disc.mag {
                    // Exact interior-root test for `f(t) = a t^2 + 2 b_c t + c`
                    // on `(0, 1)` with `a != 0` and `disc = b_c^2 - a c > 0`:
                    // distinguishes monotone curves (both roots outside `(0, 1)`)
                    // from genuine foldbacks without requiring rational `sqrt(disc)`.
                    let f1 = a.add(&b_c.mul_i64(2)).add(&c);
                    let a_s = a.sign();
                    let b_s = b_c.sign();
                    let c_s = c.sign();
                    let f1_s = f1.sign();
                    let has_interior_root = if c_s * f1_s < 0 {
                        true
                    } else if c_s == 0 {
                        b_s == -a_s && b_c.mag.shl(1).cmp_mag(&a.mag) == std::cmp::Ordering::Less
                    } else if f1_s == 0 {
                        c_s == a_s && c.mag.cmp_mag(&a.mag) == std::cmp::Ordering::Less
                    } else {
                        a_s == c_s
                            && b_s == -a_s
                            && b_c.mag.cmp_mag(&a.mag) == std::cmp::Ordering::Less
                    };
                    return Some(if has_interior_root {
                        Exact1dCurve::IrrationalFoldback
                    } else {
                        Exact1dCurve::Monotone
                    });
                }
                let s = BigInt {
                    neg: false,
                    mag: s_mag,
                };
                let neg_b = b_c.neg();
                push_interior(neg_b.sub(&s), a.clone(), &mut roots);
                push_interior(neg_b.add(&s), a, &mut roots);
            }
            if roots.is_empty() {
                return Some(Exact1dCurve::Monotone);
            }
            if roots.len() == 2 {
                let lhs = roots[0].0.mag.mul(&roots[1].1.mag);
                let rhs = roots[1].0.mag.mul(&roots[0].1.mag);
                if lhs.cmp_mag(&rhs) == std::cmp::Ordering::Greater {
                    roots.swap(0, 1);
                } else if lhs == rhs {
                    roots.pop();
                }
            }
            // At every critical point `A t^2 + 2 B_c t + C = 0`,
            // `B(t) = t (B_c t + 2 C) = n (B_c n + 2 C d) / d^2`.
            let eval_num =
                |n: &BigInt, d: &BigInt| -> BigInt { n.mul(&b_c.mul(n).add(&c.mul_i64(2).mul(d))) };
            let (total_num, total_den) = if roots.len() == 1 {
                let (n1, d1) = &roots[0];
                let d1_sq = d1.mul(d1);
                let y1 = eval_num(n1, d1);
                let y_end = p3.mul(&d1_sq);
                let tv = y1.mag.add(&y_end.sub(&y1).mag);
                (tv, d1_sq.mag)
            } else {
                let (n1, d1) = &roots[0];
                let (n2, d2) = &roots[1];
                let d1_sq = d1.mul(d1);
                let d2_sq = d2.mul(d2);
                let y1 = eval_num(n1, d1).mul(&d2_sq);
                let y2 = eval_num(n2, d2).mul(&d1_sq);
                let common_d = d1_sq.mul(&d2_sq);
                let y_end = p3.mul(&common_d);
                let tv = y1.mag.add(&y2.sub(&y1).mag).add(&y_end.sub(&y2).mag);
                (tv, common_d.mag)
            };
            ExactRat::from_scaled(total_num, total_den, exp).map(Exact1dCurve::Rat)
        }
        _ => None,
    }
}

/// Exact sparse `DecVal` interior-root test for the 1D cubic Bézier derivative
/// `f(t) = a t^2 + 2 b t + c` on `(0, 1)` across arbitrary chunk exponents
/// (bounded to `<= 64` limbs per coefficient). Returns `Some(true)` iff `f(t)`
/// changes sign strictly inside `(0, 1)` (genuine foldback), `Some(false)` iff
/// the cubic is monotone on `[0, 1]`.
fn dec_cubic_has_interior_root(p1: &DecVal, p2: &DecVal, p3: &DecVal) -> Option<bool> {
    let mut a = p3.clone();
    for _ in 0..3 {
        a.add_dec(p2, -1, START_BOUND);
    }
    for _ in 0..3 {
        a.add_dec(p1, 1, START_BOUND);
    }
    let mut b = p2.clone();
    b.add_dec(p1, -1, START_BOUND);
    b.add_dec(p1, -1, START_BOUND);
    let c = p1;
    let f1 = p3.diff(p2);
    let a_s = a.sign()?;
    let b_s = b.sign()?;
    let c_s = c.sign()?;
    let f1_s = f1.sign()?;
    if a_s == 0 {
        if b_s == 0 || c_s == 0 || c_s != -b_s {
            return Some(false);
        }
        let mut two_b = b.clone();
        two_b.add_dec(&b, 1, START_BOUND);
        return Some(c.abs_val().diff(&two_b.abs_val()).sign()? < 0);
    }
    let b2 = DecVal::mul_raw(&b, &b)?;
    let ac = DecVal::mul_raw(&a, c)?;
    let disc_s = b2.diff(&ac).sign()?;
    if disc_s <= 0 {
        return Some(false);
    }
    if c_s * f1_s < 0 {
        return Some(true);
    }
    if c_s == 0 {
        if b_s != -a_s {
            return Some(false);
        }
        let mut two_b = b.clone();
        two_b.add_dec(&b, 1, START_BOUND);
        return Some(two_b.abs_val().diff(&a.abs_val()).sign()? < 0);
    }
    if f1_s == 0 {
        if c_s != a_s {
            return Some(false);
        }
        return Some(c.abs_val().diff(&a.abs_val()).sign()? < 0);
    }
    if a_s == c_s && b_s == -a_s {
        return Some(b.abs_val().diff(&a.abs_val()).sign()? < 0);
    }
    Some(false)
}

#[derive(Clone, Debug)]
enum AxisStep {
    Dec(DecVal, DecVal),
    RatX(ExactRat),
    RatY(ExactRat),
    UnscX {
        approx: f64,
        lb: DecVal,
        strict_gt_lb: bool,
    },
    UnscY {
        approx: f64,
        lb: DecVal,
        strict_gt_lb: bool,
    },
}

/// Returns `Some((dx, dy))` when a Bézier curve with exact base-10 control
/// points lies strictly along one coordinate axis with a monotone control
/// polygon, so its exact arc length equals its exact base-10 endpoint delta.
fn monotone_axis_dec(
    start: &[DecVal; 2],
    cps: &[&[DecVal; 2]],
    end: &[DecVal; 2],
) -> Option<(DecVal, DecVal)> {
    let end_dx = end[0].diff(&start[0]);
    let end_dy = end[1].diff(&start[1]);
    if matches!(end_dx, DecVal::Invalid) || matches!(end_dy, DecVal::Invalid) {
        return None;
    }
    let check_axis = |axis: usize, end_d: &DecVal| -> bool {
        let Some(s) = end_d.sign() else {
            return false;
        };
        let mut prev = DecVal::Zero;
        for cp in cps {
            let cur = cp[axis].diff(&start[axis]);
            let Some(step_s) = cur.diff(&prev).sign() else {
                return false;
            };
            if s == 0 {
                if step_s != 0 {
                    return false;
                }
            } else if step_s != 0 && step_s != s {
                return false;
            }
            prev = cur;
        }
        let Some(last_s) = end_d.diff(&prev).sign() else {
            return false;
        };
        if s == 0 {
            last_s == 0
        } else {
            last_s == 0 || last_s == s
        }
    };
    if end_dy.is_zero()
        && cps.iter().all(|cp| cp[1].diff(&start[1]).is_zero())
        && check_axis(0, &end_dx)
    {
        return Some((end_dx, DecVal::Zero));
    }
    if end_dx.is_zero()
        && cps.iter().all(|cp| cp[0].diff(&start[0]).is_zero())
        && check_axis(1, &end_dy)
    {
        return Some((DecVal::Zero, end_dy));
    }
    None
}

/// Classifies a 1D axis-aligned Bézier curve into an exact base-10 length step
/// (monotone), an exact rational length step (all 1D foldback quadratics and
/// 1D cubics with rational turning points), or an unscaled 1D length
/// accumulated prior to scaling.
fn axis_1d_curve_step(
    start: &[DecVal; 2],
    cps: &[&[DecVal; 2]],
    end: &[DecVal; 2],
) -> Option<(AxisStep, AxisMonoState)> {
    if let Some((dx, dy)) = monotone_axis_dec(start, cps, end) {
        let state = if !dx.is_zero() || !dy.is_zero() {
            AxisMonoState::ProvenMonotone
        } else {
            AxisMonoState::ProvenNonMonotone
        };
        return Some((AxisStep::Dec(dx, dy), state));
    }
    let end_dx = end[0].diff(&start[0]);
    let end_dy = end[1].diff(&start[1]);
    if matches!(end_dx, DecVal::Invalid) || matches!(end_dy, DecVal::Invalid) {
        return None;
    }
    let handle_axis = |axis: usize, end_d: &DecVal| -> Option<(AxisStep, AxisMonoState)> {
        let cp_ds: Vec<DecVal> = cps.iter().map(|cp| cp[axis].diff(&start[axis])).collect();
        if cp_ds.iter().any(|d| matches!(d, DecVal::Invalid)) {
            return None;
        }
        let mut fallback_state = AxisMonoState::Unknown;
        if let Some(exact) = exact_1d_curve_variation(&cp_ds, end_d) {
            match exact {
                Exact1dCurve::Monotone => {
                    let len = end_d.abs_val();
                    let st = if axis == 0 {
                        AxisStep::Dec(len, DecVal::Zero)
                    } else {
                        AxisStep::Dec(DecVal::Zero, len)
                    };
                    let state = if !end_d.is_zero() {
                        AxisMonoState::ProvenMonotone
                    } else {
                        AxisMonoState::ProvenNonMonotone
                    };
                    return Some((st, state));
                }
                Exact1dCurve::Rat(r) => {
                    let st = if axis == 0 {
                        AxisStep::RatX(r)
                    } else {
                        AxisStep::RatY(r)
                    };
                    return Some((st, AxisMonoState::ProvenNonMonotone));
                }
                Exact1dCurve::IrrationalFoldback => {
                    fallback_state = AxisMonoState::ProvenNonMonotone;
                }
            }
        } else {
            // Even when `exact_1d_curve_variation` exceeds its dense chunk
            // window:
            // - any 1D quadratic rejected by `monotone_axis_dec` has opposite
            //   endpoint derivatives and is a proven foldback;
            // - any 1D cubic with zero net displacement is non-monotone;
            // - otherwise, test the exact sparse `DecVal` discriminant across
            //   arbitrary chunk exponents (`dec_cubic_has_interior_root`),
            //   falling back to exact endpoint/midpoint derivative signs only
            //   if limb count exceeds 64.
            let end_s = end_d.sign()?;
            if cp_ds.len() == 1 || end_s == 0 {
                fallback_state = AxisMonoState::ProvenNonMonotone;
            } else if let [c1, c2] = cp_ds.as_slice() {
                match dec_cubic_has_interior_root(c1, c2, end_d) {
                    Some(false) => {
                        let len = end_d.abs_val();
                        let st = if axis == 0 {
                            AxisStep::Dec(len, DecVal::Zero)
                        } else {
                            AxisStep::Dec(DecVal::Zero, len)
                        };
                        return Some((st, AxisMonoState::ProvenMonotone));
                    }
                    Some(true) => {
                        fallback_state = AxisMonoState::ProvenNonMonotone;
                    }
                    None => {
                        let s0 = c1.sign()?;
                        let s1 = end_d.diff(c2).sign()?;
                        let mut mid = end_d.clone();
                        mid.add_dec(c2, 1, START_BOUND);
                        mid.add_dec(c1, -1, START_BOUND);
                        let sm = mid.sign()?;
                        if s0 * end_s < 0 || s1 * end_s < 0 || sm * end_s < 0 {
                            fallback_state = AxisMonoState::ProvenNonMonotone;
                        }
                    }
                }
            }
        }
        let end_f = end_d.to_f64()?;
        let unsc_len = match cp_ds.as_slice() {
            [c1] => quad_rel_arclen([c1.to_f64()?, 0.0], [end_f, 0.0]),
            [c1, c2] => cubic_rel_arclen([c1.to_f64()?, 0.0], [c2.to_f64()?, 0.0], [end_f, 0.0]),
            _ => return None,
        };
        if !unsc_len.is_finite() {
            return None;
        }
        let lb = end_d.abs_val();
        let strict_gt_lb = fallback_state == AxisMonoState::ProvenNonMonotone;
        let st = if axis == 0 {
            AxisStep::UnscX {
                approx: unsc_len,
                lb,
                strict_gt_lb,
            }
        } else {
            AxisStep::UnscY {
                approx: unsc_len,
                lb,
                strict_gt_lb,
            }
        };
        Some((st, fallback_state))
    };
    if end_dy.is_zero() && cps.iter().all(|cp| cp[1].diff(&start[1]).is_zero()) {
        return handle_axis(0, &end_dx);
    }
    if end_dx.is_zero() && cps.iter().all(|cp| cp[0].diff(&start[0]).is_zero()) {
        return handle_axis(1, &end_dy);
    }
    None
}

/// Returns `(start_dir, end_dir)` when a synced Bézier curve with relative
/// scaled control vectors `rel_cps` and endpoint vector `rel_end` forms a
/// strictly monotone straight line segment from `start` to `end` (no bend or
/// foldback). `axis_monotone_state` carries the exact 1D proof for axis-aligned
/// curves when available, or `Unknown` for oblique 2D curves and budget-capped
/// 1D cubics whose monotonicity is checked via derivative projections.
fn monotone_collinear_bezier_dirs(
    start: [f64; 2],
    end: [f64; 2],
    rel_cps: &[[f64; 2]],
    rel_end: [f64; 2],
    axis_monotone_state: AxisMonoState,
) -> Option<([f64; 2], [f64; 2])> {
    let [dx, dy] = rel_end;
    let len = dx.hypot(dy);
    if !(len > 0.0 && len.is_finite()) {
        return None;
    }
    match axis_monotone_state {
        AxisMonoState::ProvenMonotone => {}
        AxisMonoState::ProvenNonMonotone => return None,
        AxisMonoState::Unknown => {
            let mut projs = [0.0_f64; 2];
            if rel_cps.len() > 2 {
                return None;
            }
            for (idx, &[vx, vy]) in rel_cps.iter().enumerate() {
                let vl = vx.hypot(vy);
                if !vl.is_finite() {
                    return None;
                }
                if (vx * dy - vy * dx).abs() > 1e-12 * vl * len {
                    return None;
                }
                projs[idx] = (vx * dx + vy * dy) / len;
            }
            match rel_cps.len() {
                1 => {
                    let p1 = projs[0];
                    if p1 < -1e-15 * len || p1 > len * (1.0 + 1e-15) {
                        return None;
                    }
                }
                2 => {
                    let p1 = projs[0];
                    let p2 = projs[1];
                    if p1 < -1e-15 * len || p2 > len * (1.0 + 1e-15) {
                        return None;
                    }
                    // True 1D cubic monotonicity: `s'(t) = 3(a t^2 + 2 b t + c) >= 0`
                    // on `[0, 1]`, allowing reversed control polygons (`p2 < p1`) when
                    // the derivative parabola stays non-negative everywhere on `[0, 1]`.
                    let a = len - 3.0 * p2 + 3.0 * p1;
                    let b = p2 - 2.0 * p1;
                    let c = p1;
                    if a > 0.0 && b < 0.0 && a + b > 0.0 && a * c - b * b < -1e-13 * len * len {
                        return None;
                    }
                }
                _ => return None,
            }
        }
    }
    if end[0] != start[0] || end[1] != start[1] {
        unit_vec(start[0] - end[0], start[1] - end[1])
            .zip(unit_vec(end[0] - start[0], end[1] - start[1]))
    } else {
        unit_vec(-dx, -dy).zip(unit_vec(dx, dy))
    }
}

const GL5_NODES: [f64; 5] = [
    0.0,
    -0.538_469_310_105_683_1,
    0.538_469_310_105_683_1,
    -0.906_179_845_938_664,
    0.906_179_845_938_664,
];
const GL5_WEIGHTS: [f64; 5] = [
    0.568_888_888_888_888_9,
    0.478_628_670_499_366_47,
    0.478_628_670_499_366_47,
    0.236_926_885_056_189_08,
    0.236_926_885_056_189_08,
];

fn integrate_speed_gl5(speed: &impl Fn(f64) -> f64, a: f64, b: f64) -> f64 {
    let half = 0.5 * (b - a);
    let mid = 0.5 * (a + b);
    let mut sum = 0.0;
    for (&x, &w) in GL5_NODES.iter().zip(GL5_WEIGHTS.iter()) {
        sum += w * speed(mid + half * x);
    }
    half * sum
}

fn integrate_speed_adaptive(
    speed: &impl Fn(f64) -> f64,
    a: f64,
    b: f64,
    whole: f64,
    depth: u8,
) -> f64 {
    let mid = 0.5 * (a + b);
    let left = integrate_speed_gl5(speed, a, mid);
    let right = integrate_speed_gl5(speed, mid, b);
    let split = left + right;
    if !split.is_finite() {
        return f64::INFINITY;
    }
    if depth == 0 || (split - whole).abs() <= 1e-13 {
        split
    } else {
        integrate_speed_adaptive(speed, a, mid, left, depth - 1)
            + integrate_speed_adaptive(speed, mid, b, right, depth - 1)
    }
}

fn collect_cubic_axis_extrema(p1: f64, p2: f64, p3: f64, roots: &mut [f64; 6], len: &mut usize) {
    let a = p3 - 3.0 * p2 + 3.0 * p1;
    let b = p2 - 2.0 * p1;
    let c = p1;
    let push_root = |t: f64, roots: &mut [f64; 6], len: &mut usize| {
        if t.is_finite() && t > 1e-14 && t < 1.0 - 1e-14 && *len < 5 {
            roots[*len] = t;
            *len += 1;
        }
    };
    if a.abs() <= 1e-18 * (b.abs() + c.abs()) || a == 0.0 {
        if b != 0.0 {
            push_root(-c / (2.0 * b), roots, len);
        }
        return;
    }
    let disc = b * b - a * c;
    if disc < 0.0 {
        return;
    }
    let s = disc.sqrt();
    if b == 0.0 {
        let r = s / a;
        push_root(r, roots, len);
        push_root(-r, roots, len);
    } else {
        let q = -(b + b.signum() * s);
        if q != 0.0 {
            push_root(q / a, roots, len);
            push_root(c / q, roots, len);
        }
    }
}

/// Exact subdivision-invariant arc length of a cubic Bézier curve shifted to
/// start at the origin `(0, 0)` with control points `p1, p2, p3`.
fn cubic_rel_arclen(p1: [f64; 2], p2: [f64; 2], p3: [f64; 2]) -> f64 {
    if !(p1[0].is_finite()
        && p1[1].is_finite()
        && p2[0].is_finite()
        && p2[1].is_finite()
        && p3[0].is_finite()
        && p3[1].is_finite())
    {
        return f64::INFINITY;
    }
    if p1 == [0.0, 0.0] && p2 == [0.0, 0.0] && p3 == [0.0, 0.0] {
        return 0.0;
    }
    let mut ts = [0.0_f64; 6];
    let mut n = 1usize;
    collect_cubic_axis_extrema(p1[0], p2[0], p3[0], &mut ts, &mut n);
    collect_cubic_axis_extrema(p1[1], p2[1], p3[1], &mut ts, &mut n);
    ts[n] = 1.0;
    n += 1;
    ts[..n].sort_by(f64::total_cmp);

    let eval_1d = |q1: f64, q2: f64, q3: f64, t: f64| -> f64 {
        let u = 1.0 - t;
        t * (3.0 * u * u * q1 + 3.0 * u * t * q2 + t * t * q3)
    };
    let eval_2d = |t: f64| -> [f64; 2] {
        [
            eval_1d(p1[0], p2[0], p3[0], t),
            eval_1d(p1[1], p2[1], p3[1], t),
        ]
    };
    if p1[1] == 0.0 && p2[1] == 0.0 && p3[1] == 0.0 {
        let mut total = ExactSum::default();
        let mut prev = 0.0;
        for &t in &ts[1..n] {
            let cur = eval_1d(p1[0], p2[0], p3[0], t);
            total.add((cur - prev).abs());
            prev = cur;
        }
        return total.total();
    }
    if p1[0] == 0.0 && p2[0] == 0.0 && p3[0] == 0.0 {
        let mut total = ExactSum::default();
        let mut prev = 0.0;
        for &t in &ts[1..n] {
            let cur = eval_1d(p1[1], p2[1], p3[1], t);
            total.add((cur - prev).abs());
            prev = cur;
        }
        return total.total();
    }
    let pts_rel = [p1, p2, p3];
    let norms = pts_rel.map(|p| p[0].hypot(p[1]));
    let mut ref_i = 0usize;
    if norms[1] > norms[ref_i] {
        ref_i = 1;
    }
    if norms[2] > norms[ref_i] {
        ref_i = 2;
    }
    let ref_v = pts_rel[ref_i];
    let ref_n = norms[ref_i];
    if ref_n > 0.0
        && pts_rel
            .iter()
            .zip(norms.iter())
            .all(|(&p, &pn)| (p[0] * ref_v[1] - p[1] * ref_v[0]).abs() <= 1e-28 * pn * ref_n)
    {
        if n == 2 {
            return norms[2];
        }
        let mut total = ExactSum::default();
        let mut prev = [0.0, 0.0];
        for &t in &ts[1..n] {
            let cur = eval_2d(t);
            total.add((cur[0] - prev[0]).hypot(cur[1] - prev[1]));
            prev = cur;
        }
        return total.total();
    }

    let ax = p3[0] - 3.0 * p2[0] + 3.0 * p1[0];
    let bx = 2.0 * (p2[0] - 2.0 * p1[0]);
    let cx = p1[0];
    let ay = p3[1] - 3.0 * p2[1] + 3.0 * p1[1];
    let by = 2.0 * (p2[1] - 2.0 * p1[1]);
    let cy = p1[1];
    let speed = |t: f64| -> f64 {
        let dx = 3.0 * ((ax * t + bx) * t + cx);
        let dy = 3.0 * ((ay * t + by) * t + cy);
        dx.hypot(dy)
    };
    let mut total = ExactSum::default();
    for w in ts[..n].windows(2) {
        if w[1] - w[0] <= 1e-14 {
            continue;
        }
        let whole = integrate_speed_gl5(&speed, w[0], w[1]);
        total.add(integrate_speed_adaptive(&speed, w[0], w[1], whole, 16));
    }
    total.total()
}

/// Exact subdivision-invariant arc length of a quadratic Bézier curve shifted to
/// start at the origin `(0, 0)` with control point `p1` and endpoint `p2`.
fn quad_rel_arclen(p1: [f64; 2], p2: [f64; 2]) -> f64 {
    if !(p1[0].is_finite() && p1[1].is_finite() && p2[0].is_finite() && p2[1].is_finite()) {
        return f64::INFINITY;
    }
    if p1 == [0.0, 0.0] && p2 == [0.0, 0.0] {
        return 0.0;
    }
    let mut ts = [0.0_f64; 4];
    let mut n = 1usize;
    for axis in 0..2 {
        let denom = p2[axis] - 2.0 * p1[axis];
        if denom != 0.0 {
            let t = -p1[axis] / denom;
            if t.is_finite() && t > 1e-14 && t < 1.0 - 1e-14 {
                ts[n] = t;
                n += 1;
            }
        }
    }
    ts[n] = 1.0;
    n += 1;
    ts[..n].sort_by(f64::total_cmp);

    let eval_1d = |q1: f64, q2: f64, t: f64| -> f64 { t * (2.0 * (1.0 - t) * q1 + t * q2) };
    let eval_2d = |t: f64| -> [f64; 2] { [eval_1d(p1[0], p2[0], t), eval_1d(p1[1], p2[1], t)] };
    if p1[1] == 0.0 && p2[1] == 0.0 {
        let mut total = ExactSum::default();
        let mut prev = 0.0;
        for &t in &ts[1..n] {
            let cur = eval_1d(p1[0], p2[0], t);
            total.add((cur - prev).abs());
            prev = cur;
        }
        return total.total();
    }
    if p1[0] == 0.0 && p2[0] == 0.0 {
        let mut total = ExactSum::default();
        let mut prev = 0.0;
        for &t in &ts[1..n] {
            let cur = eval_1d(p1[1], p2[1], t);
            total.add((cur - prev).abs());
            prev = cur;
        }
        return total.total();
    }
    let n1 = p1[0].hypot(p1[1]);
    let n2 = p2[0].hypot(p2[1]);
    if (p1[0] * p2[1] - p1[1] * p2[0]).abs() <= 1e-28 * n1 * n2 {
        if n == 2 {
            return n2;
        }
        let mut total = ExactSum::default();
        let mut prev = [0.0, 0.0];
        for &t in &ts[1..n] {
            let cur = eval_2d(t);
            total.add((cur[0] - prev[0]).hypot(cur[1] - prev[1]));
            prev = cur;
        }
        return total.total();
    }

    let speed = |t: f64| -> f64 {
        let dx = 2.0 * (p1[0] + t * (p2[0] - 2.0 * p1[0]));
        let dy = 2.0 * (p1[1] + t * (p2[1] - 2.0 * p1[1]));
        dx.hypot(dy)
    };
    let mut total = ExactSum::default();
    for w in ts[..n].windows(2) {
        if w[1] - w[0] <= 1e-14 {
            continue;
        }
        let whole = integrate_speed_gl5(&speed, w[0], w[1]);
        total.add(integrate_speed_adaptive(&speed, w[0], w[1], whole, 16));
    }
    total.total()
}

fn unit_vec(dx: f64, dy: f64) -> Option<[f64; 2]> {
    if !(dx.is_finite() && dy.is_finite()) {
        return None;
    }
    let scale = dx.abs().max(dy.abs());
    if scale == 0.0 {
        return None;
    }
    let nx = dx / scale;
    let ny = dy / scale;
    let len = nx.hypot(ny);
    if len > 0.0 && len.is_finite() {
        Some([nx / len, ny / len])
    } else {
        None
    }
}

fn dirs_match(a: Option<[f64; 2]>, b: Option<[f64; 2]>) -> bool {
    match (a, b) {
        (Some(u), Some(v)) => u[0] * v[0] + u[1] * v[1] >= 1.0 - 1e-6,
        _ => false,
    }
}

fn arc_dir_ok(dir: Option<[f64; 2]>, actual: Option<[f64; 2]>) -> bool {
    match (dir, actual) {
        (Some(d), Some(a)) => d[0] * a[0] + d[1] * a[1] >= 0.99,
        _ => false,
    }
}

fn bezier_scaled_tangent(
    uc_pts: &[[f64; 2]],
    uc_dec: Option<&[[DecVal; 2]]>,
    sc_pts: &[[f64; 2]],
    pt_synced: &[bool],
    from_end: bool,
    min_dist: f64,
) -> Option<[f64; 2]> {
    if !uc_pts
        .iter()
        .all(|pt| pt[0].is_finite() && pt[1].is_finite())
        || !sc_pts
            .iter()
            .all(|pt| pt[0].is_finite() && pt[1].is_finite())
    {
        return None;
    }
    let n = uc_pts.len();
    let end_i = if from_end { n - 1 } else { 0 };
    let p_uc = uc_pts[end_i];
    let p_sc = sc_pts[end_i];
    let t_scaled = thresh_scaled_for(min_dist);
    let indices: [usize; 3] = if from_end {
        match n {
            4 => [2, 1, 0],
            3 => [1, 0, 0],
            _ => [0, 0, 0],
        }
    } else {
        match n {
            4 => [1, 2, 3],
            3 => [1, 2, 2],
            _ => [1, 1, 1],
        }
    };
    let count = n.saturating_sub(1).min(3);
    for &idx in &indices[..count] {
        let q_uc = uc_pts[idx];
        let q_sc = sc_pts[idx];
        let uc_distinct = if let (Some(dp), Some(ts)) = (uc_dec, t_scaled) {
            let ddx = dp[idx][0].diff(&dp[end_i][0]);
            let ddy = dp[idx][1].diff(&dp[end_i][1]);
            dist_gt_exact_pow10(
                q_uc[0] - p_uc[0],
                q_uc[1] - p_uc[1],
                Some(&ddx),
                Some(&ddy),
                ts,
                min_dist,
            )
        } else {
            let uc_d = (q_uc[0] - p_uc[0]).hypot(q_uc[1] - p_uc[1]);
            uc_d.is_finite() && uc_d > min_dist
        };
        let sc_d = (q_sc[0] - p_sc[0]).hypot(q_sc[1] - p_sc[1]);
        if uc_distinct || (!pt_synced[idx] && sc_d.is_finite() && sc_d > 1e-6) {
            if let Some(dir) = unit_vec(p_sc[0] - q_sc[0], p_sc[1] - q_sc[1]) {
                return Some(dir);
            }
            // The preferred control point collapsed onto the endpoint in the
            // emitted curve: fall back to the first emitted-distinct point.
            return indices[..count]
                .iter()
                .find_map(|&k| unit_vec(p_sc[0] - sc_pts[k][0], p_sc[1] - sc_pts[k][1]));
        }
    }
    None
}

#[derive(Clone, Copy)]
enum FlatSegCheck {
    LineLike {
        start_synced: bool,
        end_synced: bool,
        con_start_dir: Option<[f64; 2]>,
        con_end_dir: Option<[f64; 2]>,
        sc_start_dir: Option<[f64; 2]>,
        sc_end_dir: Option<[f64; 2]>,
    },
    ArcChecked {
        start_dir: Option<[f64; 2]>,
        end_dir: Option<[f64; 2]>,
    },
    Diverged,
}

/// Live trig-rounding snap tolerance for `FlatRelState::cand_coord`: absorbs
/// IEEE-754 trigonometric endpoint rounding of normal elliptical arcs (e.g.
/// `A64 2` ~3.55e-15) while preserving real geometric drift (e.g. `A 2^27 1`
/// ~8.2e-9) and relative `f64` half-ULP residual amplification.
const ARC_TRIG_SNAP_TOL: f64 = 1e-12;

/// Stateful consumer-cursor simulator shared by `flat_ends_with_scale`
/// and `flat_end_caps_for_scale` across static and per-frame path evaluation.
///
/// Tracks two parallel unscaled consumer coordinate tracks alongside scaled
/// `kurbo` state:
/// - `base_ucx/y` + `raw_ucx/y`: advance on every command including collapsed
///   relative arcs (so reversing collapsed relative arcs restores sync);
/// - `skip_base_ucx/y` + `skip_raw_ucx/y`: omit collapsed relative arcs under
///   non-zero scale while still undergoing every subsequent real `f64`
///   relative addition (so rounding that erases prior collapsed-arc offset
///   updates both tracks identically without stale delta state).
///
/// Candidate coordinates are derived live on every segment from effective
/// `(base, raw)` coordinates via `ARC_TRIG_SNAP_TOL`.
pub(crate) struct FlatRelState {
    scaled: bool,
    gx: f64,
    gy: f64,
    ox: f64,
    oy: f64,
    has_point: bool,
    cx: f64,
    cy: f64,
    csx: f64,
    csy: f64,
    kx: f64,
    ky: f64,
    ksx: f64,
    ksy: f64,
    base_ucx: f64,
    base_ucy: f64,
    base_ucsx: f64,
    base_ucsy: f64,
    raw_ucx: f64,
    raw_ucy: f64,
    raw_ucsx: f64,
    raw_ucsy: f64,
    skip_base_ucx: f64,
    skip_base_ucy: f64,
    skip_base_ucsx: f64,
    skip_base_ucsy: f64,
    skip_raw_ucx: f64,
    skip_raw_ucy: f64,
    skip_raw_ucsx: f64,
    skip_raw_ucsy: f64,
    c_orig_x: f64,
    c_orig_y: f64,
    c_orig_sx: f64,
    c_orig_sy: f64,
    c_dec_x: AxisCoord,
    c_dec_y: AxisCoord,
    nom_dec_x: AxisCoord,
    nom_dec_y: AxisCoord,
    con_dec_x: AxisCoord,
    con_dec_y: AxisCoord,
    skip_con_dec_x: AxisCoord,
    skip_con_dec_y: AxisCoord,
    prev_c_base: Option<[f64; 2]>,
    prev_c_raw: Option<[f64; 2]>,
    prev_c_scaled: Option<[f64; 2]>,
    prev_c_nom: Option<[f64; 2]>,
    prev_c_con_dec: Option<[DecVal; 2]>,
    prev_c_con_snapped: bool,
    prev_q_base: Option<[f64; 2]>,
    prev_q_raw: Option<[f64; 2]>,
    prev_q_scaled: Option<[f64; 2]>,
    prev_q_nom: Option<[f64; 2]>,
    prev_q_con_dec: Option<[DecVal; 2]>,
    prev_q_con_snapped: bool,
    raw_nx: f64,
    raw_ny: f64,
    raw_nsx: f64,
    raw_nsy: f64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SubpathEval {
    pub(crate) start_ok: bool,
    pub(crate) end_ok: bool,
    pub(crate) dot_ok: bool,
}

impl FlatRelState {
    pub(crate) fn new(scale: Option<(f64, f64, [f64; 2])>) -> Option<Self> {
        let (scaled, gx, gy, ox, oy) = match scale {
            Some((gx, gy, [ox, oy])) => {
                if !(gx.is_finite() && gy.is_finite() && ox.is_finite() && oy.is_finite()) {
                    return None;
                }
                (true, gx, gy, ox, oy)
            }
            None => (false, 1.0, 1.0, 0.0, 0.0),
        };
        Some(Self {
            scaled,
            gx,
            gy,
            ox,
            oy,
            has_point: false,
            cx: 0.0,
            cy: 0.0,
            csx: 0.0,
            csy: 0.0,
            kx: 0.0,
            ky: 0.0,
            ksx: 0.0,
            ksy: 0.0,
            base_ucx: 0.0,
            base_ucy: 0.0,
            base_ucsx: 0.0,
            base_ucsy: 0.0,
            raw_ucx: 0.0,
            raw_ucy: 0.0,
            raw_ucsx: 0.0,
            raw_ucsy: 0.0,
            skip_base_ucx: 0.0,
            skip_base_ucy: 0.0,
            skip_base_ucsx: 0.0,
            skip_base_ucsy: 0.0,
            skip_raw_ucx: 0.0,
            skip_raw_ucy: 0.0,
            skip_raw_ucsx: 0.0,
            skip_raw_ucsy: 0.0,
            c_orig_x: 0.0,
            c_orig_y: 0.0,
            c_orig_sx: 0.0,
            c_orig_sy: 0.0,
            c_dec_x: AxisCoord::default(),
            c_dec_y: AxisCoord::default(),
            nom_dec_x: AxisCoord::default(),
            nom_dec_y: AxisCoord::default(),
            con_dec_x: AxisCoord::default(),
            con_dec_y: AxisCoord::default(),
            skip_con_dec_x: AxisCoord::default(),
            skip_con_dec_y: AxisCoord::default(),
            prev_c_base: None,
            prev_c_raw: None,
            prev_c_scaled: None,
            prev_c_nom: None,
            prev_c_con_dec: None,
            prev_c_con_snapped: false,
            prev_q_base: None,
            prev_q_raw: None,
            prev_q_scaled: None,
            prev_q_nom: None,
            prev_q_con_dec: None,
            prev_q_con_snapped: false,
            raw_nx: 0.0,
            raw_ny: 0.0,
            raw_nsx: 0.0,
            raw_nsy: 0.0,
        })
    }

    #[inline]
    fn cand_coord(base: f64, raw: f64) -> f64 {
        if (raw - base).abs() <= ARC_TRIG_SNAP_TOL {
            base
        } else {
            raw
        }
    }

    fn advance_con_dec_axis(
        con: &mut AxisCoord,
        skip: &mut AxisCoord,
        tok: &str,
        val: f64,
        use_rel: bool,
        is_moveto: bool,
        abs_shared: Option<&DecVal>,
    ) {
        if !use_rel {
            if let Some(shared_dec) = abs_shared {
                if is_moveto {
                    con.move_dec(shared_dec.clone());
                    skip.move_dec(shared_dec.clone());
                } else {
                    con.set_cur(shared_dec.clone());
                    skip.set_cur(shared_dec.clone());
                }
            } else if is_moveto {
                con.move_abs(tok, val);
                skip.move_dec(con.cur.clone());
            } else {
                con.set_abs(tok, val);
                skip.set_cur(con.cur.clone());
            }
            return;
        }
        let equal = con.cur_ptr_eq(skip) || con.cur.diff(&skip.cur).is_zero();
        if is_moveto {
            con.move_rel(tok, val);
        } else {
            con.push_rel(tok, val);
        }
        if equal {
            if is_moveto {
                skip.move_dec(con.cur.clone());
            } else {
                skip.set_cur(con.cur.clone());
            }
        } else if is_moveto {
            skip.move_rel(tok, val);
        } else {
            skip.push_rel(tok, val);
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn eff_axis<'a>(
        &self,
        base: f64,
        raw: f64,
        dec: &'a DecVal,
        skip_base: f64,
        skip_raw: f64,
        skip_dec: &'a DecVal,
        c_scaled: f64,
        g: f64,
        o: f64,
    ) -> (f64, f64, &'a DecVal) {
        let use_unskipped = if !self.scaled || g == 0.0 {
            true
        } else if (raw - base).abs() <= ARC_TRIG_SNAP_TOL
            && (skip_raw - skip_base).abs() <= ARC_TRIG_SNAP_TOL
            && let Some(delta) = dec.diff(skip_dec).to_f64()
            && delta.is_finite()
        {
            c_scaled + delta * g == c_scaled
                && (((raw - skip_raw) - delta).abs() <= ARC_TRIG_SNAP_TOL
                    || affine_scale(raw, o, g) == c_scaled)
        } else {
            affine_scale(raw, o, g) == c_scaled
        };
        if use_unskipped {
            (base, raw, dec)
        } else {
            (skip_base, skip_raw, skip_dec)
        }
    }

    #[inline]
    fn axis_synced(&self, uc: f64, rn: f64, sc: f64, sn: f64, g: f64, o: f64) -> bool {
        (sc - sn).abs() <= 1e-6
            && (!self.scaled
                || (uc - rn).abs() <= 1e-6
                || affine_scale(uc, o, g) == affine_scale(rn, o, g))
    }

    pub(crate) fn advance_only(&mut self, sub: &str) {
        let _ = self.eval_subpath_inner(sub, [1.0, 0.0], [1.0, 0.0], None, None, false);
    }

    pub(crate) fn eval_dot_subpath(&mut self, sub: &str) -> bool {
        self.eval_subpath_inner(sub, [1.0, 0.0], [1.0, 0.0], None, None, true)
            .dot_ok
    }

    pub(crate) fn eff_raw_pos(&self) -> [f64; 2] {
        let (_, eff_raw_x, _) = self.eff_axis(
            self.base_ucx,
            self.raw_ucx,
            &self.con_dec_x.cur,
            self.skip_base_ucx,
            self.skip_raw_ucx,
            &self.skip_con_dec_x.cur,
            self.cx,
            self.gx,
            self.ox,
        );
        let (_, eff_raw_y, _) = self.eff_axis(
            self.base_ucy,
            self.raw_ucy,
            &self.con_dec_y.cur,
            self.skip_base_ucy,
            self.skip_raw_ucy,
            &self.skip_con_dec_y.cur,
            self.cy,
            self.gy,
            self.oy,
        );
        [eff_raw_x, eff_raw_y]
    }

    pub(crate) fn cursor_synced(&self) -> bool {
        let sx_abs = |v: f64| {
            if self.scaled {
                affine_scale(v, self.ox, self.gx)
            } else {
                v
            }
        };
        let sy_abs = |v: f64| {
            if self.scaled {
                affine_scale(v, self.oy, self.gy)
            } else {
                v
            }
        };
        let map_coord = |v: f64| {
            if self.scaled {
                sanitize_svg_coord(v)
            } else {
                v
            }
        };
        let (_, end_eff_raw_x, _) = self.eff_axis(
            self.base_ucx,
            self.raw_ucx,
            &self.con_dec_x.cur,
            self.skip_base_ucx,
            self.skip_raw_ucx,
            &self.skip_con_dec_x.cur,
            self.cx,
            self.gx,
            self.ox,
        );
        let (_, end_eff_raw_y, _) = self.eff_axis(
            self.base_ucy,
            self.raw_ucy,
            &self.con_dec_y.cur,
            self.skip_base_ucy,
            self.skip_raw_ucy,
            &self.skip_con_dec_y.cur,
            self.cy,
            self.gy,
            self.oy,
        );
        self.axis_synced(
            end_eff_raw_x,
            self.raw_nx,
            self.kx,
            map_coord(sx_abs(self.raw_nx)),
            self.gx,
            self.ox,
        ) && self.axis_synced(
            end_eff_raw_y,
            self.raw_ny,
            self.ky,
            map_coord(sy_abs(self.raw_ny)),
            self.gy,
            self.oy,
        )
    }

    pub(crate) fn eval_subpath(
        &mut self,
        sub: &str,
        nom_u: [f64; 2],
        nom_v: [f64; 2],
        cap_start: Option<[f64; 2]>,
        cap_end: Option<[f64; 2]>,
    ) -> [bool; 2] {
        let r = self.eval_subpath_inner(sub, nom_u, nom_v, cap_start, cap_end, false);
        [r.start_ok, r.end_ok]
    }

    fn eval_subpath_inner(
        &mut self,
        sub: &str,
        nom_u: [f64; 2],
        nom_v: [f64; 2],
        cap_start: Option<[f64; 2]>,
        cap_end: Option<[f64; 2]>,
        dot_mode: bool,
    ) -> SubpathEval {
        let scaled = self.scaled;
        let gx = self.gx;
        let gy = self.gy;
        let ox = self.ox;
        let oy = self.oy;
        let sx_abs = |v: f64| if scaled { affine_scale(v, ox, gx) } else { v };
        let sy_abs = |v: f64| if scaled { affine_scale(v, oy, gy) } else { v };
        let map_coord = |v: f64| if scaled { sanitize_svg_coord(v) } else { v };
        let map_dir = |d: [f64; 2]| -> Option<[f64; 2]> {
            let dx = if scaled { d[0] * gx } else { d[0] };
            let dy = if scaled { d[1] * gy } else { d[1] };
            let len = dx.hypot(dy);
            if len > 1e-12 && len.is_finite() {
                Some([dx / len, dy / len])
            } else {
                None
            }
        };
        let target_u = map_dir(nom_u);
        let target_v = map_dir(nom_v);

        let tokens = tokenize(sub);
        let mut i = 0usize;
        let mut pending: Option<&str> = None;
        let mut cmd = 0u8;
        let starts_with_moveto = matches!(tokens.first(), Some(Token::Cmd(b'M' | b'm')));
        let mut first_pt_scaled: Option<[f64; 2]> = if !starts_with_moveto && self.has_point {
            Some([self.kx, self.ky])
        } else {
            None
        };
        let (mut first_con_dec, mut first_con_snapped) = if !starts_with_moveto && self.has_point {
            let (ebx, erx, edx) = self.eff_axis(
                self.base_ucx,
                self.raw_ucx,
                &self.con_dec_x.cur,
                self.skip_base_ucx,
                self.skip_raw_ucx,
                &self.skip_con_dec_x.cur,
                self.cx,
                gx,
                ox,
            );
            let (eby, ery, edy) = self.eff_axis(
                self.base_ucy,
                self.raw_ucy,
                &self.con_dec_y.cur,
                self.skip_base_ucy,
                self.skip_raw_ucy,
                &self.skip_con_dec_y.cur,
                self.cy,
                gy,
                oy,
            );
            (
                Some([edx.clone(), edy.clone()]),
                (erx - ebx).abs() <= ARC_TRIG_SNAP_TOL && (ery - eby).abs() <= ARC_TRIG_SNAP_TOL,
            )
        } else {
            (None, false)
        };
        let mut moveto_synced = !starts_with_moveto && self.has_point && self.cursor_synced();
        let mut dot_invalid = false;
        let mut arc_dot_len = ExactSum::default();
        let mut pre_saw_real_extent = false;
        let mut pre_all_synced_collinear = true;
        let mut pre_abs_dx_dec = DecVal::Zero;
        let mut pre_abs_dy_dec = DecVal::Zero;
        let mut pre_rat_x: Option<ExactRat> = None;
        let mut pre_rat_y: Option<ExactRat> = None;
        let mut pre_other_x_unsc = ExactSum::default();
        let mut pre_other_y_unsc = ExactSum::default();
        let mut pre_strict_x = false;
        let mut pre_strict_y = false;
        let mut pre_other_len = ExactSum::default();
        let mut post_saw_real_extent = false;
        let mut post_all_synced_collinear = true;
        let mut post_abs_dx_dec = DecVal::Zero;
        let mut post_abs_dy_dec = DecVal::Zero;
        let mut post_rat_x: Option<ExactRat> = None;
        let mut post_rat_y: Option<ExactRat> = None;
        let mut post_other_x_unsc = ExactSum::default();
        let mut post_other_y_unsc = ExactSum::default();
        let mut post_strict_x = false;
        let mut post_strict_y = false;
        let mut post_other_len = ExactSum::default();
        let mut post_anchor: Option<[f64; 2]> = None;
        let mut post_anchor_dec: Option<[DecVal; 2]> = None;
        let mut post_anchor_synced = false;
        let mut post_anchor_snapped = false;
        let mut first_seg: Option<FlatSegCheck> = None;
        let mut last_seg: Option<FlatSegCheck> = None;

        while i < tokens.len() || pending.is_some() {
            if pending.is_none()
                && let Token::Cmd(c) = tokens[i]
            {
                cmd = c;
                i += 1;
            }
            if cmd == 0 {
                break;
            }
            let upper = cmd.to_ascii_uppercase();
            let rel = cmd != upper;
            let arity = arg_count(cmd);
            if arity == 0 {
                if upper == b'Z' && pending.is_none() {
                    self.cx = self.csx;
                    self.cy = self.csy;
                    self.kx = self.ksx;
                    self.ky = self.ksy;
                    self.base_ucx = self.base_ucsx;
                    self.base_ucy = self.base_ucsy;
                    self.raw_ucx = self.raw_ucsx;
                    self.raw_ucy = self.raw_ucsy;
                    self.skip_base_ucx = self.skip_base_ucsx;
                    self.skip_base_ucy = self.skip_base_ucsy;
                    self.skip_raw_ucx = self.skip_raw_ucsx;
                    self.skip_raw_ucy = self.skip_raw_ucsy;
                    self.c_orig_x = self.c_orig_sx;
                    self.c_orig_y = self.c_orig_sy;
                    self.c_dec_x.close_subpath();
                    self.c_dec_y.close_subpath();
                    self.nom_dec_x.close_subpath();
                    self.nom_dec_y.close_subpath();
                    self.con_dec_x.close_subpath();
                    self.con_dec_y.close_subpath();
                    self.skip_con_dec_x.close_subpath();
                    self.skip_con_dec_y.close_subpath();
                    self.raw_nx = self.raw_nsx;
                    self.raw_ny = self.raw_nsy;
                    self.prev_c_base = None;
                    self.prev_c_raw = None;
                    self.prev_c_scaled = None;
                    self.prev_c_nom = None;
                    self.prev_c_con_dec = None;
                    self.prev_c_con_snapped = false;
                    self.prev_q_base = None;
                    self.prev_q_raw = None;
                    self.prev_q_scaled = None;
                    self.prev_q_nom = None;
                    self.prev_q_con_dec = None;
                    self.prev_q_con_snapped = false;
                    if i < tokens.len() && matches!(tokens[i], Token::Num(_)) {
                        break;
                    }
                    continue;
                }
                break;
            }
            let mut a = [0.0_f64; 7];
            let mut a_toks = [""; 7];
            let mut valid_args = true;
            for slot_idx in 0..arity {
                let s = if let Some(rest) = pending.take() {
                    rest
                } else if i < tokens.len() {
                    match tokens[i] {
                        Token::Num(num_s) => {
                            i += 1;
                            num_s
                        }
                        Token::Cmd(_) => {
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
                    a[slot_idx] = if bytes[0] == b'1' { 1.0 } else { 0.0 };
                    a_toks[slot_idx] = &s[..1];
                    if bytes.len() > 1 {
                        pending = Some(&s[1..]);
                    }
                } else if let Ok(v) = s.parse::<f64>() {
                    a[slot_idx] = v;
                    a_toks[slot_idx] = s;
                } else {
                    valid_args = false;
                    break;
                }
            }
            if !valid_args {
                break;
            }
            let use_rel = if upper == b'M' && !self.has_point {
                false
            } else {
                rel
            };
            self.has_point = true;

            let map_cx = |v: f64, cur: f64| if use_rel { cur + v * gx } else { sx_abs(v) };
            let map_cy = |v: f64, cur: f64| if use_rel { cur + v * gy } else { sy_abs(v) };
            let map_uc = |v: f64, cur: f64| if use_rel { cur + v } else { v };

            if upper == b'M' {
                if use_rel {
                    self.c_orig_x += a[0];
                    self.c_orig_y += a[1];
                    self.c_dec_x.move_rel(a_toks[0], a[0]);
                    self.c_dec_y.move_rel(a_toks[1], a[1]);
                    self.nom_dec_x.move_rel(a_toks[0], a[0]);
                    self.nom_dec_y.move_rel(a_toks[1], a[1]);
                    Self::advance_con_dec_axis(
                        &mut self.con_dec_x,
                        &mut self.skip_con_dec_x,
                        a_toks[0],
                        a[0],
                        true,
                        true,
                        None,
                    );
                    Self::advance_con_dec_axis(
                        &mut self.con_dec_y,
                        &mut self.skip_con_dec_y,
                        a_toks[1],
                        a[1],
                        true,
                        true,
                        None,
                    );
                    self.raw_nx += a[0];
                    self.raw_ny += a[1];
                } else {
                    self.c_orig_x = a[0];
                    self.c_orig_y = a[1];
                    self.c_dec_x.move_abs(a_toks[0], a[0]);
                    self.c_dec_y.move_abs(a_toks[1], a[1]);
                    self.nom_dec_x.move_dec(self.c_dec_x.cur.clone());
                    self.nom_dec_y.move_dec(self.c_dec_y.cur.clone());
                    Self::advance_con_dec_axis(
                        &mut self.con_dec_x,
                        &mut self.skip_con_dec_x,
                        a_toks[0],
                        a[0],
                        false,
                        true,
                        Some(&self.c_dec_x.cur),
                    );
                    Self::advance_con_dec_axis(
                        &mut self.con_dec_y,
                        &mut self.skip_con_dec_y,
                        a_toks[1],
                        a[1],
                        false,
                        true,
                        Some(&self.c_dec_y.cur),
                    );
                    self.raw_nx = a[0];
                    self.raw_ny = a[1];
                }
                self.c_orig_sx = self.c_orig_x;
                self.c_orig_sy = self.c_orig_y;
                self.raw_nsx = self.raw_nx;
                self.raw_nsy = self.raw_ny;
                self.cx = map_cx(a[0], self.cx);
                self.cy = map_cy(a[1], self.cy);
                self.csx = self.cx;
                self.csy = self.cy;
                self.kx = map_coord(self.cx);
                self.ky = map_coord(self.cy);
                self.ksx = self.kx;
                self.ksy = self.ky;
                self.base_ucx = map_uc(a[0], self.base_ucx);
                self.base_ucy = map_uc(a[1], self.base_ucy);
                self.base_ucsx = self.base_ucx;
                self.base_ucsy = self.base_ucy;
                self.raw_ucx = map_uc(a[0], self.raw_ucx);
                self.raw_ucy = map_uc(a[1], self.raw_ucy);
                self.raw_ucsx = self.raw_ucx;
                self.raw_ucsy = self.raw_ucy;
                self.skip_base_ucx = map_uc(a[0], self.skip_base_ucx);
                self.skip_base_ucy = map_uc(a[1], self.skip_base_ucy);
                self.skip_base_ucsx = self.skip_base_ucx;
                self.skip_base_ucsy = self.skip_base_ucy;
                self.skip_raw_ucx = map_uc(a[0], self.skip_raw_ucx);
                self.skip_raw_ucy = map_uc(a[1], self.skip_raw_ucy);
                self.skip_raw_ucsx = self.skip_raw_ucx;
                self.skip_raw_ucsy = self.skip_raw_ucy;
                if first_pt_scaled.is_none() {
                    first_pt_scaled = Some([self.kx, self.ky]);
                    let (ebx, erx, edx) = self.eff_axis(
                        self.base_ucx,
                        self.raw_ucx,
                        &self.con_dec_x.cur,
                        self.skip_base_ucx,
                        self.skip_raw_ucx,
                        &self.skip_con_dec_x.cur,
                        self.cx,
                        gx,
                        ox,
                    );
                    let (eby, ery, edy) = self.eff_axis(
                        self.base_ucy,
                        self.raw_ucy,
                        &self.con_dec_y.cur,
                        self.skip_base_ucy,
                        self.skip_raw_ucy,
                        &self.skip_con_dec_y.cur,
                        self.cy,
                        gy,
                        oy,
                    );
                    first_con_dec = Some([edx.clone(), edy.clone()]);
                    first_con_snapped = (erx - ebx).abs() <= ARC_TRIG_SNAP_TOL
                        && (ery - eby).abs() <= ARC_TRIG_SNAP_TOL;
                    moveto_synced = self.cursor_synced();
                }
                self.prev_c_base = None;
                self.prev_c_raw = None;
                self.prev_c_scaled = None;
                self.prev_c_nom = None;
                self.prev_c_con_dec = None;
                self.prev_c_con_snapped = false;
                self.prev_q_base = None;
                self.prev_q_raw = None;
                self.prev_q_scaled = None;
                self.prev_q_nom = None;
                self.prev_q_con_dec = None;
                self.prev_q_con_snapped = false;
                cmd = if rel { b'l' } else { b'L' };
                continue;
            }

            let prev_kx = self.kx;
            let prev_ky = self.ky;
            let prev_nom_dec = [self.nom_dec_x.cur.clone(), self.nom_dec_y.cur.clone()];
            let (eff_base_x, eff_raw_x, prev_con_dec_x) = self.eff_axis(
                self.base_ucx,
                self.raw_ucx,
                &self.con_dec_x.cur,
                self.skip_base_ucx,
                self.skip_raw_ucx,
                &self.skip_con_dec_x.cur,
                self.cx,
                gx,
                ox,
            );
            let (eff_base_y, eff_raw_y, prev_con_dec_y) = self.eff_axis(
                self.base_ucy,
                self.raw_ucy,
                &self.con_dec_y.cur,
                self.skip_base_ucy,
                self.skip_raw_ucy,
                &self.skip_con_dec_y.cur,
                self.cy,
                gy,
                oy,
            );
            let prev_con_dec = [prev_con_dec_x.clone(), prev_con_dec_y.clone()];
            let cur_ucx = Self::cand_coord(eff_base_x, eff_raw_x);
            let cur_ucy = Self::cand_coord(eff_base_y, eff_raw_y);
            let start_con_snapped = (eff_raw_x - eff_base_x).abs() <= ARC_TRIG_SNAP_TOL
                && (eff_raw_y - eff_base_y).abs() <= ARC_TRIG_SNAP_TOL;
            let start_n_scaled = [
                map_coord(sx_abs(self.raw_nx)),
                map_coord(sy_abs(self.raw_ny)),
            ];
            let start_synced =
                self.axis_synced(eff_raw_x, self.raw_nx, self.kx, start_n_scaled[0], gx, ox)
                    && self.axis_synced(eff_raw_y, self.raw_ny, self.ky, start_n_scaled[1], gy, oy);

            let exact_scaled_rel = |to_dec: &[DecVal; 2],
                                    from_dec: &[DecVal; 2],
                                    to_sc: [f64; 2],
                                    from_sc: [f64; 2],
                                    synced: bool,
                                    snapped: bool|
             -> ([f64; 2], Option<(DecVal, DecVal)>) {
                if synced && snapped {
                    let ddx = to_dec[0].diff(&from_dec[0]);
                    let ddy = to_dec[1].diff(&from_dec[1]);
                    if let (Some(ex), Some(ey)) = (ddx.to_f64(), ddy.to_f64()) {
                        let sdx = if scaled { ex * gx } else { ex };
                        let sdy = if scaled { ey * gy } else { ey };
                        if sdx.is_finite()
                            && sdy.is_finite()
                            && (to_sc[0] != from_sc[0] || sdx.abs() <= 1e-6)
                            && (to_sc[1] != from_sc[1] || sdy.abs() <= 1e-6)
                            && (sdx - (to_sc[0] - from_sc[0])).abs() <= 2e-6
                            && (sdy - (to_sc[1] - from_sc[1])).abs() <= 2e-6
                        {
                            return ([sdx, sdy], Some((ddx, ddy)));
                        }
                    }
                }
                ([to_sc[0] - from_sc[0], to_sc[1] - from_sc[1]], None)
            };
            let fp_dist_gt_1e3 = |pt_dec: &[DecVal; 2],
                                  pt_sc: [f64; 2],
                                  pt_synced: bool,
                                  pt_snapped: bool|
             -> bool {
                let Some(fp) = first_pt_scaled else {
                    return false;
                };
                if moveto_synced
                    && pt_synced
                    && first_con_snapped
                    && pt_snapped
                    && let Some(fdec) = first_con_dec.as_ref()
                {
                    let ([sdx, sdy], dec_opt) =
                        exact_scaled_rel(pt_dec, fdec, pt_sc, fp, true, true);
                    if let Some((ddx, ddy)) = dec_opt {
                        let unit_x = !scaled || gx.abs() == 1.0;
                        let unit_y = !scaled || gy.abs() == 1.0;
                        if (unit_x || ddx.is_zero()) && (unit_y || ddy.is_zero()) {
                            return dist_gt_exact_pow10(
                                pt_sc[0] - fp[0],
                                pt_sc[1] - fp[1],
                                Some(&ddx),
                                Some(&ddy),
                                1_000_000,
                                1e-3,
                            );
                        }
                        let d = sdx.hypot(sdy);
                        return !d.is_finite() || d > 1e-3;
                    }
                }
                let d = (pt_sc[0] - fp[0]).hypot(pt_sc[1] - fp[1]);
                !d.is_finite() || d > 1e-3
            };
            let scale_ax = if scaled { gx.abs() } else { 1.0 };
            let scale_ay = if scaled { gy.abs() } else { 1.0 };

            let (
                is_nom_real,
                seg_real_geom,
                seg_scaled_extent,
                axis_dec_step,
                collinear_line_dirs,
                seg_check,
            ) = match upper {
                b'L' | b'H' | b'V' => {
                    let (
                        next_cx,
                        next_cy,
                        next_base_ucx,
                        next_base_ucy,
                        next_raw_ucx,
                        next_raw_ucy,
                        next_skip_base_ucx,
                        next_skip_base_ucy,
                        next_skip_raw_ucx,
                        next_skip_raw_ucy,
                        raw_n_to,
                    ) = match upper {
                        b'H' => {
                            if use_rel {
                                self.c_orig_x += a[0];
                                self.c_dec_x.push_rel(a_toks[0], a[0]);
                                self.nom_dec_x.push_rel(a_toks[0], a[0]);
                                Self::advance_con_dec_axis(
                                    &mut self.con_dec_x,
                                    &mut self.skip_con_dec_x,
                                    a_toks[0],
                                    a[0],
                                    true,
                                    false,
                                    None,
                                );
                            } else {
                                self.c_orig_x = a[0];
                                self.c_dec_x.set_abs(a_toks[0], a[0]);
                                self.nom_dec_x.set_cur(self.c_dec_x.cur.clone());
                                Self::advance_con_dec_axis(
                                    &mut self.con_dec_x,
                                    &mut self.skip_con_dec_x,
                                    a_toks[0],
                                    a[0],
                                    false,
                                    false,
                                    Some(&self.c_dec_x.cur),
                                );
                            }
                            (
                                map_cx(a[0], self.cx),
                                self.cy,
                                map_uc(a[0], self.base_ucx),
                                self.base_ucy,
                                map_uc(a[0], self.raw_ucx),
                                self.raw_ucy,
                                map_uc(a[0], self.skip_base_ucx),
                                self.skip_base_ucy,
                                map_uc(a[0], self.skip_raw_ucx),
                                self.skip_raw_ucy,
                                [if use_rel { self.raw_nx + a[0] } else { a[0] }, self.raw_ny],
                            )
                        }
                        b'V' => {
                            if use_rel {
                                self.c_orig_y += a[0];
                                self.c_dec_y.push_rel(a_toks[0], a[0]);
                                self.nom_dec_y.push_rel(a_toks[0], a[0]);
                                Self::advance_con_dec_axis(
                                    &mut self.con_dec_y,
                                    &mut self.skip_con_dec_y,
                                    a_toks[0],
                                    a[0],
                                    true,
                                    false,
                                    None,
                                );
                            } else {
                                self.c_orig_y = a[0];
                                self.c_dec_y.set_abs(a_toks[0], a[0]);
                                self.nom_dec_y.set_cur(self.c_dec_y.cur.clone());
                                Self::advance_con_dec_axis(
                                    &mut self.con_dec_y,
                                    &mut self.skip_con_dec_y,
                                    a_toks[0],
                                    a[0],
                                    false,
                                    false,
                                    Some(&self.c_dec_y.cur),
                                );
                            }
                            (
                                self.cx,
                                map_cy(a[0], self.cy),
                                self.base_ucx,
                                map_uc(a[0], self.base_ucy),
                                self.raw_ucx,
                                map_uc(a[0], self.raw_ucy),
                                self.skip_base_ucx,
                                map_uc(a[0], self.skip_base_ucy),
                                self.skip_raw_ucx,
                                map_uc(a[0], self.skip_raw_ucy),
                                [self.raw_nx, if use_rel { self.raw_ny + a[0] } else { a[0] }],
                            )
                        }
                        _ => {
                            if use_rel {
                                self.c_orig_x += a[0];
                                self.c_orig_y += a[1];
                                self.c_dec_x.push_rel(a_toks[0], a[0]);
                                self.c_dec_y.push_rel(a_toks[1], a[1]);
                                self.nom_dec_x.push_rel(a_toks[0], a[0]);
                                self.nom_dec_y.push_rel(a_toks[1], a[1]);
                                Self::advance_con_dec_axis(
                                    &mut self.con_dec_x,
                                    &mut self.skip_con_dec_x,
                                    a_toks[0],
                                    a[0],
                                    true,
                                    false,
                                    None,
                                );
                                Self::advance_con_dec_axis(
                                    &mut self.con_dec_y,
                                    &mut self.skip_con_dec_y,
                                    a_toks[1],
                                    a[1],
                                    true,
                                    false,
                                    None,
                                );
                            } else {
                                self.c_orig_x = a[0];
                                self.c_orig_y = a[1];
                                self.c_dec_x.set_abs(a_toks[0], a[0]);
                                self.c_dec_y.set_abs(a_toks[1], a[1]);
                                self.nom_dec_x.set_cur(self.c_dec_x.cur.clone());
                                self.nom_dec_y.set_cur(self.c_dec_y.cur.clone());
                                Self::advance_con_dec_axis(
                                    &mut self.con_dec_x,
                                    &mut self.skip_con_dec_x,
                                    a_toks[0],
                                    a[0],
                                    false,
                                    false,
                                    Some(&self.c_dec_x.cur),
                                );
                                Self::advance_con_dec_axis(
                                    &mut self.con_dec_y,
                                    &mut self.skip_con_dec_y,
                                    a_toks[1],
                                    a[1],
                                    false,
                                    false,
                                    Some(&self.c_dec_y.cur),
                                );
                            }
                            (
                                map_cx(a[0], self.cx),
                                map_cy(a[1], self.cy),
                                map_uc(a[0], self.base_ucx),
                                map_uc(a[1], self.base_ucy),
                                map_uc(a[0], self.raw_ucx),
                                map_uc(a[1], self.raw_ucy),
                                map_uc(a[0], self.skip_base_ucx),
                                map_uc(a[1], self.skip_base_ucy),
                                map_uc(a[0], self.skip_raw_ucx),
                                map_uc(a[1], self.skip_raw_ucy),
                                [
                                    if use_rel { self.raw_nx + a[0] } else { a[0] },
                                    if use_rel { self.raw_ny + a[1] } else { a[1] },
                                ],
                            )
                        }
                    };
                    let c_to = [map_coord(next_cx), map_coord(next_cy)];
                    let n_scaled = [
                        map_coord(sx_abs(raw_n_to[0])),
                        map_coord(sy_abs(raw_n_to[1])),
                    ];
                    let (next_eff_base_x, next_eff_raw_x, next_con_dec_x) = self.eff_axis(
                        next_base_ucx,
                        next_raw_ucx,
                        &self.con_dec_x.cur,
                        next_skip_base_ucx,
                        next_skip_raw_ucx,
                        &self.skip_con_dec_x.cur,
                        next_cx,
                        gx,
                        ox,
                    );
                    let (next_eff_base_y, next_eff_raw_y, next_con_dec_y) = self.eff_axis(
                        next_base_ucy,
                        next_raw_ucy,
                        &self.con_dec_y.cur,
                        next_skip_base_ucy,
                        next_skip_raw_ucy,
                        &self.skip_con_dec_y.cur,
                        next_cy,
                        gy,
                        oy,
                    );
                    let next_ucx = Self::cand_coord(next_eff_base_x, next_eff_raw_x);
                    let next_ucy = Self::cand_coord(next_eff_base_y, next_eff_raw_y);
                    let uc_pts = [[cur_ucx, cur_ucy], [next_ucx, next_ucy]];
                    let next_con_dec = [next_con_dec_x.clone(), next_con_dec_y.clone()];
                    let nom_dx_dec = self.nom_dec_x.cur.diff(&prev_nom_dec[0]);
                    let nom_dy_dec = self.nom_dec_y.cur.diff(&prev_nom_dec[1]);
                    let is_nom_real = dist_gt_exact_pow10(
                        raw_n_to[0] - self.raw_nx,
                        raw_n_to[1] - self.raw_ny,
                        Some(&nom_dx_dec),
                        Some(&nom_dy_dec),
                        100_000,
                        1e-4,
                    );
                    let end_synced_here =
                        self.axis_synced(next_eff_raw_x, raw_n_to[0], c_to[0], n_scaled[0], gx, ox)
                            && self.axis_synced(
                                next_eff_raw_y,
                                raw_n_to[1],
                                c_to[1],
                                n_scaled[1],
                                gy,
                                oy,
                            );
                    let con_snapped = start_con_snapped
                        && (next_eff_raw_x - next_eff_base_x).abs() <= ARC_TRIG_SNAP_TOL
                        && (next_eff_raw_y - next_eff_base_y).abs() <= ARC_TRIG_SNAP_TOL;
                    let ([sdx, sdy], dec_step) = exact_scaled_rel(
                        &next_con_dec,
                        &prev_con_dec,
                        c_to,
                        [prev_kx, prev_ky],
                        start_synced && end_synced_here,
                        con_snapped,
                    );
                    let seg_scaled_len = sdx.hypot(sdy);
                    let axis_dec = dec_step
                        .filter(|(dx, dy)| dx.is_zero() || dy.is_zero())
                        .map(|(dx, dy)| AxisStep::Dec(dx, dy));
                    if fp_dist_gt_1e3(&next_con_dec, c_to, end_synced_here, con_snapped)
                        || !end_synced_here
                    {
                        dot_invalid = true;
                    }
                    let real_geom = seg_scaled_len > 1e-4
                        || (seg_scaled_len > 0.0 && (!start_synced || !end_synced_here));
                    let sc_start_dir = unit_vec(prev_kx - c_to[0], prev_ky - c_to[1]);
                    let sc_end_dir = unit_vec(c_to[0] - prev_kx, c_to[1] - prev_ky);
                    let collinear = if start_synced && end_synced_here {
                        sc_start_dir.zip(sc_end_dir)
                    } else {
                        None
                    };
                    let uc_dec = [prev_con_dec, next_con_dec];
                    let uc_dec_opt = con_snapped.then_some(uc_dec.as_slice());
                    let check = FlatSegCheck::LineLike {
                        start_synced,
                        end_synced: end_synced_here,
                        con_start_dir: poly_tangent(&uc_pts, uc_dec_opt, false, 1e-3),
                        con_end_dir: poly_tangent(&uc_pts, uc_dec_opt, true, 1e-3),
                        sc_start_dir,
                        sc_end_dir,
                    };
                    self.cx = next_cx;
                    self.cy = next_cy;
                    self.kx = c_to[0];
                    self.ky = c_to[1];
                    self.base_ucx = next_base_ucx;
                    self.base_ucy = next_base_ucy;
                    self.raw_ucx = next_raw_ucx;
                    self.raw_ucy = next_raw_ucy;
                    self.skip_base_ucx = next_skip_base_ucx;
                    self.skip_base_ucy = next_skip_base_ucy;
                    self.skip_raw_ucx = next_skip_raw_ucx;
                    self.skip_raw_ucy = next_skip_raw_ucy;
                    self.raw_nx = raw_n_to[0];
                    self.raw_ny = raw_n_to[1];
                    self.prev_c_base = None;
                    self.prev_c_raw = None;
                    self.prev_c_scaled = None;
                    self.prev_c_nom = None;
                    self.prev_c_con_dec = None;
                    self.prev_c_con_snapped = false;
                    self.prev_q_base = None;
                    self.prev_q_raw = None;
                    self.prev_q_scaled = None;
                    self.prev_q_nom = None;
                    self.prev_q_con_dec = None;
                    self.prev_q_con_snapped = false;
                    (
                        is_nom_real,
                        real_geom,
                        seg_scaled_len,
                        axis_dec,
                        collinear,
                        check,
                    )
                }
                b'C' | b'S' => {
                    let (cp1_base, cp1_raw, cp1_scaled, raw_cp1, cp1_dec, cp2_i, end_i) =
                        if upper == b'C' {
                            let cp1_dec = if use_rel {
                                [
                                    prev_con_dec[0].add_rel_token(a_toks[0], a[0]),
                                    prev_con_dec[1].add_rel_token(a_toks[1], a[1]),
                                ]
                            } else {
                                [
                                    DecVal::from_token(a_toks[0], a[0]),
                                    DecVal::from_token(a_toks[1], a[1]),
                                ]
                            };
                            (
                                [map_uc(a[0], eff_base_x), map_uc(a[1], eff_base_y)],
                                [map_uc(a[0], eff_raw_x), map_uc(a[1], eff_raw_y)],
                                [
                                    map_coord(map_cx(a[0], self.cx)),
                                    map_coord(map_cy(a[1], self.cy)),
                                ],
                                [
                                    if use_rel { self.raw_nx + a[0] } else { a[0] },
                                    if use_rel { self.raw_ny + a[1] } else { a[1] },
                                ],
                                cp1_dec,
                                2usize,
                                4usize,
                            )
                        } else {
                            let cp1_dec = self.prev_c_con_dec.as_ref().map_or_else(
                                || prev_con_dec.clone(),
                                |p| {
                                    [
                                        prev_con_dec[0].reflect(&p[0]),
                                        prev_con_dec[1].reflect(&p[1]),
                                    ]
                                },
                            );
                            (
                                self.prev_c_base.map_or([eff_base_x, eff_base_y], |p| {
                                    [2.0 * eff_base_x - p[0], 2.0 * eff_base_y - p[1]]
                                }),
                                self.prev_c_raw.map_or([eff_raw_x, eff_raw_y], |p| {
                                    [2.0 * eff_raw_x - p[0], 2.0 * eff_raw_y - p[1]]
                                }),
                                self.prev_c_scaled.map_or([prev_kx, prev_ky], |p| {
                                    [
                                        map_coord(2.0 * prev_kx - p[0]),
                                        map_coord(2.0 * prev_ky - p[1]),
                                    ]
                                }),
                                self.prev_c_nom.map_or([self.raw_nx, self.raw_ny], |p| {
                                    [2.0 * self.raw_nx - p[0], 2.0 * self.raw_ny - p[1]]
                                }),
                                cp1_dec,
                                0usize,
                                2usize,
                            )
                        };
                    let cp2_dec = if use_rel {
                        [
                            prev_con_dec[0].add_rel_token(a_toks[cp2_i], a[cp2_i]),
                            prev_con_dec[1].add_rel_token(a_toks[cp2_i + 1], a[cp2_i + 1]),
                        ]
                    } else {
                        [
                            DecVal::from_token(a_toks[cp2_i], a[cp2_i]),
                            DecVal::from_token(a_toks[cp2_i + 1], a[cp2_i + 1]),
                        ]
                    };
                    let cp2_base = [
                        map_uc(a[cp2_i], eff_base_x),
                        map_uc(a[cp2_i + 1], eff_base_y),
                    ];
                    let cp2_raw = [map_uc(a[cp2_i], eff_raw_x), map_uc(a[cp2_i + 1], eff_raw_y)];
                    let cp2_scaled = [
                        map_coord(map_cx(a[cp2_i], self.cx)),
                        map_coord(map_cy(a[cp2_i + 1], self.cy)),
                    ];
                    let raw_cp2 = [
                        if use_rel {
                            self.raw_nx + a[cp2_i]
                        } else {
                            a[cp2_i]
                        },
                        if use_rel {
                            self.raw_ny + a[cp2_i + 1]
                        } else {
                            a[cp2_i + 1]
                        },
                    ];
                    let uc_cp1 = [
                        Self::cand_coord(cp1_base[0], cp1_raw[0]),
                        Self::cand_coord(cp1_base[1], cp1_raw[1]),
                    ];
                    let uc_cp2 = [
                        Self::cand_coord(cp2_base[0], cp2_raw[0]),
                        Self::cand_coord(cp2_base[1], cp2_raw[1]),
                    ];
                    let next_base_ucx = map_uc(a[end_i], self.base_ucx);
                    let next_base_ucy = map_uc(a[end_i + 1], self.base_ucy);
                    let next_raw_ucx = map_uc(a[end_i], self.raw_ucx);
                    let next_raw_ucy = map_uc(a[end_i + 1], self.raw_ucy);
                    let next_skip_base_ucx = map_uc(a[end_i], self.skip_base_ucx);
                    let next_skip_base_ucy = map_uc(a[end_i + 1], self.skip_base_ucy);
                    let next_skip_raw_ucx = map_uc(a[end_i], self.skip_raw_ucx);
                    let next_skip_raw_ucy = map_uc(a[end_i + 1], self.skip_raw_ucy);
                    let next_cx = map_cx(a[end_i], self.cx);
                    let next_cy = map_cy(a[end_i + 1], self.cy);
                    let c_to = [map_coord(next_cx), map_coord(next_cy)];
                    let raw_n_to = [
                        if use_rel {
                            self.raw_nx + a[end_i]
                        } else {
                            a[end_i]
                        },
                        if use_rel {
                            self.raw_ny + a[end_i + 1]
                        } else {
                            a[end_i + 1]
                        },
                    ];
                    if use_rel {
                        self.c_orig_x += a[end_i];
                        self.c_orig_y += a[end_i + 1];
                        self.c_dec_x.push_rel(a_toks[end_i], a[end_i]);
                        self.c_dec_y.push_rel(a_toks[end_i + 1], a[end_i + 1]);
                        self.nom_dec_x.push_rel(a_toks[end_i], a[end_i]);
                        self.nom_dec_y.push_rel(a_toks[end_i + 1], a[end_i + 1]);
                        Self::advance_con_dec_axis(
                            &mut self.con_dec_x,
                            &mut self.skip_con_dec_x,
                            a_toks[end_i],
                            a[end_i],
                            true,
                            false,
                            None,
                        );
                        Self::advance_con_dec_axis(
                            &mut self.con_dec_y,
                            &mut self.skip_con_dec_y,
                            a_toks[end_i + 1],
                            a[end_i + 1],
                            true,
                            false,
                            None,
                        );
                    } else {
                        self.c_orig_x = a[end_i];
                        self.c_orig_y = a[end_i + 1];
                        self.c_dec_x.set_abs(a_toks[end_i], a[end_i]);
                        self.c_dec_y.set_abs(a_toks[end_i + 1], a[end_i + 1]);
                        self.nom_dec_x.set_cur(self.c_dec_x.cur.clone());
                        self.nom_dec_y.set_cur(self.c_dec_y.cur.clone());
                        Self::advance_con_dec_axis(
                            &mut self.con_dec_x,
                            &mut self.skip_con_dec_x,
                            a_toks[end_i],
                            a[end_i],
                            false,
                            false,
                            Some(&self.c_dec_x.cur),
                        );
                        Self::advance_con_dec_axis(
                            &mut self.con_dec_y,
                            &mut self.skip_con_dec_y,
                            a_toks[end_i + 1],
                            a[end_i + 1],
                            false,
                            false,
                            Some(&self.c_dec_y.cur),
                        );
                    }
                    let n_scaled = [
                        map_coord(sx_abs(raw_n_to[0])),
                        map_coord(sy_abs(raw_n_to[1])),
                    ];
                    let (next_eff_base_x, next_eff_raw_x, next_con_dec_x) = self.eff_axis(
                        next_base_ucx,
                        next_raw_ucx,
                        &self.con_dec_x.cur,
                        next_skip_base_ucx,
                        next_skip_raw_ucx,
                        &self.skip_con_dec_x.cur,
                        next_cx,
                        gx,
                        ox,
                    );
                    let (next_eff_base_y, next_eff_raw_y, next_con_dec_y) = self.eff_axis(
                        next_base_ucy,
                        next_raw_ucy,
                        &self.con_dec_y.cur,
                        next_skip_base_ucy,
                        next_skip_raw_ucy,
                        &self.skip_con_dec_y.cur,
                        next_cy,
                        gy,
                        oy,
                    );
                    let next_ucx = Self::cand_coord(next_eff_base_x, next_eff_raw_x);
                    let next_ucy = Self::cand_coord(next_eff_base_y, next_eff_raw_y);
                    let next_con_dec = [next_con_dec_x.clone(), next_con_dec_y.clone()];
                    let nom_dx_dec = self.nom_dec_x.cur.diff(&prev_nom_dec[0]);
                    let nom_dy_dec = self.nom_dec_y.cur.diff(&prev_nom_dec[1]);
                    let is_nom_real = dist_gt_exact_pow10(
                        raw_n_to[0] - self.raw_nx,
                        raw_n_to[1] - self.raw_ny,
                        Some(&nom_dx_dec),
                        Some(&nom_dy_dec),
                        100_000,
                        1e-4,
                    );
                    let end_synced_here =
                        self.axis_synced(next_eff_raw_x, raw_n_to[0], c_to[0], n_scaled[0], gx, ox)
                            && self.axis_synced(
                                next_eff_raw_y,
                                raw_n_to[1],
                                c_to[1],
                                n_scaled[1],
                                gy,
                                oy,
                            );
                    let cp1_synced = (cp1_scaled[0] - map_coord(sx_abs(raw_cp1[0]))).abs() <= 1e-6
                        && (cp1_scaled[1] - map_coord(sy_abs(raw_cp1[1]))).abs() <= 1e-6;
                    let cp2_synced = (cp2_scaled[0] - map_coord(sx_abs(raw_cp2[0]))).abs() <= 1e-6
                        && (cp2_scaled[1] - map_coord(sy_abs(raw_cp2[1]))).abs() <= 1e-6;
                    let cp_synced = cp1_synced && cp2_synced;
                    let max_scaled_disp = (c_to[0] - prev_kx)
                        .hypot(c_to[1] - prev_ky)
                        .max((cp1_scaled[0] - prev_kx).hypot(cp1_scaled[1] - prev_ky))
                        .max((cp2_scaled[0] - prev_kx).hypot(cp2_scaled[1] - prev_ky));
                    let cp1_snapped = if upper == b'S' {
                        self.prev_c_con_dec.is_none() || self.prev_c_con_snapped
                    } else {
                        true
                    };
                    let con_snapped = start_con_snapped
                        && cp1_snapped
                        && (next_eff_raw_x - next_eff_base_x).abs() <= ARC_TRIG_SNAP_TOL
                        && (next_eff_raw_y - next_eff_base_y).abs() <= ARC_TRIG_SNAP_TOL;
                    if fp_dist_gt_1e3(&next_con_dec, c_to, end_synced_here, con_snapped)
                        || fp_dist_gt_1e3(&cp1_dec, cp1_scaled, cp1_synced, con_snapped)
                        || fp_dist_gt_1e3(&cp2_dec, cp2_scaled, cp2_synced, con_snapped)
                        || !end_synced_here
                        || !cp_synced
                    {
                        dot_invalid = true;
                    }
                    let all_synced = start_synced && end_synced_here && cp_synced;
                    let (curve_arclen, curve_gt_1e4, axis_dec, collinear) = if is_nom_real {
                        (max_scaled_disp, max_scaled_disp > 1e-4, None, None)
                    } else {
                        let (dp1, _) = exact_scaled_rel(
                            &cp1_dec,
                            &prev_con_dec,
                            cp1_scaled,
                            [prev_kx, prev_ky],
                            all_synced,
                            con_snapped,
                        );
                        let (dp2, _) = exact_scaled_rel(
                            &cp2_dec,
                            &prev_con_dec,
                            cp2_scaled,
                            [prev_kx, prev_ky],
                            all_synced,
                            con_snapped,
                        );
                        let (dp3, dec_end) = exact_scaled_rel(
                            &next_con_dec,
                            &prev_con_dec,
                            c_to,
                            [prev_kx, prev_ky],
                            all_synced,
                            con_snapped,
                        );
                        let (ax_step, ax_mono_state) = match dec_end.and_then(|_| {
                            axis_1d_curve_step(&prev_con_dec, &[&cp1_dec, &cp2_dec], &next_con_dec)
                        }) {
                            Some((st, state)) => (Some(st), state),
                            None => (None, AxisMonoState::Unknown),
                        };
                        let (len, gt_1e4) = match &ax_step {
                            Some(AxisStep::Dec(dx, dy)) => {
                                let l = dx.to_f64().unwrap_or(f64::INFINITY).abs() * scale_ax
                                    + dy.to_f64().unwrap_or(f64::INFINITY).abs() * scale_ay;
                                let gt = if dy.is_zero() && scale_ax == 1.0 {
                                    exact_abs_gt_scaled(dx, 100_000).unwrap_or(l > 1e-4)
                                } else if dx.is_zero() && scale_ay == 1.0 {
                                    exact_abs_gt_scaled(dy, 100_000).unwrap_or(l > 1e-4)
                                } else if (0.999e-4..=1.001e-4).contains(&l) {
                                    let (d, sc) = if dy.is_zero() {
                                        (dx, scale_ax)
                                    } else {
                                        (dy, scale_ay)
                                    };
                                    dec_scaled_cmp_1e4(d, sc)
                                        .map(|ord| ord == std::cmp::Ordering::Greater)
                                        .unwrap_or(l > 1e-4)
                                } else {
                                    l > 1e-4
                                };
                                (l, gt)
                            }
                            Some(AxisStep::RatX(r)) => {
                                let l = r.to_f64() * scale_ax;
                                let gt = if scale_ax == 1.0 {
                                    r.gt_1e4()
                                } else if (0.999e-4..=1.001e-4).contains(&l) {
                                    ExactRat::from_f64(scale_ax)
                                        .and_then(|s| r.mul(&s))
                                        .map(|p| p.gt_1e4())
                                        .unwrap_or(l > 1e-4)
                                } else {
                                    l > 1e-4
                                };
                                (l, gt)
                            }
                            Some(AxisStep::RatY(r)) => {
                                let l = r.to_f64() * scale_ay;
                                let gt = if scale_ay == 1.0 {
                                    r.gt_1e4()
                                } else if (0.999e-4..=1.001e-4).contains(&l) {
                                    ExactRat::from_f64(scale_ay)
                                        .and_then(|s| r.mul(&s))
                                        .map(|p| p.gt_1e4())
                                        .unwrap_or(l > 1e-4)
                                } else {
                                    l > 1e-4
                                };
                                (l, gt)
                            }
                            Some(AxisStep::UnscX {
                                approx,
                                lb,
                                strict_gt_lb,
                            }) => {
                                let l = *approx * scale_ax;
                                let gt = if l > 1.001e-4 {
                                    true
                                } else if scale_ax > 0.0
                                    && let Some(ord) = dec_scaled_cmp_1e4(lb, scale_ax)
                                {
                                    match ord {
                                        std::cmp::Ordering::Greater => true,
                                        std::cmp::Ordering::Equal if *strict_gt_lb => true,
                                        _ => l > 1e-4,
                                    }
                                } else {
                                    l > 1e-4
                                };
                                (l, gt)
                            }
                            Some(AxisStep::UnscY {
                                approx,
                                lb,
                                strict_gt_lb,
                            }) => {
                                let l = *approx * scale_ay;
                                let gt = if l > 1.001e-4 {
                                    true
                                } else if scale_ay > 0.0
                                    && let Some(ord) = dec_scaled_cmp_1e4(lb, scale_ay)
                                {
                                    match ord {
                                        std::cmp::Ordering::Greater => true,
                                        std::cmp::Ordering::Equal if *strict_gt_lb => true,
                                        _ => l > 1e-4,
                                    }
                                } else {
                                    l > 1e-4
                                };
                                (l, gt)
                            }
                            None => {
                                let l = cubic_rel_arclen(dp1, dp2, dp3);
                                (l, l > 1e-4)
                            }
                        };
                        let col = if all_synced {
                            monotone_collinear_bezier_dirs(
                                [prev_kx, prev_ky],
                                c_to,
                                &[dp1, dp2],
                                dp3,
                                ax_mono_state,
                            )
                        } else {
                            None
                        };
                        (len, gt_1e4, ax_step, col)
                    };
                    let real_geom = curve_gt_1e4
                        || (max_scaled_disp > 0.0
                            && (!start_synced || !end_synced_here || !cp_synced));
                    let uc_pts = [[cur_ucx, cur_ucy], uc_cp1, uc_cp2, [next_ucx, next_ucy]];
                    let uc_dec = [prev_con_dec, cp1_dec, cp2_dec.clone(), next_con_dec];
                    let uc_dec_opt = con_snapped.then_some(uc_dec.as_slice());
                    let sc_pts = [[prev_kx, prev_ky], cp1_scaled, cp2_scaled, c_to];
                    let pt_synced = [start_synced, cp1_synced, cp2_synced, end_synced_here];
                    let check = FlatSegCheck::LineLike {
                        start_synced,
                        end_synced: end_synced_here,
                        con_start_dir: poly_tangent(&uc_pts, uc_dec_opt, false, 1e-3),
                        con_end_dir: poly_tangent(&uc_pts, uc_dec_opt, true, 1e-3),
                        sc_start_dir: bezier_scaled_tangent(
                            &uc_pts, uc_dec_opt, &sc_pts, &pt_synced, false, 1e-3,
                        ),
                        sc_end_dir: bezier_scaled_tangent(
                            &uc_pts, uc_dec_opt, &sc_pts, &pt_synced, true, 1e-3,
                        ),
                    };
                    self.cx = next_cx;
                    self.cy = next_cy;
                    self.kx = c_to[0];
                    self.ky = c_to[1];
                    self.base_ucx = next_base_ucx;
                    self.base_ucy = next_base_ucy;
                    self.raw_ucx = next_raw_ucx;
                    self.raw_ucy = next_raw_ucy;
                    self.skip_base_ucx = next_skip_base_ucx;
                    self.skip_base_ucy = next_skip_base_ucy;
                    self.skip_raw_ucx = next_skip_raw_ucx;
                    self.skip_raw_ucy = next_skip_raw_ucy;
                    self.raw_nx = raw_n_to[0];
                    self.raw_ny = raw_n_to[1];
                    self.prev_c_base = Some(cp2_base);
                    self.prev_c_raw = Some(cp2_raw);
                    self.prev_c_scaled = Some(cp2_scaled);
                    self.prev_c_nom = Some(raw_cp2);
                    self.prev_c_con_dec = Some(cp2_dec);
                    self.prev_c_con_snapped = !use_rel || start_con_snapped;
                    self.prev_q_base = None;
                    self.prev_q_raw = None;
                    self.prev_q_scaled = None;
                    self.prev_q_nom = None;
                    self.prev_q_con_dec = None;
                    self.prev_q_con_snapped = false;
                    (
                        is_nom_real,
                        real_geom,
                        curve_arclen,
                        axis_dec,
                        collinear,
                        check,
                    )
                }
                b'Q' | b'T' => {
                    let (cp1_base, cp1_raw, cp1_scaled, raw_cp1, cp1_dec, end_i) = if upper == b'Q'
                    {
                        let cp1_dec = if use_rel {
                            [
                                prev_con_dec[0].add_rel_token(a_toks[0], a[0]),
                                prev_con_dec[1].add_rel_token(a_toks[1], a[1]),
                            ]
                        } else {
                            [
                                DecVal::from_token(a_toks[0], a[0]),
                                DecVal::from_token(a_toks[1], a[1]),
                            ]
                        };
                        (
                            [map_uc(a[0], eff_base_x), map_uc(a[1], eff_base_y)],
                            [map_uc(a[0], eff_raw_x), map_uc(a[1], eff_raw_y)],
                            [
                                map_coord(map_cx(a[0], self.cx)),
                                map_coord(map_cy(a[1], self.cy)),
                            ],
                            [
                                if use_rel { self.raw_nx + a[0] } else { a[0] },
                                if use_rel { self.raw_ny + a[1] } else { a[1] },
                            ],
                            cp1_dec,
                            2usize,
                        )
                    } else {
                        let cp1_dec = self.prev_q_con_dec.as_ref().map_or_else(
                            || prev_con_dec.clone(),
                            |p| {
                                [
                                    prev_con_dec[0].reflect(&p[0]),
                                    prev_con_dec[1].reflect(&p[1]),
                                ]
                            },
                        );
                        (
                            self.prev_q_base.map_or([eff_base_x, eff_base_y], |p| {
                                [2.0 * eff_base_x - p[0], 2.0 * eff_base_y - p[1]]
                            }),
                            self.prev_q_raw.map_or([eff_raw_x, eff_raw_y], |p| {
                                [2.0 * eff_raw_x - p[0], 2.0 * eff_raw_y - p[1]]
                            }),
                            self.prev_q_scaled.map_or([prev_kx, prev_ky], |p| {
                                [
                                    map_coord(2.0 * prev_kx - p[0]),
                                    map_coord(2.0 * prev_ky - p[1]),
                                ]
                            }),
                            self.prev_q_nom.map_or([self.raw_nx, self.raw_ny], |p| {
                                [2.0 * self.raw_nx - p[0], 2.0 * self.raw_ny - p[1]]
                            }),
                            cp1_dec,
                            0usize,
                        )
                    };
                    let uc_cp1 = [
                        Self::cand_coord(cp1_base[0], cp1_raw[0]),
                        Self::cand_coord(cp1_base[1], cp1_raw[1]),
                    ];
                    let next_base_ucx = map_uc(a[end_i], self.base_ucx);
                    let next_base_ucy = map_uc(a[end_i + 1], self.base_ucy);
                    let next_raw_ucx = map_uc(a[end_i], self.raw_ucx);
                    let next_raw_ucy = map_uc(a[end_i + 1], self.raw_ucy);
                    let next_skip_base_ucx = map_uc(a[end_i], self.skip_base_ucx);
                    let next_skip_base_ucy = map_uc(a[end_i + 1], self.skip_base_ucy);
                    let next_skip_raw_ucx = map_uc(a[end_i], self.skip_raw_ucx);
                    let next_skip_raw_ucy = map_uc(a[end_i + 1], self.skip_raw_ucy);
                    let next_cx = map_cx(a[end_i], self.cx);
                    let next_cy = map_cy(a[end_i + 1], self.cy);
                    let c_to = [map_coord(next_cx), map_coord(next_cy)];
                    let raw_n_to = [
                        if use_rel {
                            self.raw_nx + a[end_i]
                        } else {
                            a[end_i]
                        },
                        if use_rel {
                            self.raw_ny + a[end_i + 1]
                        } else {
                            a[end_i + 1]
                        },
                    ];
                    if use_rel {
                        self.c_orig_x += a[end_i];
                        self.c_orig_y += a[end_i + 1];
                        self.c_dec_x.push_rel(a_toks[end_i], a[end_i]);
                        self.c_dec_y.push_rel(a_toks[end_i + 1], a[end_i + 1]);
                        self.nom_dec_x.push_rel(a_toks[end_i], a[end_i]);
                        self.nom_dec_y.push_rel(a_toks[end_i + 1], a[end_i + 1]);
                        Self::advance_con_dec_axis(
                            &mut self.con_dec_x,
                            &mut self.skip_con_dec_x,
                            a_toks[end_i],
                            a[end_i],
                            true,
                            false,
                            None,
                        );
                        Self::advance_con_dec_axis(
                            &mut self.con_dec_y,
                            &mut self.skip_con_dec_y,
                            a_toks[end_i + 1],
                            a[end_i + 1],
                            true,
                            false,
                            None,
                        );
                    } else {
                        self.c_orig_x = a[end_i];
                        self.c_orig_y = a[end_i + 1];
                        self.c_dec_x.set_abs(a_toks[end_i], a[end_i]);
                        self.c_dec_y.set_abs(a_toks[end_i + 1], a[end_i + 1]);
                        self.nom_dec_x.set_cur(self.c_dec_x.cur.clone());
                        self.nom_dec_y.set_cur(self.c_dec_y.cur.clone());
                        Self::advance_con_dec_axis(
                            &mut self.con_dec_x,
                            &mut self.skip_con_dec_x,
                            a_toks[end_i],
                            a[end_i],
                            false,
                            false,
                            Some(&self.c_dec_x.cur),
                        );
                        Self::advance_con_dec_axis(
                            &mut self.con_dec_y,
                            &mut self.skip_con_dec_y,
                            a_toks[end_i + 1],
                            a[end_i + 1],
                            false,
                            false,
                            Some(&self.c_dec_y.cur),
                        );
                    }
                    let n_scaled = [
                        map_coord(sx_abs(raw_n_to[0])),
                        map_coord(sy_abs(raw_n_to[1])),
                    ];
                    let (next_eff_base_x, next_eff_raw_x, next_con_dec_x) = self.eff_axis(
                        next_base_ucx,
                        next_raw_ucx,
                        &self.con_dec_x.cur,
                        next_skip_base_ucx,
                        next_skip_raw_ucx,
                        &self.skip_con_dec_x.cur,
                        next_cx,
                        gx,
                        ox,
                    );
                    let (next_eff_base_y, next_eff_raw_y, next_con_dec_y) = self.eff_axis(
                        next_base_ucy,
                        next_raw_ucy,
                        &self.con_dec_y.cur,
                        next_skip_base_ucy,
                        next_skip_raw_ucy,
                        &self.skip_con_dec_y.cur,
                        next_cy,
                        gy,
                        oy,
                    );
                    let next_ucx = Self::cand_coord(next_eff_base_x, next_eff_raw_x);
                    let next_ucy = Self::cand_coord(next_eff_base_y, next_eff_raw_y);
                    let next_con_dec = [next_con_dec_x.clone(), next_con_dec_y.clone()];
                    let nom_dx_dec = self.nom_dec_x.cur.diff(&prev_nom_dec[0]);
                    let nom_dy_dec = self.nom_dec_y.cur.diff(&prev_nom_dec[1]);
                    let is_nom_real = dist_gt_exact_pow10(
                        raw_n_to[0] - self.raw_nx,
                        raw_n_to[1] - self.raw_ny,
                        Some(&nom_dx_dec),
                        Some(&nom_dy_dec),
                        100_000,
                        1e-4,
                    );
                    let end_synced_here =
                        self.axis_synced(next_eff_raw_x, raw_n_to[0], c_to[0], n_scaled[0], gx, ox)
                            && self.axis_synced(
                                next_eff_raw_y,
                                raw_n_to[1],
                                c_to[1],
                                n_scaled[1],
                                gy,
                                oy,
                            );
                    let cp_synced = (cp1_scaled[0] - map_coord(sx_abs(raw_cp1[0]))).abs() <= 1e-6
                        && (cp1_scaled[1] - map_coord(sy_abs(raw_cp1[1]))).abs() <= 1e-6;
                    let max_scaled_disp = (c_to[0] - prev_kx)
                        .hypot(c_to[1] - prev_ky)
                        .max((cp1_scaled[0] - prev_kx).hypot(cp1_scaled[1] - prev_ky));
                    let cp1_snapped = if upper == b'T' {
                        self.prev_q_con_dec.is_none() || self.prev_q_con_snapped
                    } else {
                        true
                    };
                    let con_snapped = start_con_snapped
                        && cp1_snapped
                        && (next_eff_raw_x - next_eff_base_x).abs() <= ARC_TRIG_SNAP_TOL
                        && (next_eff_raw_y - next_eff_base_y).abs() <= ARC_TRIG_SNAP_TOL;
                    if fp_dist_gt_1e3(&next_con_dec, c_to, end_synced_here, con_snapped)
                        || fp_dist_gt_1e3(&cp1_dec, cp1_scaled, cp_synced, con_snapped)
                        || !end_synced_here
                        || !cp_synced
                    {
                        dot_invalid = true;
                    }
                    let all_synced = start_synced && end_synced_here && cp_synced;
                    let (curve_arclen, curve_gt_1e4, axis_dec, collinear) = if is_nom_real {
                        (max_scaled_disp, max_scaled_disp > 1e-4, None, None)
                    } else {
                        let (dp1, _) = exact_scaled_rel(
                            &cp1_dec,
                            &prev_con_dec,
                            cp1_scaled,
                            [prev_kx, prev_ky],
                            all_synced,
                            con_snapped,
                        );
                        let (dp2, dec_end) = exact_scaled_rel(
                            &next_con_dec,
                            &prev_con_dec,
                            c_to,
                            [prev_kx, prev_ky],
                            all_synced,
                            con_snapped,
                        );
                        let (ax_step, ax_mono_state) = match dec_end.and_then(|_| {
                            axis_1d_curve_step(&prev_con_dec, &[&cp1_dec], &next_con_dec)
                        }) {
                            Some((st, state)) => (Some(st), state),
                            None => (None, AxisMonoState::Unknown),
                        };
                        let (len, gt_1e4) = match &ax_step {
                            Some(AxisStep::Dec(dx, dy)) => {
                                let l = dx.to_f64().unwrap_or(f64::INFINITY).abs() * scale_ax
                                    + dy.to_f64().unwrap_or(f64::INFINITY).abs() * scale_ay;
                                let gt = if dy.is_zero() && scale_ax == 1.0 {
                                    exact_abs_gt_scaled(dx, 100_000).unwrap_or(l > 1e-4)
                                } else if dx.is_zero() && scale_ay == 1.0 {
                                    exact_abs_gt_scaled(dy, 100_000).unwrap_or(l > 1e-4)
                                } else if (0.999e-4..=1.001e-4).contains(&l) {
                                    let (d, sc) = if dy.is_zero() {
                                        (dx, scale_ax)
                                    } else {
                                        (dy, scale_ay)
                                    };
                                    dec_scaled_cmp_1e4(d, sc)
                                        .map(|ord| ord == std::cmp::Ordering::Greater)
                                        .unwrap_or(l > 1e-4)
                                } else {
                                    l > 1e-4
                                };
                                (l, gt)
                            }
                            Some(AxisStep::RatX(r)) => {
                                let l = r.to_f64() * scale_ax;
                                let gt = if scale_ax == 1.0 {
                                    r.gt_1e4()
                                } else if (0.999e-4..=1.001e-4).contains(&l) {
                                    ExactRat::from_f64(scale_ax)
                                        .and_then(|s| r.mul(&s))
                                        .map(|p| p.gt_1e4())
                                        .unwrap_or(l > 1e-4)
                                } else {
                                    l > 1e-4
                                };
                                (l, gt)
                            }
                            Some(AxisStep::RatY(r)) => {
                                let l = r.to_f64() * scale_ay;
                                let gt = if scale_ay == 1.0 {
                                    r.gt_1e4()
                                } else if (0.999e-4..=1.001e-4).contains(&l) {
                                    ExactRat::from_f64(scale_ay)
                                        .and_then(|s| r.mul(&s))
                                        .map(|p| p.gt_1e4())
                                        .unwrap_or(l > 1e-4)
                                } else {
                                    l > 1e-4
                                };
                                (l, gt)
                            }
                            Some(AxisStep::UnscX {
                                approx,
                                lb,
                                strict_gt_lb,
                            }) => {
                                let l = *approx * scale_ax;
                                let gt = if l > 1.001e-4 {
                                    true
                                } else if scale_ax > 0.0
                                    && let Some(ord) = dec_scaled_cmp_1e4(lb, scale_ax)
                                {
                                    match ord {
                                        std::cmp::Ordering::Greater => true,
                                        std::cmp::Ordering::Equal if *strict_gt_lb => true,
                                        _ => l > 1e-4,
                                    }
                                } else {
                                    l > 1e-4
                                };
                                (l, gt)
                            }
                            Some(AxisStep::UnscY {
                                approx,
                                lb,
                                strict_gt_lb,
                            }) => {
                                let l = *approx * scale_ay;
                                let gt = if l > 1.001e-4 {
                                    true
                                } else if scale_ay > 0.0
                                    && let Some(ord) = dec_scaled_cmp_1e4(lb, scale_ay)
                                {
                                    match ord {
                                        std::cmp::Ordering::Greater => true,
                                        std::cmp::Ordering::Equal if *strict_gt_lb => true,
                                        _ => l > 1e-4,
                                    }
                                } else {
                                    l > 1e-4
                                };
                                (l, gt)
                            }
                            None => {
                                let l = quad_rel_arclen(dp1, dp2);
                                (l, l > 1e-4)
                            }
                        };
                        let col = if all_synced {
                            monotone_collinear_bezier_dirs(
                                [prev_kx, prev_ky],
                                c_to,
                                &[dp1],
                                dp2,
                                ax_mono_state,
                            )
                        } else {
                            None
                        };
                        (len, gt_1e4, ax_step, col)
                    };
                    let real_geom = curve_gt_1e4
                        || (max_scaled_disp > 0.0
                            && (!start_synced || !end_synced_here || !cp_synced));
                    let uc_pts = [[cur_ucx, cur_ucy], uc_cp1, [next_ucx, next_ucy]];
                    let uc_dec = [prev_con_dec, cp1_dec.clone(), next_con_dec];
                    let uc_dec_opt = con_snapped.then_some(uc_dec.as_slice());
                    let sc_pts = [[prev_kx, prev_ky], cp1_scaled, c_to];
                    let pt_synced = [start_synced, cp_synced, end_synced_here];
                    let check = FlatSegCheck::LineLike {
                        start_synced,
                        end_synced: end_synced_here,
                        con_start_dir: poly_tangent(&uc_pts, uc_dec_opt, false, 1e-3),
                        con_end_dir: poly_tangent(&uc_pts, uc_dec_opt, true, 1e-3),
                        sc_start_dir: bezier_scaled_tangent(
                            &uc_pts, uc_dec_opt, &sc_pts, &pt_synced, false, 1e-3,
                        ),
                        sc_end_dir: bezier_scaled_tangent(
                            &uc_pts, uc_dec_opt, &sc_pts, &pt_synced, true, 1e-3,
                        ),
                    };
                    self.cx = next_cx;
                    self.cy = next_cy;
                    self.kx = c_to[0];
                    self.ky = c_to[1];
                    self.base_ucx = next_base_ucx;
                    self.base_ucy = next_base_ucy;
                    self.raw_ucx = next_raw_ucx;
                    self.raw_ucy = next_raw_ucy;
                    self.skip_base_ucx = next_skip_base_ucx;
                    self.skip_base_ucy = next_skip_base_ucy;
                    self.skip_raw_ucx = next_skip_raw_ucx;
                    self.skip_raw_ucy = next_skip_raw_ucy;
                    self.raw_nx = raw_n_to[0];
                    self.raw_ny = raw_n_to[1];
                    self.prev_c_base = None;
                    self.prev_c_raw = None;
                    self.prev_c_scaled = None;
                    self.prev_c_nom = None;
                    self.prev_c_con_dec = None;
                    self.prev_c_con_snapped = false;
                    self.prev_q_base = Some(cp1_base);
                    self.prev_q_raw = Some(cp1_raw);
                    self.prev_q_scaled = Some(cp1_scaled);
                    self.prev_q_nom = Some(raw_cp1);
                    self.prev_q_con_dec = Some(cp1_dec);
                    self.prev_q_con_snapped = if upper == b'Q' {
                        !use_rel || start_con_snapped
                    } else {
                        start_con_snapped && cp1_snapped
                    };
                    (
                        is_nom_real,
                        real_geom,
                        curve_arclen,
                        axis_dec,
                        collinear,
                        check,
                    )
                }
                b'A' => {
                    self.prev_c_base = None;
                    self.prev_c_raw = None;
                    self.prev_c_scaled = None;
                    self.prev_c_nom = None;
                    self.prev_c_con_dec = None;
                    self.prev_c_con_snapped = false;
                    self.prev_q_base = None;
                    self.prev_q_raw = None;
                    self.prev_q_scaled = None;
                    self.prev_q_nom = None;
                    self.prev_q_con_dec = None;
                    self.prev_q_con_snapped = false;
                    let raw_n_to = [
                        if use_rel { self.raw_nx + a[5] } else { a[5] },
                        if use_rel { self.raw_ny + a[6] } else { a[6] },
                    ];
                    if use_rel {
                        self.nom_dec_x.push_rel(a_toks[5], a[5]);
                        self.nom_dec_y.push_rel(a_toks[6], a[6]);
                    } else {
                        self.nom_dec_x.set_abs(a_toks[5], a[5]);
                        self.nom_dec_y.set_abs(a_toks[6], a[6]);
                    }
                    let nom_dx_dec = self.nom_dec_x.cur.diff(&prev_nom_dec[0]);
                    let nom_dy_dec = self.nom_dec_y.cur.diff(&prev_nom_dec[1]);
                    let is_nom_real = dist_gt_exact_pow10(
                        raw_n_to[0] - self.raw_nx,
                        raw_n_to[1] - self.raw_ny,
                        Some(&nom_dx_dec),
                        Some(&nom_dy_dec),
                        100_000,
                        1e-4,
                    );
                    let next_cx = map_cx(a[5], self.cx);
                    let next_cy = map_cy(a[6], self.cy);
                    let next_base_ucx = map_uc(a[5], self.base_ucx);
                    let next_base_ucy = map_uc(a[6], self.base_ucy);
                    let next_raw_ucx = map_uc(a[5], self.raw_ucx);
                    let next_raw_ucy = map_uc(a[6], self.raw_ucy);
                    let next_skip_base_ucx = map_uc(a[5], self.skip_base_ucx);
                    let next_skip_base_ucy = map_uc(a[6], self.skip_base_ucy);
                    let next_skip_raw_ucx = map_uc(a[5], self.skip_raw_ucx);
                    let next_skip_raw_ucy = map_uc(a[6], self.skip_raw_ucy);
                    let emit_rx = map_coord((a[0] * gx).abs());
                    let emit_ry = map_coord((a[1] * gy).abs());
                    let orig_coinc = scaled
                        && if use_rel {
                            a[5] == 0.0 && a[6] == 0.0
                        } else if emit_rx <= 1e-5 || emit_ry <= 1e-5 {
                            false
                        } else {
                            let x_eq = self.c_dec_x.exact_eq(a_toks[5], a[5]).unwrap_or(
                                a[5] == self.c_orig_x && sx_abs(self.c_orig_x) == next_cx,
                            );
                            let y_eq = self.c_dec_y.exact_eq(a_toks[6], a[6]).unwrap_or(
                                a[6] == self.c_orig_y && sy_abs(self.c_orig_y) == next_cy,
                            );
                            x_eq && y_eq
                        };
                    let (real_geom, scaled_extent, axis_dec, collinear, check) = if orig_coinc {
                        if !use_rel {
                            self.c_orig_x = a[5];
                            self.c_orig_y = a[6];
                        }
                        (false, 0.0, None, None, FlatSegCheck::Diverged)
                    } else {
                        if use_rel {
                            self.c_orig_x += a[5];
                            self.c_orig_y += a[6];
                            self.c_dec_x.push_rel(a_toks[5], a[5]);
                            self.c_dec_y.push_rel(a_toks[6], a[6]);
                        } else {
                            self.c_orig_x = a[5];
                            self.c_orig_y = a[6];
                            self.c_dec_x.set_abs(a_toks[5], a[5]);
                            self.c_dec_y.set_abs(a_toks[6], a[6]);
                        }
                        if scaled && self.cx == next_cx && self.cy == next_cy {
                            self.raw_ucx = next_raw_ucx;
                            self.base_ucx = next_base_ucx;
                            if !use_rel {
                                self.skip_raw_ucx = next_raw_ucx;
                                self.skip_base_ucx = next_base_ucx;
                                self.con_dec_x.set_cur(self.c_dec_x.cur.clone());
                                self.skip_con_dec_x.set_cur(self.c_dec_x.cur.clone());
                            } else {
                                let shared_x = self.con_dec_x.cur_ptr_eq(&self.skip_con_dec_x);
                                self.con_dec_x.push_rel(a_toks[5], a[5]);
                                if gx == 0.0 {
                                    self.skip_raw_ucx = next_raw_ucx;
                                    self.skip_base_ucx = next_base_ucx;
                                    if shared_x {
                                        self.skip_con_dec_x.set_cur(self.con_dec_x.cur.clone());
                                    } else {
                                        self.skip_con_dec_x.push_rel(a_toks[5], a[5]);
                                    }
                                }
                            }
                            self.raw_ucy = next_raw_ucy;
                            self.base_ucy = next_base_ucy;
                            if !use_rel {
                                self.skip_raw_ucy = next_raw_ucy;
                                self.skip_base_ucy = next_base_ucy;
                                self.con_dec_y.set_cur(self.c_dec_y.cur.clone());
                                self.skip_con_dec_y.set_cur(self.c_dec_y.cur.clone());
                            } else {
                                let shared_y = self.con_dec_y.cur_ptr_eq(&self.skip_con_dec_y);
                                self.con_dec_y.push_rel(a_toks[6], a[6]);
                                if gy == 0.0 {
                                    self.skip_raw_ucy = next_raw_ucy;
                                    self.skip_base_ucy = next_base_ucy;
                                    if shared_y {
                                        self.skip_con_dec_y.set_cur(self.con_dec_y.cur.clone());
                                    } else {
                                        self.skip_con_dec_y.push_rel(a_toks[6], a[6]);
                                    }
                                }
                            }
                            (false, 0.0, None, None, FlatSegCheck::Diverged)
                        } else {
                            let emit_nx = map_coord(next_cx);
                            let emit_ny = map_coord(next_cy);
                            let emit_rot = map_coord(a[2]);
                            let sweep = if scaled && gx * gy < 0.0 {
                                a[4] == 0.0
                            } else {
                                a[4] != 0.0
                            };
                            let n_scaled = [
                                map_coord(sx_abs(raw_n_to[0])),
                                map_coord(sy_abs(raw_n_to[1])),
                            ];
                            match classify_kurbo_arc(
                                self.kx,
                                self.ky,
                                emit_rx,
                                emit_ry,
                                emit_rot,
                                a[3] != 0.0,
                                sweep,
                                emit_nx,
                                emit_ny,
                                if !is_nom_real || dot_mode {
                                    ArcLenMode::Exact
                                } else {
                                    ArcLenMode::None
                                },
                            ) {
                                KurboArcKind::Line(_) => {
                                    Self::advance_con_dec_axis(
                                        &mut self.con_dec_x,
                                        &mut self.skip_con_dec_x,
                                        a_toks[5],
                                        a[5],
                                        use_rel,
                                        false,
                                        (!use_rel).then_some(&self.c_dec_x.cur),
                                    );
                                    Self::advance_con_dec_axis(
                                        &mut self.con_dec_y,
                                        &mut self.skip_con_dec_y,
                                        a_toks[6],
                                        a[6],
                                        use_rel,
                                        false,
                                        (!use_rel).then_some(&self.c_dec_y.cur),
                                    );
                                    let (next_eff_base_x, next_eff_raw_x, next_con_dec_x) = self
                                        .eff_axis(
                                            next_base_ucx,
                                            next_raw_ucx,
                                            &self.con_dec_x.cur,
                                            next_skip_base_ucx,
                                            next_skip_raw_ucx,
                                            &self.skip_con_dec_x.cur,
                                            next_cx,
                                            gx,
                                            ox,
                                        );
                                    let (next_eff_base_y, next_eff_raw_y, next_con_dec_y) = self
                                        .eff_axis(
                                            next_base_ucy,
                                            next_raw_ucy,
                                            &self.con_dec_y.cur,
                                            next_skip_base_ucy,
                                            next_skip_raw_ucy,
                                            &self.skip_con_dec_y.cur,
                                            next_cy,
                                            gy,
                                            oy,
                                        );
                                    let next_ucx =
                                        Self::cand_coord(next_eff_base_x, next_eff_raw_x);
                                    let next_ucy =
                                        Self::cand_coord(next_eff_base_y, next_eff_raw_y);
                                    let uc_pts = [[cur_ucx, cur_ucy], [next_ucx, next_ucy]];
                                    let next_con_dec =
                                        [next_con_dec_x.clone(), next_con_dec_y.clone()];
                                    let line_min = if a[0] == 0.0 || a[1] == 0.0 {
                                        1e-3
                                    } else {
                                        1e-4
                                    };
                                    let end_synced_here = self.axis_synced(
                                        next_eff_raw_x,
                                        raw_n_to[0],
                                        emit_nx,
                                        n_scaled[0],
                                        gx,
                                        ox,
                                    ) && self.axis_synced(
                                        next_eff_raw_y,
                                        raw_n_to[1],
                                        emit_ny,
                                        n_scaled[1],
                                        gy,
                                        oy,
                                    );
                                    let con_snapped = start_con_snapped
                                        && (next_eff_raw_x - next_eff_base_x).abs()
                                            <= ARC_TRIG_SNAP_TOL
                                        && (next_eff_raw_y - next_eff_base_y).abs()
                                            <= ARC_TRIG_SNAP_TOL;
                                    let ([sdx, sdy], dec_step) = exact_scaled_rel(
                                        &next_con_dec,
                                        &prev_con_dec,
                                        [emit_nx, emit_ny],
                                        [prev_kx, prev_ky],
                                        start_synced && end_synced_here,
                                        con_snapped,
                                    );
                                    let seg_scaled_len = sdx.hypot(sdy);
                                    let axis_dec = dec_step
                                        .filter(|(dx, dy)| dx.is_zero() || dy.is_zero())
                                        .map(|(dx, dy)| AxisStep::Dec(dx, dy));
                                    if fp_dist_gt_1e3(
                                        &next_con_dec,
                                        [emit_nx, emit_ny],
                                        end_synced_here,
                                        con_snapped,
                                    ) || !end_synced_here
                                    {
                                        dot_invalid = true;
                                    }
                                    let real = seg_scaled_len > 1e-4
                                        || (seg_scaled_len > 0.0
                                            && (!start_synced || !end_synced_here));
                                    let sc_start_dir =
                                        unit_vec(prev_kx - emit_nx, prev_ky - emit_ny);
                                    let sc_end_dir = unit_vec(emit_nx - prev_kx, emit_ny - prev_ky);
                                    let line_collinear = if start_synced && end_synced_here {
                                        sc_start_dir.zip(sc_end_dir)
                                    } else {
                                        None
                                    };
                                    let uc_dec = [prev_con_dec, next_con_dec];
                                    let uc_dec_opt = con_snapped.then_some(uc_dec.as_slice());
                                    self.cx = next_cx;
                                    self.cy = next_cy;
                                    self.kx = emit_nx;
                                    self.ky = emit_ny;
                                    self.base_ucx = next_base_ucx;
                                    self.base_ucy = next_base_ucy;
                                    self.raw_ucx = next_raw_ucx;
                                    self.raw_ucy = next_raw_ucy;
                                    self.skip_base_ucx = next_skip_base_ucx;
                                    self.skip_base_ucy = next_skip_base_ucy;
                                    self.skip_raw_ucx = next_skip_raw_ucx;
                                    self.skip_raw_ucy = next_skip_raw_ucy;
                                    (
                                        real,
                                        seg_scaled_len,
                                        axis_dec,
                                        line_collinear,
                                        FlatSegCheck::LineLike {
                                            start_synced,
                                            end_synced: end_synced_here,
                                            con_start_dir: poly_tangent(
                                                &uc_pts, uc_dec_opt, false, line_min,
                                            ),
                                            con_end_dir: poly_tangent(
                                                &uc_pts, uc_dec_opt, true, line_min,
                                            ),
                                            sc_start_dir,
                                            sc_end_dir,
                                        },
                                    )
                                }
                                KurboArcKind::Coincident => {
                                    Self::advance_con_dec_axis(
                                        &mut self.con_dec_x,
                                        &mut self.skip_con_dec_x,
                                        a_toks[5],
                                        a[5],
                                        use_rel,
                                        false,
                                        (!use_rel).then_some(&self.c_dec_x.cur),
                                    );
                                    Self::advance_con_dec_axis(
                                        &mut self.con_dec_y,
                                        &mut self.skip_con_dec_y,
                                        a_toks[6],
                                        a[6],
                                        use_rel,
                                        false,
                                        (!use_rel).then_some(&self.c_dec_y.cur),
                                    );
                                    self.cx = next_cx;
                                    self.cy = next_cy;
                                    self.kx = emit_nx;
                                    self.ky = emit_ny;
                                    self.base_ucx = next_base_ucx;
                                    self.base_ucy = next_base_ucy;
                                    self.raw_ucx = next_raw_ucx;
                                    self.raw_ucy = next_raw_ucy;
                                    self.skip_base_ucx = next_skip_base_ucx;
                                    self.skip_base_ucy = next_skip_base_ucy;
                                    self.skip_raw_ucx = next_skip_raw_ucx;
                                    self.skip_raw_ucy = next_skip_raw_ucy;
                                    (false, 0.0, None, None, FlatSegCheck::Diverged)
                                }
                                KurboArcKind::Arc {
                                    end,
                                    len,
                                    over_budget: false,
                                    start_dir,
                                    end_dir,
                                } => {
                                    let step_dx = if end[0] == emit_nx || gx == 0.0 {
                                        0.0
                                    } else if !scaled || gx == 1.0 {
                                        end[0] - emit_nx
                                    } else {
                                        (end[0] - emit_nx) / gx
                                    };
                                    let step_dy = if end[1] == emit_ny || gy == 0.0 {
                                        0.0
                                    } else if !scaled || gy == 1.0 {
                                        end[1] - emit_ny
                                    } else {
                                        (end[1] - emit_ny) / gy
                                    };
                                    Self::advance_con_dec_axis(
                                        &mut self.con_dec_x,
                                        &mut self.skip_con_dec_x,
                                        a_toks[5],
                                        a[5],
                                        use_rel,
                                        false,
                                        (!use_rel).then_some(&self.c_dec_x.cur),
                                    );
                                    Self::advance_con_dec_axis(
                                        &mut self.con_dec_y,
                                        &mut self.skip_con_dec_y,
                                        a_toks[6],
                                        a[6],
                                        use_rel,
                                        false,
                                        (!use_rel).then_some(&self.c_dec_y.cur),
                                    );
                                    self.base_ucx = next_base_ucx;
                                    self.base_ucy = next_base_ucy;
                                    self.raw_ucx = next_raw_ucx + step_dx;
                                    self.raw_ucy = next_raw_ucy + step_dy;
                                    self.skip_base_ucx = next_skip_base_ucx;
                                    self.skip_base_ucy = next_skip_base_ucy;
                                    self.skip_raw_ucx = next_skip_raw_ucx + step_dx;
                                    self.skip_raw_ucy = next_skip_raw_ucy + step_dy;
                                    self.cx = end[0];
                                    self.cy = end[1];
                                    self.kx = end[0];
                                    self.ky = end[1];
                                    let (end_eff_base_x, end_eff_raw_x, end_con_dec_x) = self
                                        .eff_axis(
                                            self.base_ucx,
                                            self.raw_ucx,
                                            &self.con_dec_x.cur,
                                            self.skip_base_ucx,
                                            self.skip_raw_ucx,
                                            &self.skip_con_dec_x.cur,
                                            self.cx,
                                            gx,
                                            ox,
                                        );
                                    let (end_eff_base_y, end_eff_raw_y, end_con_dec_y) = self
                                        .eff_axis(
                                            self.base_ucy,
                                            self.raw_ucy,
                                            &self.con_dec_y.cur,
                                            self.skip_base_ucy,
                                            self.skip_raw_ucy,
                                            &self.skip_con_dec_y.cur,
                                            self.cy,
                                            gy,
                                            oy,
                                        );
                                    let end_synced_here = self.axis_synced(
                                        end_eff_raw_x,
                                        raw_n_to[0],
                                        end[0],
                                        n_scaled[0],
                                        gx,
                                        ox,
                                    ) && self.axis_synced(
                                        end_eff_raw_y,
                                        raw_n_to[1],
                                        end[1],
                                        n_scaled[1],
                                        gy,
                                        oy,
                                    );
                                    let end_con_snapped = (end_eff_raw_x - end_eff_base_x).abs()
                                        <= ARC_TRIG_SNAP_TOL
                                        && (end_eff_raw_y - end_eff_base_y).abs()
                                            <= ARC_TRIG_SNAP_TOL;
                                    let end_con_dec =
                                        [end_con_dec_x.clone(), end_con_dec_y.clone()];
                                    let chord = (end[0] - prev_kx).hypot(end[1] - prev_ky);
                                    let arc_extent = if !is_nom_real || dot_mode {
                                        len.max(chord)
                                    } else {
                                        chord.max(emit_rx.max(emit_ry))
                                    };
                                    arc_dot_len.add(arc_extent);
                                    let arc_visible = arc_extent > 1e-4;
                                    if arc_visible
                                        || arc_dot_len.total() > 1e-4
                                        || fp_dist_gt_1e3(
                                            &end_con_dec,
                                            end,
                                            end_synced_here,
                                            end_con_snapped,
                                        )
                                        || !end_synced_here
                                    {
                                        dot_invalid = true;
                                    }
                                    let real = arc_visible
                                        || (arc_extent > 0.0
                                            && (!start_synced || !end_synced_here));
                                    let check = if !(start_synced && end_synced_here) {
                                        FlatSegCheck::Diverged
                                    } else {
                                        FlatSegCheck::ArcChecked { start_dir, end_dir }
                                    };
                                    (real, arc_extent, None, None, check)
                                }
                                KurboArcKind::ZeroSegments { .. } => {
                                    (false, 0.0, None, None, FlatSegCheck::Diverged)
                                }
                                KurboArcKind::Arc {
                                    over_budget: true, ..
                                } => {
                                    Self::advance_con_dec_axis(
                                        &mut self.con_dec_x,
                                        &mut self.skip_con_dec_x,
                                        a_toks[5],
                                        a[5],
                                        use_rel,
                                        false,
                                        (!use_rel).then_some(&self.c_dec_x.cur),
                                    );
                                    Self::advance_con_dec_axis(
                                        &mut self.con_dec_y,
                                        &mut self.skip_con_dec_y,
                                        a_toks[6],
                                        a[6],
                                        use_rel,
                                        false,
                                        (!use_rel).then_some(&self.c_dec_y.cur),
                                    );
                                    let seg_scaled_len =
                                        (emit_nx - prev_kx).hypot(emit_ny - prev_ky);
                                    self.cx = next_cx;
                                    self.cy = next_cy;
                                    self.kx = emit_nx;
                                    self.ky = emit_ny;
                                    self.base_ucx = next_base_ucx;
                                    self.base_ucy = next_base_ucy;
                                    self.raw_ucx = next_raw_ucx;
                                    self.raw_ucy = next_raw_ucy;
                                    self.skip_base_ucx = next_skip_base_ucx;
                                    self.skip_base_ucy = next_skip_base_ucy;
                                    self.skip_raw_ucx = next_skip_raw_ucx;
                                    self.skip_raw_ucy = next_skip_raw_ucy;
                                    let (end_eff_base_x, end_eff_raw_x, end_con_dec_x) = self
                                        .eff_axis(
                                            self.base_ucx,
                                            self.raw_ucx,
                                            &self.con_dec_x.cur,
                                            self.skip_base_ucx,
                                            self.skip_raw_ucx,
                                            &self.skip_con_dec_x.cur,
                                            self.cx,
                                            gx,
                                            ox,
                                        );
                                    let (end_eff_base_y, end_eff_raw_y, end_con_dec_y) = self
                                        .eff_axis(
                                            self.base_ucy,
                                            self.raw_ucy,
                                            &self.con_dec_y.cur,
                                            self.skip_base_ucy,
                                            self.skip_raw_ucy,
                                            &self.skip_con_dec_y.cur,
                                            self.cy,
                                            gy,
                                            oy,
                                        );
                                    let end_synced_here = self.axis_synced(
                                        end_eff_raw_x,
                                        raw_n_to[0],
                                        emit_nx,
                                        n_scaled[0],
                                        gx,
                                        ox,
                                    ) && self.axis_synced(
                                        end_eff_raw_y,
                                        raw_n_to[1],
                                        emit_ny,
                                        n_scaled[1],
                                        gy,
                                        oy,
                                    );
                                    let end_con_snapped = (end_eff_raw_x - end_eff_base_x).abs()
                                        <= ARC_TRIG_SNAP_TOL
                                        && (end_eff_raw_y - end_eff_base_y).abs()
                                            <= ARC_TRIG_SNAP_TOL;
                                    let end_con_dec =
                                        [end_con_dec_x.clone(), end_con_dec_y.clone()];
                                    if fp_dist_gt_1e3(
                                        &end_con_dec,
                                        [emit_nx, emit_ny],
                                        end_synced_here,
                                        end_con_snapped,
                                    ) || seg_scaled_len > 1e-4
                                        || !end_synced_here
                                    {
                                        dot_invalid = true;
                                    }
                                    let real = seg_scaled_len > 1e-4
                                        || (seg_scaled_len > 0.0
                                            && (!start_synced || !end_synced_here));
                                    (real, seg_scaled_len, None, None, FlatSegCheck::Diverged)
                                }
                            }
                        }
                    };
                    self.raw_nx = raw_n_to[0];
                    self.raw_ny = raw_n_to[1];
                    (
                        is_nom_real,
                        real_geom,
                        scaled_extent,
                        axis_dec,
                        collinear,
                        check,
                    )
                }
                _ => {
                    self.prev_c_base = None;
                    self.prev_c_raw = None;
                    self.prev_c_scaled = None;
                    self.prev_c_nom = None;
                    self.prev_c_con_dec = None;
                    self.prev_c_con_snapped = false;
                    self.prev_q_base = None;
                    self.prev_q_raw = None;
                    self.prev_q_scaled = None;
                    self.prev_q_nom = None;
                    self.prev_q_con_dec = None;
                    self.prev_q_con_snapped = false;
                    (false, false, 0.0, None, None, FlatSegCheck::Diverged)
                }
            };
            let (cur_ebx, cur_erx, cur_dec_x) = self.eff_axis(
                self.base_ucx,
                self.raw_ucx,
                &self.con_dec_x.cur,
                self.skip_base_ucx,
                self.skip_raw_ucx,
                &self.skip_con_dec_x.cur,
                self.cx,
                gx,
                ox,
            );
            let (cur_eby, cur_ery, cur_dec_y) = self.eff_axis(
                self.base_ucy,
                self.raw_ucy,
                &self.con_dec_y.cur,
                self.skip_base_ucy,
                self.skip_raw_ucy,
                &self.skip_con_dec_y.cur,
                self.cy,
                gy,
                oy,
            );
            let cur_con_snapped = (cur_erx - cur_ebx).abs() <= ARC_TRIG_SNAP_TOL
                && (cur_ery - cur_eby).abs() <= ARC_TRIG_SNAP_TOL;
            let cur_con_dec_end = [cur_dec_x.clone(), cur_dec_y.clone()];
            let cur_synced_end = self.axis_synced(
                cur_erx,
                self.raw_nx,
                self.kx,
                map_coord(sx_abs(self.raw_nx)),
                gx,
                ox,
            ) && self.axis_synced(
                cur_ery,
                self.raw_ny,
                self.ky,
                map_coord(sy_abs(self.raw_ny)),
                gy,
                oy,
            );
            let push_axis_rat =
                |slot: &mut Option<ExactRat>, other: &mut ExactSum, r: &ExactRat| {
                    if let Some(cur) = slot.take() {
                        if let Some(sum) = cur.add(r) {
                            *slot = Some(sum);
                        } else {
                            other.add(cur.to_f64());
                            other.add(r.to_f64());
                        }
                    } else {
                        *slot = Some(r.clone());
                    }
                };
            let axis_unsc_sum = |dec: &DecVal,
                                 rat: &Option<ExactRat>,
                                 other: &ExactSum|
             -> (f64, Option<std::cmp::Ordering>) {
                let other_empty = other.exp.is_empty() && !other.overflow;
                if let Some(r) = rat {
                    let combined = if dec.is_zero() {
                        Some(r.clone())
                    } else {
                        ExactRat::from_dec_abs(dec).and_then(|dr| dr.add(r))
                    };
                    if let Some(c) = combined {
                        let f = other.total_with(c.to_f64(), 0.0);
                        let ord = other_empty.then(|| c.cmp_1e4());
                        (f, ord)
                    } else {
                        let f = other.total_with(dec.to_f64().unwrap_or(f64::INFINITY), r.to_f64());
                        (f, None)
                    }
                } else {
                    let f = other.total_with(dec.to_f64().unwrap_or(f64::INFINITY), 0.0);
                    let ord = if other_empty {
                        exact_abs_cmp_scaled(dec, 100_000).map(|c| c.cmp(&0))
                    } else {
                        None
                    };
                    (f, ord)
                }
            };
            let total_len_gt_1e4 = |dec_x: &DecVal,
                                    rat_x: &Option<ExactRat>,
                                    other_x: &ExactSum,
                                    strict_x: bool,
                                    dec_y: &DecVal,
                                    rat_y: &Option<ExactRat>,
                                    other_y: &ExactSum,
                                    strict_y: bool,
                                    other: &ExactSum|
             -> bool {
                use std::cmp::Ordering;
                let (dx_u, cmp_x) = axis_unsc_sum(dec_x, rat_x, other_x);
                let (dy_u, cmp_y) = axis_unsc_sum(dec_y, rat_y, other_y);
                let other_pos = other.overflow || other.total() > 0.0;
                let x_other_pos =
                    (strict_x || other_x.overflow || other_x.total() > 0.0) && scale_ax > 0.0;
                let y_other_pos =
                    (strict_y || other_y.overflow || other_y.total() > 0.0) && scale_ay > 0.0;
                let x_pos = (!dec_x.is_zero()
                    || rat_x.as_ref().is_some_and(|r| !r.num.is_zero())
                    || strict_x
                    || other_x.overflow
                    || other_x.total() > 0.0)
                    && scale_ax > 0.0;
                let y_pos = (!dec_y.is_zero()
                    || rat_y.as_ref().is_some_and(|r| !r.num.is_zero())
                    || strict_y
                    || other_y.overflow
                    || other_y.total() > 0.0)
                    && scale_ay > 0.0;
                // Non-negative monotonicity: once one axis reaches or exceeds 1e-4,
                // positive contributions on the other axis or 2D segments can never
                // undo the exceedance.
                if (scale_ax >= 1.0 && cmp_x == Some(Ordering::Greater))
                    || (scale_ay >= 1.0 && cmp_y == Some(Ordering::Greater))
                    || (scale_ax == 1.0
                        && cmp_x == Some(Ordering::Equal)
                        && (y_pos || other_pos || x_other_pos))
                    || (scale_ay == 1.0
                        && cmp_y == Some(Ordering::Equal)
                        && (x_pos || other_pos || y_other_pos))
                {
                    return true;
                }
                let extra_pos = other_pos || x_other_pos || y_other_pos;
                let approx_axes = dx_u * scale_ax + dy_u * scale_ay;
                if approx_axes.is_finite() {
                    if approx_axes > 1.001e-4 {
                        return true;
                    }
                    if approx_axes < 0.999e-4 && !extra_pos {
                        return false;
                    }
                }
                let axis_exact_rat_bounds =
                    |dec: &DecVal,
                     rat: &Option<ExactRat>,
                     scale_a: f64|
                     -> Option<(ExactRat, Option<ExactRat>, bool)> {
                        if scale_a == 0.0 {
                            let z = ExactRat::zero();
                            return Some((z.clone(), Some(z), false));
                        }
                        let (dec_lb, dec_ub, dec_tail) = ExactRat::from_dec_abs_bounds(dec)?;
                        let base_lb = match rat {
                            Some(r) => dec_lb.add(r)?,
                            None => dec_lb,
                        };
                        let base_ub = if !dec_tail {
                            Some(base_lb.clone())
                        } else {
                            dec_ub.and_then(|u| match rat {
                                Some(r) => u.add(r),
                                None => Some(u),
                            })
                        };
                        if scale_a == 1.0 {
                            Some((base_lb, base_ub, dec_tail))
                        } else {
                            let s = ExactRat::from_f64(scale_a)?;
                            let scaled_lb = base_lb.mul(&s)?;
                            let scaled_ub = if !dec_tail {
                                Some(scaled_lb.clone())
                            } else {
                                base_ub.and_then(|u| u.mul(&s))
                            };
                            Some((scaled_lb, scaled_ub, dec_tail))
                        }
                    };
                let rx = axis_exact_rat_bounds(dec_x, rat_x, scale_ax);
                let ry = axis_exact_rat_bounds(dec_y, rat_y, scale_ay);
                if let Some((ref rx_lb, _, rx_tail)) = rx {
                    match rx_lb.cmp_1e4() {
                        Ordering::Greater => return true,
                        Ordering::Equal if rx_tail || y_pos || other_pos || x_other_pos => {
                            return true;
                        }
                        _ => {}
                    }
                }
                if let Some((ref ry_lb, _, ry_tail)) = ry {
                    match ry_lb.cmp_1e4() {
                        Ordering::Greater => return true,
                        Ordering::Equal if ry_tail || x_pos || other_pos || y_other_pos => {
                            return true;
                        }
                        _ => {}
                    }
                }
                if let (Some((rx_lb, rx_ub, rx_tail)), Some((ry_lb, ry_ub, ry_tail))) = (rx, ry) {
                    let any_tail = rx_tail || ry_tail;
                    if let Some(sum_lb) = rx_lb.add(&ry_lb) {
                        match sum_lb.cmp_1e4() {
                            Ordering::Greater => return true,
                            Ordering::Equal => return any_tail || extra_pos,
                            Ordering::Less if !any_tail && !extra_pos => return false,
                            Ordering::Less => {}
                        }
                    }
                    if !extra_pos
                        && let (Some(xu), Some(yu)) = (rx_ub, ry_ub)
                        && let Some(sum_ub) = xu.add(&yu)
                    {
                        match sum_ub.cmp_1e4() {
                            Ordering::Less => return false,
                            Ordering::Equal if any_tail => return false,
                            _ => {}
                        }
                    }
                }
                // Exact sparse base-10 fallback when truncated cross-axis bounds
                // straddle `1e-4` (e.g. opposite-sign tails at chunk < -10).
                if let Some(ord) =
                    exact_axes_cmp_1e4(dec_x, rat_x, scale_ax, dec_y, rat_y, scale_ay)
                {
                    match ord {
                        Ordering::Greater => return true,
                        Ordering::Equal => return extra_pos,
                        Ordering::Less if !extra_pos => return false,
                        Ordering::Less => {}
                    }
                }
                other.total_with(dx_u * scale_ax, dy_u * scale_ay) > 1e-4
            };
            if is_nom_real {
                if first_seg.is_none() {
                    first_seg = Some(seg_check);
                }
                last_seg = Some(seg_check);
                post_saw_real_extent = false;
                post_all_synced_collinear = true;
                post_abs_dx_dec = DecVal::Zero;
                post_abs_dy_dec = DecVal::Zero;
                post_rat_x = None;
                post_rat_y = None;
                post_other_x_unsc = ExactSum::default();
                post_other_y_unsc = ExactSum::default();
                post_strict_x = false;
                post_strict_y = false;
                post_other_len = ExactSum::default();
                post_anchor = Some([self.kx, self.ky]);
                post_anchor_dec = Some(cur_con_dec_end);
                post_anchor_synced = cur_synced_end;
                post_anchor_snapped = cur_con_snapped;
            } else {
                let seg_has_pos = seg_real_geom
                    || seg_scaled_extent > 0.0
                    || matches!(
                        &axis_dec_step,
                        Some(AxisStep::UnscX {
                            strict_gt_lb: true,
                            ..
                        }) if scale_ax > 0.0
                    )
                    || matches!(
                        &axis_dec_step,
                        Some(AxisStep::UnscY {
                            strict_gt_lb: true,
                            ..
                        }) if scale_ay > 0.0
                    );
                if first_seg.is_none() {
                    match &axis_dec_step {
                        Some(AxisStep::Dec(dx_d, dy_d)) => {
                            pre_abs_dx_dec.add_abs(dx_d);
                            pre_abs_dy_dec.add_abs(dy_d);
                        }
                        Some(AxisStep::RatX(r)) => {
                            push_axis_rat(&mut pre_rat_x, &mut pre_other_x_unsc, r);
                        }
                        Some(AxisStep::RatY(r)) => {
                            push_axis_rat(&mut pre_rat_y, &mut pre_other_y_unsc, r);
                        }
                        Some(AxisStep::UnscX {
                            approx,
                            lb,
                            strict_gt_lb,
                        }) => {
                            pre_abs_dx_dec.add_abs(lb);
                            let excess = (*approx - lb.to_f64().unwrap_or(0.0).abs()).max(0.0);
                            if excess > 0.0 {
                                pre_other_x_unsc.add(excess);
                            }
                            if *strict_gt_lb {
                                pre_strict_x = true;
                            }
                        }
                        Some(AxisStep::UnscY {
                            approx,
                            lb,
                            strict_gt_lb,
                        }) => {
                            pre_abs_dy_dec.add_abs(lb);
                            let excess = (*approx - lb.to_f64().unwrap_or(0.0).abs()).max(0.0);
                            if excess > 0.0 {
                                pre_other_y_unsc.add(excess);
                            }
                            if *strict_gt_lb {
                                pre_strict_y = true;
                            }
                        }
                        None => pre_other_len.add(seg_scaled_extent),
                    }
                    let pre_len_gt = total_len_gt_1e4(
                        &pre_abs_dx_dec,
                        &pre_rat_x,
                        &pre_other_x_unsc,
                        pre_strict_x,
                        &pre_abs_dy_dec,
                        &pre_rat_y,
                        &pre_other_y_unsc,
                        pre_strict_y,
                        &pre_other_len,
                    );
                    let pre_disp = match (first_pt_scaled, first_con_dec.as_ref()) {
                        (Some(fp), Some(fdec)) => {
                            let ([ddx, ddy], _) = exact_scaled_rel(
                                &cur_con_dec_end,
                                fdec,
                                [self.kx, self.ky],
                                fp,
                                moveto_synced && cur_synced_end,
                                first_con_snapped && cur_con_snapped,
                            );
                            ddx.hypot(ddy)
                        }
                        (Some(fp), None) => (self.kx - fp[0]).hypot(self.ky - fp[1]),
                        _ => 0.0,
                    };
                    if seg_real_geom || pre_len_gt || pre_disp > 1e-4 {
                        pre_saw_real_extent = true;
                    }
                    if seg_has_pos
                        && !collinear_line_dirs
                            .is_some_and(|(sd, _)| dirs_match(Some(sd), target_u))
                    {
                        pre_all_synced_collinear = false;
                    }
                }
                if last_seg.is_some() {
                    match &axis_dec_step {
                        Some(AxisStep::Dec(dx_d, dy_d)) => {
                            post_abs_dx_dec.add_abs(dx_d);
                            post_abs_dy_dec.add_abs(dy_d);
                        }
                        Some(AxisStep::RatX(r)) => {
                            push_axis_rat(&mut post_rat_x, &mut post_other_x_unsc, r);
                        }
                        Some(AxisStep::RatY(r)) => {
                            push_axis_rat(&mut post_rat_y, &mut post_other_y_unsc, r);
                        }
                        Some(AxisStep::UnscX {
                            approx,
                            lb,
                            strict_gt_lb,
                        }) => {
                            post_abs_dx_dec.add_abs(lb);
                            let excess = (*approx - lb.to_f64().unwrap_or(0.0).abs()).max(0.0);
                            if excess > 0.0 {
                                post_other_x_unsc.add(excess);
                            }
                            if *strict_gt_lb {
                                post_strict_x = true;
                            }
                        }
                        Some(AxisStep::UnscY {
                            approx,
                            lb,
                            strict_gt_lb,
                        }) => {
                            post_abs_dy_dec.add_abs(lb);
                            let excess = (*approx - lb.to_f64().unwrap_or(0.0).abs()).max(0.0);
                            if excess > 0.0 {
                                post_other_y_unsc.add(excess);
                            }
                            if *strict_gt_lb {
                                post_strict_y = true;
                            }
                        }
                        None => post_other_len.add(seg_scaled_extent),
                    }
                    let post_len_gt = total_len_gt_1e4(
                        &post_abs_dx_dec,
                        &post_rat_x,
                        &post_other_x_unsc,
                        post_strict_x,
                        &post_abs_dy_dec,
                        &post_rat_y,
                        &post_other_y_unsc,
                        post_strict_y,
                        &post_other_len,
                    );
                    let post_disp = match (post_anchor, post_anchor_dec.as_ref()) {
                        (Some(ap), Some(adec)) => {
                            let ([ddx, ddy], _) = exact_scaled_rel(
                                &cur_con_dec_end,
                                adec,
                                [self.kx, self.ky],
                                ap,
                                post_anchor_synced && cur_synced_end,
                                post_anchor_snapped && cur_con_snapped,
                            );
                            ddx.hypot(ddy)
                        }
                        (Some(ap), None) => (self.kx - ap[0]).hypot(self.ky - ap[1]),
                        _ => 0.0,
                    };
                    if seg_real_geom || post_len_gt || post_disp > 1e-4 {
                        post_saw_real_extent = true;
                    }
                    if seg_has_pos
                        && !collinear_line_dirs
                            .is_some_and(|(_, ed)| dirs_match(Some(ed), target_v))
                    {
                        post_all_synced_collinear = false;
                    }
                }
            }
        }
        let end_n_scaled = [
            map_coord(sx_abs(self.raw_nx)),
            map_coord(sy_abs(self.raw_ny)),
        ];
        let (_, end_eff_raw_x, _) = self.eff_axis(
            self.base_ucx,
            self.raw_ucx,
            &self.con_dec_x.cur,
            self.skip_base_ucx,
            self.skip_raw_ucx,
            &self.skip_con_dec_x.cur,
            self.cx,
            gx,
            ox,
        );
        let (_, end_eff_raw_y, _) = self.eff_axis(
            self.base_ucy,
            self.raw_ucy,
            &self.con_dec_y.cur,
            self.skip_base_ucy,
            self.skip_raw_ucy,
            &self.skip_con_dec_y.cur,
            self.cy,
            gy,
            oy,
        );
        let end_synced =
            self.axis_synced(end_eff_raw_x, self.raw_nx, self.kx, end_n_scaled[0], gx, ox)
                && self.axis_synced(end_eff_raw_y, self.raw_ny, self.ky, end_n_scaled[1], gy, oy);
        let actual_u = match (first_pt_scaled, cap_start) {
            (Some(fp), Some(cs)) => unit_vec(
                map_coord(sx_abs(cs[0])) - fp[0],
                map_coord(sy_abs(cs[1])) - fp[1],
            ),
            _ => None,
        };
        let actual_v = cap_end.and_then(|ce| {
            unit_vec(
                map_coord(sx_abs(ce[0])) - self.kx,
                map_coord(sy_abs(ce[1])) - self.ky,
            )
        });
        let pre_first_real_move = pre_saw_real_extent && !pre_all_synced_collinear;
        let post_last_real_move = post_saw_real_extent && !post_all_synced_collinear;
        let start_ok = moveto_synced
            && !pre_first_real_move
            && match first_seg {
                Some(FlatSegCheck::ArcChecked { start_dir, .. }) => {
                    target_u.is_some() && arc_dir_ok(start_dir, actual_u)
                }
                Some(FlatSegCheck::LineLike {
                    start_synced,
                    end_synced,
                    con_start_dir,
                    sc_start_dir,
                    ..
                }) => {
                    start_synced
                        && end_synced
                        && target_u.is_some()
                        && dirs_match(con_start_dir, Some(nom_u))
                        && arc_dir_ok(sc_start_dir, target_u)
                        && (cap_start.is_none() || arc_dir_ok(sc_start_dir, actual_u))
                }
                Some(FlatSegCheck::Diverged) | None => false,
            };
        let end_ok = end_synced
            && !post_last_real_move
            && match last_seg {
                Some(FlatSegCheck::ArcChecked { end_dir, .. }) => {
                    target_v.is_some() && arc_dir_ok(end_dir, actual_v)
                }
                Some(FlatSegCheck::LineLike {
                    end_synced,
                    con_end_dir,
                    sc_end_dir,
                    ..
                }) => {
                    end_synced
                        && target_v.is_some()
                        && dirs_match(con_end_dir, Some(nom_v))
                        && arc_dir_ok(sc_end_dir, target_v)
                        && (cap_end.is_none() || arc_dir_ok(sc_end_dir, actual_v))
                }
                Some(FlatSegCheck::Diverged) | None => false,
            };
        SubpathEval {
            start_ok,
            end_ok,
            dot_ok: moveto_synced && !dot_invalid,
        }
    }
}

fn token_has_sub_milli_precision(s: &str) -> bool {
    let b = s.as_bytes();
    if b.iter().any(|&c| c == b'e' || c == b'E') {
        return true;
    }
    if let Some(dot) = b.iter().position(|&c| c == b'.') {
        let frac = &b[dot + 1..];
        let sig_end = frac.iter().rposition(|&c| c != b'0').map_or(0, |p| p + 1);
        return sig_end > 3;
    }
    false
}

pub(crate) fn path_has_sub_milli_precision(d: &str) -> bool {
    tokenize(d)
        .into_iter()
        .any(|t| matches!(t, Token::Num(s) if token_has_sub_milli_precision(s)))
}

/// Ensures no emitted SVG path contains an elliptical arc exceeding
/// `MAX_KURBO_ARC_SEGMENTS` cubic-Bezier segments or triggering `kurbo`'s
/// `sum_of_sq == 0.0` underflow panic. Returns `Cow::Borrowed(d)` with zero
/// rewriting whenever all arcs are already within budget (covering all normal
/// icon paths), and rewrites only offending paths with exact coordinates.
pub(crate) fn sanitize_arc_budget(d: &str) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    if !d.as_bytes().iter().any(|&b| b == b'A' || b == b'a') {
        return Cow::Borrowed(d);
    }
    let spanned = tokenize_spanned(d);
    if !path_needs_arc_sanitize(&spanned) {
        return Cow::Borrowed(d);
    }
    Cow::Owned(rewrite_path_arc_budget(d, &spanned))
}

fn path_needs_arc_sanitize(tokens: &[SpannedToken<'_>]) -> bool {
    let mut i = 0usize;
    let mut pending: Option<&str> = None;
    let mut cmd = 0u8;
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    let mut sx = 0.0_f64;
    let mut sy = 0.0_f64;

    while i < tokens.len() || pending.is_some() {
        if pending.is_none()
            && let Token::Cmd(c) = tokens[i].tok
        {
            cmd = c;
            i += 1;
        }
        if cmd == 0 {
            break;
        }
        let upper = cmd.to_ascii_uppercase();
        let rel = cmd != upper;
        let arity = arg_count(cmd);
        if arity == 0 {
            if upper == b'Z' && pending.is_none() {
                x = sx;
                y = sy;
                if i < tokens.len() && matches!(tokens[i].tok, Token::Num(_)) {
                    break;
                }
                continue;
            }
            break;
        }
        let mut a = [0.0_f64; 7];
        let mut valid_args = true;
        for (slot_idx, slot) in a.iter_mut().take(arity).enumerate() {
            let s = if let Some(rest) = pending.take() {
                rest
            } else if i < tokens.len() {
                match tokens[i].tok {
                    Token::Num(num_s) => {
                        i += 1;
                        num_s
                    }
                    Token::Cmd(_) => {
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
            } else if let Ok(v) = s.parse::<f64>() {
                *slot = v;
            } else {
                valid_args = false;
                break;
            }
        }
        if !valid_args {
            break;
        }
        let px = |v: f64| if rel { x + v } else { v };
        let py = |v: f64| if rel { y + v } else { v };

        match upper {
            b'M' => {
                x = px(a[0]);
                y = py(a[1]);
                sx = x;
                sy = y;
                cmd = if rel { b'l' } else { b'L' };
            }
            b'L' | b'T' => {
                x = px(a[0]);
                y = py(a[1]);
            }
            b'H' => x = px(a[0]),
            b'V' => y = py(a[0]),
            b'C' => {
                x = px(a[4]);
                y = py(a[5]);
            }
            b'S' | b'Q' => {
                x = px(a[2]);
                y = py(a[3]);
            }
            b'A' => {
                let (nx, ny) = (px(a[5]), py(a[6]));
                match classify_kurbo_arc(
                    x,
                    y,
                    a[0],
                    a[1],
                    a[2],
                    a[3] != 0.0,
                    a[4] != 0.0,
                    nx,
                    ny,
                    ArcLenMode::None,
                ) {
                    KurboArcKind::ZeroSegments { underflow: true }
                    | KurboArcKind::Arc {
                        over_budget: true, ..
                    } => return true,
                    KurboArcKind::ZeroSegments { underflow: false } => {}
                    KurboArcKind::Coincident | KurboArcKind::Line(_) => {
                        x = nx;
                        y = ny;
                    }
                    KurboArcKind::Arc {
                        end,
                        over_budget: false,
                        ..
                    } => {
                        x = end[0];
                        y = end[1];
                    }
                }
            }
            _ => {}
        }
    }
    false
}

/// Splices only offending elliptical arc groups (`OmitUnderflow` /
/// `DegradeToLine`) out of `d`, keeping all non-offending commands, subpaths,
/// and exact zero-sign tokens verbatim so unrelated safe arcs never drift.
fn rewrite_path_arc_budget(d: &str, tokens: &[SpannedToken<'_>]) -> String {
    let mut out = String::with_capacity(d.len() + 16);
    let mut i = 0usize;
    let mut pending: Option<&str> = None;
    let mut cmd = 0u8;
    let mut cmd_start = 0usize;
    let mut emitted_in_cmd = 0usize;
    let mut need_cmd: Option<u8> = None;
    let mut verbatim_start = 0usize;
    let mut last_valid_end = 0usize;
    let mut in_gap = false;
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    let mut sx = 0.0_f64;
    let mut sy = 0.0_f64;
    let mut ctl: Option<u8> = None;

    while i < tokens.len() || pending.is_some() {
        let mut saw_cmd_tok = false;
        if pending.is_none()
            && let Token::Cmd(c) = tokens[i].tok
        {
            cmd = c;
            cmd_start = tokens[i].start;
            emitted_in_cmd = 0;
            need_cmd = None;
            saw_cmd_tok = true;
            i += 1;
        }
        if cmd == 0 {
            break;
        }
        let upper = cmd.to_ascii_uppercase();
        let rel = cmd != upper;
        let arity = arg_count(cmd);
        if arity == 0 {
            if upper == b'Z' && pending.is_none() {
                if in_gap {
                    verbatim_start = cmd_start;
                    in_gap = false;
                }
                last_valid_end = cmd_start + 1;
                x = sx;
                y = sy;
                ctl = None;
                if i < tokens.len() && matches!(tokens[i].tok, Token::Num(_)) {
                    break;
                }
                continue;
            }
            break;
        }
        let mut a = [0.0_f64; 7];
        let mut valid_args = true;
        let mut group_start = 0usize;
        let mut group_end = last_valid_end;
        for (slot_idx, slot) in a.iter_mut().take(arity).enumerate() {
            let s = if let Some(rest) = pending.take() {
                rest
            } else if i < tokens.len() {
                let st = tokens[i];
                match st.tok {
                    Token::Num(num_s) => {
                        if slot_idx == 0 {
                            group_start = st.start;
                        }
                        group_end = st.end;
                        i += 1;
                        num_s
                    }
                    Token::Cmd(_) => {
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
            } else if let Ok(v) = s.parse::<f64>() {
                *slot = v;
            } else {
                valid_args = false;
                break;
            }
        }
        if !valid_args {
            break;
        }
        let px = |v: f64| if rel { x + v } else { v };
        let py = |v: f64| if rel { y + v } else { v };

        match upper {
            b'M' => {
                if in_gap {
                    verbatim_start = if saw_cmd_tok { cmd_start } else { group_start };
                    in_gap = false;
                }
                x = px(a[0]);
                y = py(a[1]);
                sx = x;
                sy = y;
                ctl = None;
                emitted_in_cmd += 1;
                last_valid_end = group_end;
                cmd = if rel { b'l' } else { b'L' };
            }
            b'L' => {
                if in_gap {
                    verbatim_start = if saw_cmd_tok { cmd_start } else { group_start };
                    in_gap = false;
                }
                x = px(a[0]);
                y = py(a[1]);
                ctl = None;
                emitted_in_cmd += 1;
                last_valid_end = group_end;
            }
            b'H' => {
                if in_gap {
                    verbatim_start = if saw_cmd_tok { cmd_start } else { group_start };
                    in_gap = false;
                }
                x = px(a[0]);
                ctl = None;
                emitted_in_cmd += 1;
                last_valid_end = group_end;
            }
            b'V' => {
                if in_gap {
                    verbatim_start = if saw_cmd_tok { cmd_start } else { group_start };
                    in_gap = false;
                }
                y = py(a[0]);
                ctl = None;
                emitted_in_cmd += 1;
                last_valid_end = group_end;
            }
            b'C' => {
                if in_gap {
                    verbatim_start = if saw_cmd_tok { cmd_start } else { group_start };
                    in_gap = false;
                }
                x = px(a[4]);
                y = py(a[5]);
                ctl = Some(b'C');
                emitted_in_cmd += 1;
                last_valid_end = group_end;
            }
            b'S' => {
                if in_gap {
                    verbatim_start = if saw_cmd_tok { cmd_start } else { group_start };
                    in_gap = false;
                }
                x = px(a[2]);
                y = py(a[3]);
                ctl = Some(b'C');
                emitted_in_cmd += 1;
                last_valid_end = group_end;
            }
            b'Q' => {
                if in_gap {
                    verbatim_start = if saw_cmd_tok { cmd_start } else { group_start };
                    in_gap = false;
                }
                x = px(a[2]);
                y = py(a[3]);
                ctl = Some(b'Q');
                emitted_in_cmd += 1;
                last_valid_end = group_end;
            }
            b'T' => {
                if in_gap {
                    verbatim_start = if saw_cmd_tok { cmd_start } else { group_start };
                    in_gap = false;
                }
                x = px(a[0]);
                y = py(a[1]);
                ctl = Some(b'Q');
                emitted_in_cmd += 1;
                last_valid_end = group_end;
            }
            b'A' => {
                let (nx, ny) = (px(a[5]), py(a[6]));
                let prev_ctl = ctl;
                ctl = None;
                match kurbo_arc_step(x, y, a[0], a[1], a[2], a[3] != 0.0, a[4] != 0.0, nx, ny) {
                    KurboArcStep::OmitUnderflow => {
                        if !in_gap {
                            let flush_end = if emitted_in_cmd == 0 {
                                cmd_start
                            } else {
                                last_valid_end
                            };
                            out.push_str(&d[verbatim_start..flush_end]);
                            in_gap = true;
                        }
                        if prev_ctl.is_some() {
                            let sx_cur = sanitize_svg_coord_signed(x);
                            let sy_cur = sanitize_svg_coord_signed(y);
                            out.push('L');
                            push_exact_signed_num(&mut out, sx_cur);
                            out.push(' ');
                            push_exact_signed_num(&mut out, sy_cur);
                            x = sx_cur;
                            y = sy_cur;
                        }
                        need_cmd = Some(cmd);
                    }
                    KurboArcStep::DegradeToLine => {
                        if !in_gap {
                            let flush_end = if emitted_in_cmd == 0 {
                                cmd_start
                            } else {
                                last_valid_end
                            };
                            out.push_str(&d[verbatim_start..flush_end]);
                            in_gap = true;
                        }
                        let ex = sanitize_svg_coord_signed(nx);
                        let ey = sanitize_svg_coord_signed(ny);
                        out.push('L');
                        push_exact_signed_num(&mut out, ex);
                        out.push(' ');
                        push_exact_signed_num(&mut out, ey);
                        x = ex;
                        y = ey;
                        need_cmd = Some(cmd);
                    }
                    KurboArcStep::KeepNoAdvance => {
                        if in_gap {
                            if let Some(c) = need_cmd.take() {
                                out.push(c as char);
                                verbatim_start = group_start;
                            } else {
                                verbatim_start = if emitted_in_cmd == 0 {
                                    cmd_start
                                } else {
                                    group_start
                                };
                            }
                            in_gap = false;
                        }
                        emitted_in_cmd += 1;
                        last_valid_end = group_end;
                    }
                    KurboArcStep::KeepAdvance(end) => {
                        if in_gap {
                            if let Some(c) = need_cmd.take() {
                                out.push(c as char);
                                verbatim_start = group_start;
                            } else {
                                verbatim_start = if emitted_in_cmd == 0 {
                                    cmd_start
                                } else {
                                    group_start
                                };
                            }
                            in_gap = false;
                        }
                        x = end[0];
                        y = end[1];
                        emitted_in_cmd += 1;
                        last_valid_end = group_end;
                    }
                }
            }
            _ => {}
        }
    }
    if !in_gap {
        out.push_str(&d[verbatim_start..last_valid_end]);
    }
    out
}

/// Scales SVG path coordinates by `(kx, ky)` about `(ox, oy)` while preserving
/// stroke width (direct port of upstream `line-motion.js::scalePath`).
///
/// Paths containing elliptical arcs (`A`/`a`) evaluate original-space endpoint
/// coincidence in exact base-10 arithmetic while scaling absolute coordinates
/// with `affine_scale` and relative displacements via `cur + d * k` so neither
/// decimal rounding residuals nor large finite origins distort arcs, omitting
/// any scaled arc that would underflow `kurbo`'s `sum_of_sq` check while
/// keeping nominal and consumer cursors independently synchronized.
pub(crate) fn scale_path_with_exact(d: &str, kx: f64, ky: f64, ox: f64, oy: f64) -> String {
    let tokens = tokenize(d);
    if tokens.iter().any(|t| matches!(t, Token::Cmd(b'A' | b'a'))) {
        return scale_path_with_arcs(&tokens, kx, ky, ox, oy, None);
    }
    let mut out = String::with_capacity(d.len() + 16);
    let mut cmd = 0u8;
    let mut i = 0;
    let mut need_cmd_emit = false;
    let mut has_point = false;

    let sx = |v: f64, rel: bool| {
        if kx == 1.0 {
            v
        } else if rel {
            v * kx
        } else {
            affine_scale(v, ox, kx)
        }
    };
    let sy = |v: f64, rel: bool| {
        if ky == 1.0 {
            v
        } else if rel {
            v * ky
        } else {
            affine_scale(v, oy, ky)
        }
    };
    let emit = |out: &mut String, v: f64| {
        push_exact_num(out, v);
    };

    while i < tokens.len() {
        if let Token::Cmd(c) = tokens[i] {
            cmd = c;
            i += 1;
            if arg_count(cmd) == 0 {
                out.push(c as char);
                need_cmd_emit = false;
                continue;
            }
            need_cmd_emit = true;
            if i >= tokens.len() || matches!(tokens[i], Token::Cmd(_)) {
                need_cmd_emit = false;
                continue;
            }
        }
        let n = arg_count(cmd);
        if n == 0 || i + n > tokens.len() {
            break;
        }
        let mut args = [0.0_f64; 7];
        let mut valid_args = true;
        for slot in args.iter_mut().take(n) {
            match tokens[i] {
                Token::Num(num_s) => {
                    *slot = num_s.parse::<f64>().unwrap_or(0.0);
                    i += 1;
                }
                Token::Cmd(_) => {
                    valid_args = false;
                    break;
                }
            }
        }
        if !valid_args {
            break;
        }
        if need_cmd_emit {
            out.push(cmd as char);
            need_cmd_emit = false;
        }
        let lower = cmd.to_ascii_lowercase();
        let rel = cmd != cmd.to_ascii_uppercase();
        // Per SVG path semantics, the first coordinate pair of an initial relative `m` is an
        // absolute position relative to `(0, 0)`, while subsequent implicit pairs and later `m`
        // commands remain relative displacements.
        let use_rel = if lower == b'm' && !has_point {
            false
        } else {
            rel
        };
        has_point = true;
        if lower == b'm' {
            cmd = if rel { b'l' } else { b'L' };
        }
        let last_is_alpha = out.as_bytes().last().is_some_and(u8::is_ascii_alphabetic);
        if !last_is_alpha {
            out.push(' ');
        }
        match lower {
            b'h' => emit(&mut out, sx(args[0], use_rel)),
            b'v' => emit(&mut out, sy(args[0], use_rel)),
            _ => {
                for (j, &val) in args.iter().take(n).enumerate() {
                    if j > 0 {
                        out.push(' ');
                    }
                    if j % 2 == 1 {
                        emit(&mut out, sy(val, use_rel));
                    } else {
                        emit(&mut out, sx(val, use_rel));
                    }
                }
            }
        }
    }
    out
}

/// Scales an unmutated SVG path `d` with exact coordinate emission while
/// directly injecting per-subpath Flat endcaps (`caps`) without rewriting
/// embedded relative `m` commands into unscaled `f64` strings.
///
/// End-cap `L` segments are emitted into the output stream without mutating
/// `cur_x/y`, `orig_x/y`, or exact base-10 `dec_x/y`, so subsequent embedded
/// relative `m` subpaths preserve both exact decimal coincidence (`R62`/`R63`)
/// and scaled sub-ULP displacements.
#[allow(clippy::too_many_arguments)]
pub(crate) fn scale_path_with_arcs_and_caps(
    d: &str,
    kx: f64,
    ky: f64,
    ox: f64,
    oy: f64,
    caps: &[SubpathCapPlan],
) -> String {
    let tokens = tokenize(d);
    scale_path_with_arcs(&tokens, kx, ky, ox, oy, Some(caps))
}

fn scale_path_with_arcs(
    tokens: &[Token<'_>],
    kx: f64,
    ky: f64,
    ox: f64,
    oy: f64,
    caps: Option<&[SubpathCapPlan]>,
) -> String {
    use crate::line_style::geom::{SvgCmd, write_cmds_with_precision};

    let sx_abs = |v: f64| affine_scale(v, ox, kx);
    let sy_abs = |v: f64| affine_scale(v, oy, ky);

    let mut scaled = Vec::with_capacity(tokens.len() / 2 + 1);
    let mut i = 0usize;
    let mut pending: Option<&str> = None;
    let mut cmd = 0u8;
    let mut has_point = false;
    let mut sub_idx: Option<usize> = None;
    let mut skip_dot_body = false;
    let mut after_z = false;
    let mut orig_x = 0.0_f64;
    let mut orig_y = 0.0_f64;
    let mut start_orig_x = 0.0_f64;
    let mut start_orig_y = 0.0_f64;
    let mut dec_x = AxisCoord::default();
    let mut dec_y = AxisCoord::default();
    let mut cur_x = 0.0_f64;
    let mut cur_y = 0.0_f64;
    let mut start_x = 0.0_f64;
    let mut start_y = 0.0_f64;
    let mut kurbo_x = 0.0_f64;
    let mut kurbo_y = 0.0_f64;
    let mut kurbo_start_x = 0.0_f64;
    let mut kurbo_start_y = 0.0_f64;
    let mut scaled_ctl: Option<(u8, f64, f64)> = None;

    let finish_subpath_cap = |scaled: &mut Vec<SvgCmd>, si: Option<usize>| {
        if let (Some(plans), Some(idx)) = (caps, si)
            && let Some(plan) = plans.get(idx)
            && let Some([ex, ey]) = plan.end_cap
        {
            scaled.push(SvgCmd {
                c: b'L',
                a: [
                    sanitize_svg_coord(sx_abs(ex)),
                    sanitize_svg_coord(sy_abs(ey)),
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                ],
                len: 2,
            });
        }
    };

    while i < tokens.len() || pending.is_some() {
        if pending.is_none()
            && let Token::Cmd(c) = tokens[i]
        {
            cmd = c;
            i += 1;
        }
        if cmd == 0 {
            break;
        }
        let upper = cmd.to_ascii_uppercase();
        let rel = cmd != upper;
        let arity = arg_count(cmd);
        if arity == 0 {
            if upper == b'Z' && pending.is_none() {
                if sub_idx.is_none() {
                    sub_idx = Some(0);
                }
                orig_x = start_orig_x;
                orig_y = start_orig_y;
                dec_x.close_subpath();
                dec_y.close_subpath();
                cur_x = start_x;
                cur_y = start_y;
                kurbo_x = kurbo_start_x;
                kurbo_y = kurbo_start_y;
                scaled_ctl = None;
                after_z = true;
                if !skip_dot_body {
                    scaled.push(SvgCmd {
                        c: b'Z',
                        a: [0.0; 7],
                        len: 0,
                    });
                }
                if i < tokens.len() && matches!(tokens[i], Token::Num(_)) {
                    break;
                }
                continue;
            }
            break;
        }
        let mut a = [0.0_f64; 7];
        let mut a_toks = [""; 7];
        let mut valid_args = true;
        for slot_idx in 0..arity {
            let s = if let Some(rest) = pending.take() {
                rest
            } else if i < tokens.len() {
                match tokens[i] {
                    Token::Num(num_s) => {
                        i += 1;
                        num_s
                    }
                    Token::Cmd(_) => {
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
                a[slot_idx] = if bytes[0] == b'1' { 1.0 } else { 0.0 };
                a_toks[slot_idx] = &s[..1];
                if bytes.len() > 1 {
                    pending = Some(&s[1..]);
                }
            } else if let Ok(v) = s.parse::<f64>() {
                a[slot_idx] = v;
                a_toks[slot_idx] = s;
            } else {
                valid_args = false;
                break;
            }
        }
        if !valid_args {
            break;
        }

        let use_rel = if upper == b'M' && !has_point {
            false
        } else {
            rel
        };
        has_point = true;

        let map_x = |v: f64, cur: f64| if use_rel { cur + v * kx } else { sx_abs(v) };
        let map_y = |v: f64, cur: f64| if use_rel { cur + v * ky } else { sy_abs(v) };

        if after_z && upper != b'M' {
            finish_subpath_cap(&mut scaled, sub_idx);
            let si = sub_idx.map_or(0, |k| k + 1);
            sub_idx = Some(si);
            skip_dot_body = false;
            after_z = false;
            scaled_ctl = None;
            let plan = caps.and_then(|c| c.get(si)).copied().unwrap_or_default();
            if let Some((p0, p1)) = plan.dot_span {
                scaled.push(SvgCmd {
                    c: b'M',
                    a: [
                        sanitize_svg_coord(sx_abs(p0[0])),
                        sanitize_svg_coord(sy_abs(p0[1])),
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                    ],
                    len: 2,
                });
                scaled.push(SvgCmd {
                    c: b'L',
                    a: [
                        sanitize_svg_coord(sx_abs(p1[0])),
                        sanitize_svg_coord(sy_abs(p1[1])),
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                    ],
                    len: 2,
                });
                skip_dot_body = true;
            } else if let Some([cx0, cy0]) = plan.start_cap {
                scaled.push(SvgCmd {
                    c: b'M',
                    a: [
                        sanitize_svg_coord(sx_abs(cx0)),
                        sanitize_svg_coord(sy_abs(cy0)),
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                    ],
                    len: 2,
                });
                scaled.push(SvgCmd {
                    c: b'L',
                    a: [kurbo_start_x, kurbo_start_y, 0.0, 0.0, 0.0, 0.0, 0.0],
                    len: 2,
                });
            } else {
                scaled.push(SvgCmd {
                    c: b'M',
                    a: [kurbo_start_x, kurbo_start_y, 0.0, 0.0, 0.0, 0.0, 0.0],
                    len: 2,
                });
            }
        }

        match upper {
            b'M' => {
                finish_subpath_cap(&mut scaled, sub_idx);
                let si = sub_idx.map_or(0, |k| k + 1);
                sub_idx = Some(si);
                skip_dot_body = false;
                after_z = false;
                if use_rel {
                    orig_x += a[0];
                    orig_y += a[1];
                    dec_x.move_rel(a_toks[0], a[0]);
                    dec_y.move_rel(a_toks[1], a[1]);
                } else {
                    orig_x = a[0];
                    orig_y = a[1];
                    dec_x.move_abs(a_toks[0], a[0]);
                    dec_y.move_abs(a_toks[1], a[1]);
                }
                start_orig_x = orig_x;
                start_orig_y = orig_y;
                cur_x = map_x(a[0], cur_x);
                cur_y = map_y(a[1], cur_y);
                start_x = cur_x;
                start_y = cur_y;
                let ex = sanitize_svg_coord(cur_x);
                let ey = sanitize_svg_coord(cur_y);
                kurbo_x = ex;
                kurbo_y = ey;
                kurbo_start_x = ex;
                kurbo_start_y = ey;
                scaled_ctl = None;
                let plan = caps.and_then(|c| c.get(si)).copied().unwrap_or_default();
                if let Some((p0, p1)) = plan.dot_span {
                    scaled.push(SvgCmd {
                        c: b'M',
                        a: [
                            sanitize_svg_coord(sx_abs(p0[0])),
                            sanitize_svg_coord(sy_abs(p0[1])),
                            0.0,
                            0.0,
                            0.0,
                            0.0,
                            0.0,
                        ],
                        len: 2,
                    });
                    scaled.push(SvgCmd {
                        c: b'L',
                        a: [
                            sanitize_svg_coord(sx_abs(p1[0])),
                            sanitize_svg_coord(sy_abs(p1[1])),
                            0.0,
                            0.0,
                            0.0,
                            0.0,
                            0.0,
                        ],
                        len: 2,
                    });
                    skip_dot_body = true;
                } else if let Some([cx0, cy0]) = plan.start_cap {
                    scaled.push(SvgCmd {
                        c: b'M',
                        a: [
                            sanitize_svg_coord(sx_abs(cx0)),
                            sanitize_svg_coord(sy_abs(cy0)),
                            0.0,
                            0.0,
                            0.0,
                            0.0,
                            0.0,
                        ],
                        len: 2,
                    });
                    scaled.push(SvgCmd {
                        c: b'L',
                        a: [ex, ey, 0.0, 0.0, 0.0, 0.0, 0.0],
                        len: 2,
                    });
                } else {
                    scaled.push(SvgCmd {
                        c: b'M',
                        a: [ex, ey, 0.0, 0.0, 0.0, 0.0, 0.0],
                        len: 2,
                    });
                }
                cmd = if rel { b'l' } else { b'L' };
            }
            b'L' => {
                if use_rel {
                    orig_x += a[0];
                    orig_y += a[1];
                    dec_x.push_rel(a_toks[0], a[0]);
                    dec_y.push_rel(a_toks[1], a[1]);
                } else {
                    orig_x = a[0];
                    orig_y = a[1];
                    dec_x.set_abs(a_toks[0], a[0]);
                    dec_y.set_abs(a_toks[1], a[1]);
                }
                cur_x = map_x(a[0], cur_x);
                cur_y = map_y(a[1], cur_y);
                let ex = sanitize_svg_coord(cur_x);
                let ey = sanitize_svg_coord(cur_y);
                kurbo_x = ex;
                kurbo_y = ey;
                scaled_ctl = None;
                if !skip_dot_body {
                    scaled.push(SvgCmd {
                        c: b'L',
                        a: [ex, ey, 0.0, 0.0, 0.0, 0.0, 0.0],
                        len: 2,
                    });
                }
            }
            b'H' => {
                if use_rel {
                    orig_x += a[0];
                    dec_x.push_rel(a_toks[0], a[0]);
                } else {
                    orig_x = a[0];
                    dec_x.set_abs(a_toks[0], a[0]);
                }
                cur_x = map_x(a[0], cur_x);
                let ex = sanitize_svg_coord(cur_x);
                let ey = sanitize_svg_coord(cur_y);
                kurbo_x = ex;
                kurbo_y = ey;
                scaled_ctl = None;
                if !skip_dot_body {
                    scaled.push(SvgCmd {
                        c: b'L',
                        a: [ex, ey, 0.0, 0.0, 0.0, 0.0, 0.0],
                        len: 2,
                    });
                }
            }
            b'V' => {
                if use_rel {
                    orig_y += a[0];
                    dec_y.push_rel(a_toks[0], a[0]);
                } else {
                    orig_y = a[0];
                    dec_y.set_abs(a_toks[0], a[0]);
                }
                cur_y = map_y(a[0], cur_y);
                let ex = sanitize_svg_coord(cur_x);
                let ey = sanitize_svg_coord(cur_y);
                kurbo_x = ex;
                kurbo_y = ey;
                scaled_ctl = None;
                if !skip_dot_body {
                    scaled.push(SvgCmd {
                        c: b'L',
                        a: [ex, ey, 0.0, 0.0, 0.0, 0.0, 0.0],
                        len: 2,
                    });
                }
            }
            b'C' => {
                let x1 = map_x(a[0], cur_x);
                let y1 = map_y(a[1], cur_y);
                let x2 = map_x(a[2], cur_x);
                let y2 = map_y(a[3], cur_y);
                if use_rel {
                    orig_x += a[4];
                    orig_y += a[5];
                    dec_x.push_rel(a_toks[4], a[4]);
                    dec_y.push_rel(a_toks[5], a[5]);
                } else {
                    orig_x = a[4];
                    orig_y = a[5];
                    dec_x.set_abs(a_toks[4], a[4]);
                    dec_y.set_abs(a_toks[5], a[5]);
                }
                cur_x = map_x(a[4], cur_x);
                cur_y = map_y(a[5], cur_y);
                let sx1 = sanitize_svg_coord(x1);
                let sy1 = sanitize_svg_coord(y1);
                let sx2 = sanitize_svg_coord(x2);
                let sy2 = sanitize_svg_coord(y2);
                let ex = sanitize_svg_coord(cur_x);
                let ey = sanitize_svg_coord(cur_y);
                kurbo_x = ex;
                kurbo_y = ey;
                scaled_ctl = Some((b'C', sx2, sy2));
                if !skip_dot_body {
                    scaled.push(SvgCmd {
                        c: b'C',
                        a: [sx1, sy1, sx2, sy2, ex, ey, 0.0],
                        len: 6,
                    });
                }
            }
            b'S' => {
                let (mx, my) = match scaled_ctl {
                    Some((b'C', cx, cy)) => (2.0 * kurbo_x - cx, 2.0 * kurbo_y - cy),
                    _ => (kurbo_x, kurbo_y),
                };
                let x2 = map_x(a[0], cur_x);
                let y2 = map_y(a[1], cur_y);
                if use_rel {
                    orig_x += a[2];
                    orig_y += a[3];
                    dec_x.push_rel(a_toks[2], a[2]);
                    dec_y.push_rel(a_toks[3], a[3]);
                } else {
                    orig_x = a[2];
                    orig_y = a[3];
                    dec_x.set_abs(a_toks[2], a[2]);
                    dec_y.set_abs(a_toks[3], a[3]);
                }
                cur_x = map_x(a[2], cur_x);
                cur_y = map_y(a[3], cur_y);
                let smx = sanitize_svg_coord(mx);
                let smy = sanitize_svg_coord(my);
                let sx2 = sanitize_svg_coord(x2);
                let sy2 = sanitize_svg_coord(y2);
                let ex = sanitize_svg_coord(cur_x);
                let ey = sanitize_svg_coord(cur_y);
                kurbo_x = ex;
                kurbo_y = ey;
                scaled_ctl = Some((b'C', sx2, sy2));
                if !skip_dot_body {
                    scaled.push(SvgCmd {
                        c: b'C',
                        a: [smx, smy, sx2, sy2, ex, ey, 0.0],
                        len: 6,
                    });
                }
            }
            b'Q' => {
                let x1 = map_x(a[0], cur_x);
                let y1 = map_y(a[1], cur_y);
                if use_rel {
                    orig_x += a[2];
                    orig_y += a[3];
                    dec_x.push_rel(a_toks[2], a[2]);
                    dec_y.push_rel(a_toks[3], a[3]);
                } else {
                    orig_x = a[2];
                    orig_y = a[3];
                    dec_x.set_abs(a_toks[2], a[2]);
                    dec_y.set_abs(a_toks[3], a[3]);
                }
                cur_x = map_x(a[2], cur_x);
                cur_y = map_y(a[3], cur_y);
                let sx1 = sanitize_svg_coord(x1);
                let sy1 = sanitize_svg_coord(y1);
                let ex = sanitize_svg_coord(cur_x);
                let ey = sanitize_svg_coord(cur_y);
                kurbo_x = ex;
                kurbo_y = ey;
                scaled_ctl = Some((b'Q', sx1, sy1));
                if !skip_dot_body {
                    scaled.push(SvgCmd {
                        c: b'Q',
                        a: [sx1, sy1, ex, ey, 0.0, 0.0, 0.0],
                        len: 4,
                    });
                }
            }
            b'T' => {
                let (mx, my) = match scaled_ctl {
                    Some((b'Q', cx, cy)) => (2.0 * kurbo_x - cx, 2.0 * kurbo_y - cy),
                    _ => (kurbo_x, kurbo_y),
                };
                if use_rel {
                    orig_x += a[0];
                    orig_y += a[1];
                    dec_x.push_rel(a_toks[0], a[0]);
                    dec_y.push_rel(a_toks[1], a[1]);
                } else {
                    orig_x = a[0];
                    orig_y = a[1];
                    dec_x.set_abs(a_toks[0], a[0]);
                    dec_y.set_abs(a_toks[1], a[1]);
                }
                cur_x = map_x(a[0], cur_x);
                cur_y = map_y(a[1], cur_y);
                let smx = sanitize_svg_coord(mx);
                let smy = sanitize_svg_coord(my);
                let ex = sanitize_svg_coord(cur_x);
                let ey = sanitize_svg_coord(cur_y);
                kurbo_x = ex;
                kurbo_y = ey;
                scaled_ctl = Some((b'Q', smx, smy));
                if !skip_dot_body {
                    scaled.push(SvgCmd {
                        c: b'Q',
                        a: [smx, smy, ex, ey, 0.0, 0.0, 0.0],
                        len: 4,
                    });
                }
            }
            b'A' => {
                scaled_ctl = None;
                let nx = map_x(a[5], cur_x);
                let ny = map_y(a[6], cur_y);
                let emit_rx = sanitize_svg_coord((a[0] * kx).abs());
                let emit_ry = sanitize_svg_coord((a[1] * ky).abs());
                let orig_coinc = if use_rel {
                    a[5] == 0.0 && a[6] == 0.0
                } else if emit_rx <= 1e-5 || emit_ry <= 1e-5 {
                    false
                } else {
                    let x_eq = dec_x
                        .exact_eq(a_toks[5], a[5])
                        .unwrap_or(a[5] == orig_x && sx_abs(orig_x) == nx);
                    let y_eq = dec_y
                        .exact_eq(a_toks[6], a[6])
                        .unwrap_or(a[6] == orig_y && sy_abs(orig_y) == ny);
                    x_eq && y_eq
                };
                if orig_coinc {
                    if !use_rel {
                        orig_x = a[5];
                        orig_y = a[6];
                    }
                    continue;
                }
                if use_rel {
                    orig_x += a[5];
                    orig_y += a[6];
                    dec_x.push_rel(a_toks[5], a[5]);
                    dec_y.push_rel(a_toks[6], a[6]);
                } else {
                    orig_x = a[5];
                    orig_y = a[6];
                    dec_x.set_abs(a_toks[5], a[5]);
                    dec_y.set_abs(a_toks[6], a[6]);
                }
                if cur_x == nx && cur_y == ny {
                    continue;
                }
                let emit_nx = sanitize_svg_coord(nx);
                let emit_ny = sanitize_svg_coord(ny);
                let emit_rot = sanitize_svg_coord(a[2]);
                if emit_rx == 0.0 || emit_ry == 0.0 {
                    cur_x = nx;
                    cur_y = ny;
                    if kurbo_x == emit_nx && kurbo_y == emit_ny {
                        continue;
                    }
                    kurbo_x = emit_nx;
                    kurbo_y = emit_ny;
                    if !skip_dot_body {
                        scaled.push(SvgCmd {
                            c: b'L',
                            a: [emit_nx, emit_ny, 0.0, 0.0, 0.0, 0.0, 0.0],
                            len: 2,
                        });
                    }
                    continue;
                }
                let large = if a[3] != 0.0 { 1.0 } else { 0.0 };
                let sweep_in = if a[4] != 0.0 { 1.0 } else { 0.0 };
                let sweep = if kx * ky < 0.0 {
                    1.0 - sweep_in
                } else {
                    sweep_in
                };
                match kurbo_arc_step(
                    kurbo_x,
                    kurbo_y,
                    emit_rx,
                    emit_ry,
                    emit_rot,
                    large != 0.0,
                    sweep != 0.0,
                    emit_nx,
                    emit_ny,
                ) {
                    KurboArcStep::OmitUnderflow => continue,
                    KurboArcStep::DegradeToLine => {
                        cur_x = nx;
                        cur_y = ny;
                        kurbo_x = emit_nx;
                        kurbo_y = emit_ny;
                        if !skip_dot_body {
                            scaled.push(SvgCmd {
                                c: b'L',
                                a: [emit_nx, emit_ny, 0.0, 0.0, 0.0, 0.0, 0.0],
                                len: 2,
                            });
                        }
                        continue;
                    }
                    KurboArcStep::KeepNoAdvance => {}
                    KurboArcStep::KeepAdvance(end) => {
                        cur_x = end[0];
                        cur_y = end[1];
                        kurbo_x = end[0];
                        kurbo_y = end[1];
                    }
                }
                if !skip_dot_body {
                    scaled.push(SvgCmd {
                        c: b'A',
                        a: [emit_rx, emit_ry, emit_rot, large, sweep, emit_nx, emit_ny],
                        len: 7,
                    });
                }
            }
            _ => {}
        }
    }
    finish_subpath_cap(&mut scaled, sub_idx);
    write_cmds_with_precision(&scaled, true)
}

/// Computes the midpoint of the control-point bounding box across one or more
/// SVG path strings (direct port of upstream `line-motion.js::pathCenter`),
/// expanding shorthand `S`/`s`/`T`/`t` reflected control points via `parse_path`.
pub(crate) fn path_center<'a>(paths: impl IntoIterator<Item = &'a str>) -> [f64; 2] {
    let mut x0 = f64::INFINITY;
    let mut y0 = f64::INFINITY;
    let mut x1 = f64::NEG_INFINITY;
    let mut y1 = f64::NEG_INFINITY;
    let mut add = |px: f64, py: f64| {
        if !(px.is_finite() && py.is_finite()) {
            return;
        }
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
        for cmd in crate::line_style::geom::parse_path(d) {
            let a = cmd.args();
            match cmd.c {
                b'M' | b'L' => add(a[0], a[1]),
                b'Q' => {
                    add(a[0], a[1]);
                    add(a[2], a[3]);
                }
                b'C' => {
                    add(a[0], a[1]);
                    add(a[2], a[3]);
                    add(a[4], a[5]);
                }
                b'A' => add(a[5], a[6]),
                _ => {}
            }
        }
    }

    if x0 <= x1 && y0 <= y1 {
        let rx = (((x0 + x1) * 0.5) * 1000.0).round() / 1000.0;
        let ry = (((y0 + y1) * 0.5) * 1000.0).round() / 1000.0;
        [
            if rx == 0.0 { 0.0 } else { rx },
            if ry == 0.0 { 0.0 } else { ry },
        ]
    } else {
        [12.0, 12.0]
    }
}

/// Estimates the geometric total arc length of an SVG path so `stroke-dasharray`
/// works identically across browsers and `resvg` without SVG2 `pathLength`.
///
/// Tracks the cursor directly against `svgtypes` / `kurbo` arc simplification
/// rules so zero-segment arcs leave `(x, y)` unchanged for both subsequent
/// absolute and relative commands.
pub(crate) fn path_length(d: &str) -> f64 {
    let tokens = tokenize(d);
    let mut i = 0usize;
    let mut pending: Option<&str> = None;
    let mut cmd = 0u8;
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    let mut sx = 0.0_f64;
    let mut sy = 0.0_f64;
    let mut ctl: Option<(u8, f64, f64)> = None;
    let mut total = 0.0_f64;

    while i < tokens.len() || pending.is_some() {
        if pending.is_none()
            && let Token::Cmd(c) = tokens[i]
        {
            cmd = c;
            i += 1;
        }
        if cmd == 0 {
            break;
        }
        let upper = cmd.to_ascii_uppercase();
        let rel = cmd != upper;
        let arity = arg_count(cmd);
        if arity == 0 {
            if upper == b'Z' && pending.is_none() {
                total += (sx - x).hypot(sy - y);
                x = sx;
                y = sy;
                ctl = None;
                if i < tokens.len() && matches!(tokens[i], Token::Num(_)) {
                    break;
                }
                continue;
            }
            break;
        }
        let mut a = [0.0_f64; 7];
        let mut valid_args = true;
        for (slot_idx, slot) in a.iter_mut().take(arity).enumerate() {
            let s = if let Some(rest) = pending.take() {
                rest
            } else if i < tokens.len() {
                match tokens[i] {
                    Token::Num(num_s) => {
                        i += 1;
                        num_s
                    }
                    Token::Cmd(_) => {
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
            } else if let Ok(v) = s.parse::<f64>() {
                *slot = v;
            } else {
                valid_args = false;
                break;
            }
        }
        if !valid_args {
            break;
        }
        let px = |v: f64| if rel { x + v } else { v };
        let py = |v: f64| if rel { y + v } else { v };

        match upper {
            b'M' => {
                x = px(a[0]);
                y = py(a[1]);
                sx = x;
                sy = y;
                cmd = if rel { b'l' } else { b'L' };
                ctl = None;
            }
            b'L' => {
                let (nx, ny) = (px(a[0]), py(a[1]));
                total += (nx - x).hypot(ny - y);
                x = nx;
                y = ny;
                ctl = None;
            }
            b'H' => {
                let nx = px(a[0]);
                total += (nx - x).abs();
                x = nx;
                ctl = None;
            }
            b'V' => {
                let ny = py(a[0]);
                total += (ny - y).abs();
                y = ny;
                ctl = None;
            }
            b'C' => {
                let (x1, y1, x2, y2, nx, ny) =
                    (px(a[0]), py(a[1]), px(a[2]), py(a[3]), px(a[4]), py(a[5]));
                total += cubic_len(x, y, x1, y1, x2, y2, nx, ny);
                x = nx;
                y = ny;
                ctl = Some((b'C', x2, y2));
            }
            b'S' => {
                let (x1, y1) = match ctl {
                    Some((b'C', cx, cy)) => (2.0 * x - cx, 2.0 * y - cy),
                    _ => (x, y),
                };
                let (x2, y2, nx, ny) = (px(a[0]), py(a[1]), px(a[2]), py(a[3]));
                total += cubic_len(x, y, x1, y1, x2, y2, nx, ny);
                x = nx;
                y = ny;
                ctl = Some((b'C', x2, y2));
            }
            b'Q' => {
                let (x1, y1, nx, ny) = (px(a[0]), py(a[1]), px(a[2]), py(a[3]));
                total += quad_len(x, y, x1, y1, nx, ny);
                x = nx;
                y = ny;
                ctl = Some((b'Q', x1, y1));
            }
            b'T' => {
                let (x1, y1) = match ctl {
                    Some((b'Q', qx, qy)) => (2.0 * x - qx, 2.0 * y - qy),
                    _ => (x, y),
                };
                let (nx, ny) = (px(a[0]), py(a[1]));
                total += quad_len(x, y, x1, y1, nx, ny);
                x = nx;
                y = ny;
                ctl = Some((b'Q', x1, y1));
            }
            b'A' => {
                let (nx, ny) = (px(a[5]), py(a[6]));
                ctl = None;
                match classify_kurbo_arc(
                    x,
                    y,
                    a[0],
                    a[1],
                    a[2],
                    a[3] != 0.0,
                    a[4] != 0.0,
                    nx,
                    ny,
                    ArcLenMode::Coarse,
                ) {
                    KurboArcKind::ZeroSegments { .. } => {}
                    KurboArcKind::Coincident => {
                        x = nx;
                        y = ny;
                    }
                    KurboArcKind::Line(chord) => {
                        total += chord;
                        x = nx;
                        y = ny;
                    }
                    KurboArcKind::Arc { end, len, .. } => {
                        total += len;
                        x = end[0];
                        y = end[1];
                    }
                }
            }
            _ => {}
        }
    }
    total
}

fn sample_arc_len(rx: f64, ry: f64, start_angle: f64, sweep_angle: f64) -> f64 {
    let steps = ((sweep_angle.abs() / 0.25).ceil() as usize).clamp(4, 32);
    let mut len = 0.0;
    let mut prev_x = rx * start_angle.cos();
    let mut prev_y = ry * start_angle.sin();
    for s in 1..=steps {
        let t = start_angle + sweep_angle * (s as f64 / steps as f64);
        let nx = rx * t.cos();
        let ny = ry * t.sin();
        len += (nx - prev_x).hypot(ny - prev_y);
        prev_x = nx;
        prev_y = ny;
    }
    if len.is_finite() { len } else { 0.0 }
}

fn cubic_len(x0: f64, y0: f64, x1: f64, y1: f64, x2: f64, y2: f64, x3: f64, y3: f64) -> f64 {
    const STEPS: usize = 12;
    let dx1 = x1 - x0;
    let dy1 = y1 - y0;
    let dx2 = x2 - x0;
    let dy2 = y2 - y0;
    let dx3 = x3 - x0;
    let dy3 = y3 - y0;
    let mut len = 0.0;
    let mut px = 0.0;
    let mut py = 0.0;
    for s in 1..=STEPS {
        let t = s as f64 / STEPS as f64;
        let u = 1.0 - t;
        let nx = 3.0 * u * u * t * dx1 + 3.0 * u * t * t * dx2 + t * t * t * dx3;
        let ny = 3.0 * u * u * t * dy1 + 3.0 * u * t * t * dy2 + t * t * t * dy3;
        len += (nx - px).hypot(ny - py);
        px = nx;
        py = ny;
    }
    len
}

fn quad_len(x0: f64, y0: f64, x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    const STEPS: usize = 10;
    let dx1 = x1 - x0;
    let dy1 = y1 - y0;
    let dx2 = x2 - x0;
    let dy2 = y2 - y0;
    let mut len = 0.0;
    let mut px = 0.0;
    let mut py = 0.0;
    for s in 1..=STEPS {
        let t = s as f64 / STEPS as f64;
        let u = 1.0 - t;
        let nx = 2.0 * u * t * dx1 + t * t * dx2;
        let ny = 2.0 * u * t * dy1 + t * t * dy2;
        len += (nx - px).hypot(ny - py);
        px = nx;
        py = ny;
    }
    len
}
