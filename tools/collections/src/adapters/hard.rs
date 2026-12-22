use std::collections::{BTreeMap, HashSet};
use std::f64::consts::PI;
use std::sync::OnceLock;

use oxc_allocator::Allocator;
use oxc_ast::ast::{
    Expression, JSXAttribute, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXChild,
    JSXElement, JSXExpression, ObjectPropertyKind, PropertyKey, Statement, UnaryOperator,
};
use oxc_parser::Parser;
use oxc_span::SourceType;
use regex::Regex;
use serde_json::{Map, Value};

use crate::adapters::common::{
    escape_xml_attr, find_jsx_elements_by_tag, jsx_ident_name, kebab_camel_first, parse_svg_font,
};
use crate::sources::{ExtractedCollection, ExtractedIcon, InsertionMap, PublisherAccess};

const BASE: f64 = 1.5;
const LIM: f64 = 2.8;
const LIM_LL: f64 = 4.6;
const CAP: f64 = 4.2;
const MIN_TURN: f64 = 15.0 * PI / 180.0;
const MAX_TURN: f64 = 165.0 * PI / 180.0;

fn only_file(access: &dyn PublisherAccess, pattern: &str) -> Result<String, String> {
    let files = access.list(pattern, &[])?;
    if files.len() != 1 {
        return Err(format!(
            "Expected exactly one publisher input for {pattern}, found {}",
            files.len()
        ));
    }
    Ok(files.into_iter().next().unwrap())
}

fn js_number_value(n: f64) -> Value {
    if n == 0.0 {
        return Value::Number(0i64.into());
    }
    if n.is_finite() && n.fract() == 0.0 && n >= i64::MIN as f64 && n <= i64::MAX as f64 {
        Value::Number((n as i64).into())
    } else {
        serde_json::json!(n)
    }
}

fn format_attr_value(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(u) = n.as_u64() {
                u.to_string()
            } else if let Some(f) = n.as_f64() {
                crate::adapters::common::format_js_number(f)
            } else {
                n.to_string()
            }
        }
        Value::Bool(b) => b.to_string(),
        _ => v.to_string(),
    }
}

fn eval_literal(expr: &Expression<'_>) -> Result<Value, String> {
    match expr {
        Expression::StringLiteral(s) => Ok(Value::String(s.value.display().to_string())),
        Expression::NumericLiteral(n) => Ok(js_number_value(n.value)),
        Expression::BooleanLiteral(b) => Ok(Value::Bool(b.value)),
        Expression::NullLiteral(_) => Ok(Value::Null),
        Expression::TemplateLiteral(t) if t.expressions.is_empty() => {
            let mut s = String::new();
            for q in &t.quasis {
                if let Some(c) = q.value.cooked {
                    s.push_str(&c.display().to_string());
                } else {
                    s.push_str(q.value.raw.as_str());
                }
            }
            Ok(Value::String(s))
        }
        Expression::UnaryExpression(u)
            if matches!(u.operator, UnaryOperator::UnaryNegation | UnaryOperator::UnaryPlus) =>
        {
            let v = eval_literal(&u.argument)?;
            let Some(num) = v.as_f64() else {
                return Err("Non-literal publisher icon data: UnaryExpression".to_string());
            };
            let res = if u.operator == UnaryOperator::UnaryNegation {
                -num
            } else {
                num
            };
            Ok(js_number_value(res))
        }
        Expression::ArrayExpression(arr) => {
            let mut out = Vec::with_capacity(arr.elements.len());
            for el in &arr.elements {
                let Some(e) = el.as_expression() else {
                    return Err("Sparse arrays are not supported in publisher icon data".to_string());
                };
                out.push(eval_literal(e)?);
            }
            Ok(Value::Array(out))
        }
        Expression::ObjectExpression(obj) => {
            let mut map = Map::new();
            for prop in &obj.properties {
                let ObjectPropertyKind::ObjectProperty(p) = prop else {
                    return Err(
                        "Unsupported object member in publisher icon data: spread".to_string(),
                    );
                };
                let key = match &p.key {
                    PropertyKey::StaticIdentifier(id) => id.name.to_string(),
                    PropertyKey::StaticStringLiteral(s) => s.value.display().to_string(),
                    _ => return Err("Unsupported object key in publisher icon data".to_string()),
                };
                map.insert(key, eval_literal(&p.value)?);
            }
            Ok(Value::Object(map))
        }
        _ => Err(
            "Non-literal publisher icon data; refusing to execute downloaded code".to_string(),
        ),
    }
}

#[derive(Clone, Debug)]
enum PathSeg {
    M([f64; 2]),
    L([f64; 2]),
    Q([f64; 2], [f64; 2]),
    C([f64; 2], [f64; 2], [f64; 2]),
    A {
        rx: f64,
        ry: f64,
        rot: f64,
        large: u8,
        sweep: u8,
        p: [f64; 2],
    },
    Z,
}

fn parse_path(d: &str) -> Option<Vec<PathSeg>> {
    static NUM_RE: OnceLock<Regex> = OnceLock::new();
    let num_re = NUM_RE.get_or_init(|| Regex::new(r"^[-+]?(?:\d*\.\d+|\d+\.?)(?:[eE][-+]?\d+)?").unwrap());
    let bytes = d.as_bytes();
    let mut index = 0usize;
    let mut command = 0u8;
    let mut current = [0.0f64, 0.0f64];
    let mut start = [0.0f64, 0.0f64];
    let mut last_c: Option<[f64; 2]> = None;
    let mut last_q: Option<[f64; 2]> = None;
    let mut out = Vec::new();

    let skip = |idx: &mut usize| {
        while *idx < bytes.len()
            && (bytes[*idx].is_ascii_whitespace() || bytes[*idx] == b',')
        {
            *idx += 1;
        }
    };
    let read_num = |idx: &mut usize| -> Option<f64> {
        skip(idx);
        let m = num_re.find(&d[*idx..])?;
        *idx += m.end();
        m.as_str().parse::<f64>().ok()
    };
    let read_flag = |idx: &mut usize| -> Option<u8> {
        skip(idx);
        let b = *bytes.get(*idx)?;
        *idx += 1;
        match b {
            b'0' => Some(0),
            b'1' => Some(1),
            _ => None,
        }
    };

    loop {
        skip(&mut index);
        if index >= bytes.len() {
            break;
        }
        if bytes[index].is_ascii_alphabetic() {
            command = bytes[index];
            index += 1;
        } else if command == 0 || command == b'z' || command == b'Z' {
            return None;
        }
        let upper = command.to_ascii_uppercase();
        let relative = command != upper;
        let pt = |x: f64, y: f64, cur: [f64; 2]| -> [f64; 2] {
            if relative {
                [cur[0] + x, cur[1] + y]
            } else {
                [x, y]
            }
        };
        match upper {
            b'Z' => {
                out.push(PathSeg::Z);
                current = start;
                last_c = None;
                last_q = None;
            }
            b'M' => {
                let x = read_num(&mut index)?;
                let y = read_num(&mut index)?;
                current = pt(x, y, current);
                start = current;
                out.push(PathSeg::M(current));
                command = if relative { b'l' } else { b'L' };
                last_c = None;
                last_q = None;
            }
            b'L' => {
                let x = read_num(&mut index)?;
                let y = read_num(&mut index)?;
                let p = pt(x, y, current);
                last_c = None;
                last_q = None;
                out.push(PathSeg::L(p));
                current = p;
            }
            b'H' => {
                let x = read_num(&mut index)?;
                let p = [if relative { current[0] + x } else { x }, current[1]];
                last_c = None;
                last_q = None;
                out.push(PathSeg::L(p));
                current = p;
            }
            b'V' => {
                let y = read_num(&mut index)?;
                let p = [current[0], if relative { current[1] + y } else { y }];
                last_c = None;
                last_q = None;
                out.push(PathSeg::L(p));
                current = p;
            }
            b'C' => {
                let c1 = pt(read_num(&mut index)?, read_num(&mut index)?, current);
                let c2 = pt(read_num(&mut index)?, read_num(&mut index)?, current);
                let p = pt(read_num(&mut index)?, read_num(&mut index)?, current);
                last_c = Some(c2);
                last_q = None;
                out.push(PathSeg::C(c1, c2, p));
                current = p;
            }
            b'S' => {
                let c1 = match last_c {
                    Some(lc) => [2.0 * current[0] - lc[0], 2.0 * current[1] - lc[1]],
                    None => current,
                };
                let c2 = pt(read_num(&mut index)?, read_num(&mut index)?, current);
                let p = pt(read_num(&mut index)?, read_num(&mut index)?, current);
                last_c = Some(c2);
                last_q = None;
                out.push(PathSeg::C(c1, c2, p));
                current = p;
            }
            b'Q' => {
                let q = pt(read_num(&mut index)?, read_num(&mut index)?, current);
                let p = pt(read_num(&mut index)?, read_num(&mut index)?, current);
                last_c = None;
                last_q = Some(q);
                out.push(PathSeg::Q(q, p));
                current = p;
            }
            b'T' => {
                let q = match last_q {
                    Some(lq) => [2.0 * current[0] - lq[0], 2.0 * current[1] - lq[1]],
                    None => current,
                };
                let p = pt(read_num(&mut index)?, read_num(&mut index)?, current);
                last_c = None;
                last_q = Some(q);
                out.push(PathSeg::Q(q, p));
                current = p;
            }
            b'A' => {
                let rx = read_num(&mut index)?;
                let ry = read_num(&mut index)?;
                let rot = read_num(&mut index)?;
                let large = read_flag(&mut index)?;
                let sweep = read_flag(&mut index)?;
                let p = pt(read_num(&mut index)?, read_num(&mut index)?, current);
                last_c = None;
                last_q = None;
                out.push(PathSeg::A {
                    rx,
                    ry,
                    rot,
                    large,
                    sweep,
                    p,
                });
                current = p;
            }
            _ => return None,
        }
    }
    Some(out)
}

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn vlen(a: [f64; 2]) -> f64 {
    let ax = a[0].abs();
    let ay = a[1].abs();
    let (hi, lo) = if ax >= ay { (ax, ay) } else { (ay, ax) };
    if hi == 0.0 {
        0.0
    } else {
        let r = lo / hi;
        hi * (1.0 + r * r).sqrt()
    }
}

fn norm(a: [f64; 2]) -> Option<[f64; 2]> {
    let l = vlen(a);
    if l < 1e-6 {
        None
    } else {
        Some([a[0] / l, a[1] / l])
    }
}

fn path_tangents(p0: [f64; 2], seg: &PathSeg) -> (Option<[f64; 2]>, Option<[f64; 2]>) {
    match *seg {
        PathSeg::Q(q, p) => (norm(sub(q, p0)), norm(sub(p, q))),
        PathSeg::C(c1, c2, p) => (
            norm(sub(c1, p0)).or_else(|| norm(sub(c2, p0))),
            norm(sub(p, c2)).or_else(|| norm(sub(p, c1))),
        ),
        PathSeg::A {
            rx,
            ry,
            large,
            sweep,
            p,
            ..
        } => {
            if (rx - ry).abs() > 1e-3 || large != 0 {
                return (None, None);
            }
            let chord = sub(p, p0);
            let dist = vlen(chord);
            if dist < 1e-6 || dist > 2.0 * rx + 1e-6 {
                return (None, None);
            }
            let height = (rx * rx - (dist / 2.0).powi(2)).max(0.0).sqrt();
            let mid = [(p0[0] + p[0]) / 2.0, (p0[1] + p[1]) / 2.0];
            let normal = [-chord[1] / dist, chord[0] / dist];
            let sign = if sweep == large { -1.0 } else { 1.0 };
            let center = [
                mid[0] + sign * height * normal[0],
                mid[1] + sign * height * normal[1],
            ];
            let tangent = |pt: [f64; 2]| -> [f64; 2] {
                let rad = sub(pt, center);
                if sweep != 0 {
                    [-rad[1] / rx, rad[0] / rx]
                } else {
                    [rad[1] / rx, -rad[0] / rx]
                }
            };
            (Some(tangent(p0)), Some(tangent(p)))
        }
        _ => (None, None),
    }
}

fn corner_points(p0: [f64; 2], seg: &PathSeg, long_line: bool) -> Option<Vec<[f64; 2]>> {
    let seg_p = match *seg {
        PathSeg::Q(_, p) | PathSeg::C(_, _, p) => p,
        PathSeg::A { rx, p, .. } => {
            let limit = if long_line { LIM_LL } else { LIM };
            if rx > limit {
                return None;
            }
            p
        }
        _ => return None,
    };
    let limit = if long_line { LIM_LL } else { LIM };
    let (Some(t0), Some(t1)) = path_tangents(p0, seg) else {
        return None;
    };
    let cross = t0[0] * t1[1] - t0[1] * t1[0];
    let turn = libm::acos((t0[0] * t1[0] + t0[1] * t1[1]).clamp(-1.0, 1.0));
    if turn > MAX_TURN {
        let chord = sub(seg_p, p0);
        let dist = vlen(chord);
        if !long_line
            || dist > CAP
            || dist < 1e-3
            || (t0[0] * chord[0] + t0[1] * chord[1]).abs() > dist * 0.2
        {
            return None;
        }
        let half = dist / 2.0;
        return Some(vec![
            [p0[0] + half * t0[0], p0[1] + half * t0[1]],
            [seg_p[0] + half * t0[0], seg_p[1] + half * t0[1]],
        ]);
    }
    if turn < MIN_TURN || cross.abs() < 1e-6 {
        return None;
    }
    let chord = sub(seg_p, p0);
    let a = (chord[0] * t1[1] - chord[1] * t1[0]) / cross;
    let b = (t0[0] * chord[1] - t0[1] * chord[0]) / cross;
    if a <= 1e-3 || b <= 1e-3 || a > limit || b > limit {
        return None;
    }
    Some(vec![[p0[0] + a * t0[0], p0[1] + a * t0[1]]])
}

fn num_text(v: f64) -> String {
    // Exact ECMA-262 `(+v.toFixed(3)).toString()` (exact binary64 -> decimal, round-half-away-from-zero).
    if !v.is_finite() || v == 0.0 {
        return "0".to_string();
    }
    let neg = v.is_sign_negative();
    let abs = v.abs();
    let bits = abs.to_bits();
    let exp_bits = ((bits >> 52) & 0x7ff) as i32;
    let frac_bits = bits & ((1u64 << 52) - 1);
    let (mantissa, exp): (u64, i32) = if exp_bits == 0 {
        (frac_bits, -1074)
    } else {
        ((1u64 << 52) | frac_bits, exp_bits - 1023 - 52)
    };
    let scaled: u128 = if exp >= 0 {
        if exp >= 60 {
            return format!("{v}");
        }
        ((mantissa as u128) << (exp as u32)) * 1000u128
    } else {
        let shift = (-exp) as u32;
        if shift > 64 {
            // |v| < 2^53 / 2^65 = 1/4096 => |v| * 1000 < 0.25 => rounds to 0.
            0
        } else {
            let num = (mantissa as u128) * 1000u128;
            let half = 1u128 << (shift - 1);
            (num + half) >> shift
        }
    };
    if scaled == 0 {
        return "0".to_string();
    }
    let int_part = scaled / 1000;
    let frac_part = scaled % 1000;
    let sign = if neg { "-" } else { "" };
    if frac_part == 0 {
        format!("{sign}{int_part}")
    } else {
        let frac = format!("{frac_part:03}");
        let trimmed = frac.trim_end_matches('0');
        format!("{sign}{int_part}.{trimmed}")
    }
}

fn pt_text(p: [f64; 2]) -> String {
    format!("{} {}", num_text(p[0]), num_text(p[1]))
}

fn sharpen_path(d: &str) -> String {
    let Some(segments) = parse_path(d) else {
        return d.to_string();
    };
    let is_straight = |seg: Option<&PathSeg>| {
        matches!(seg, None | Some(PathSeg::L(_) | PathSeg::M(_) | PathSeg::Z))
    };
    let mut current = [0.0, 0.0];
    let mut start = [0.0, 0.0];
    let mut changed = false;
    let mut output = String::new();
    for (idx, seg) in segments.iter().enumerate() {
        match *seg {
            PathSeg::Z => {
                output.push('Z');
                current = start;
            }
            PathSeg::M(p) => {
                output.push_str(&format!("M{}", pt_text(p)));
                current = p;
                start = p;
            }
            _ => {
                let prev = idx.checked_sub(1).and_then(|i| segments.get(i));
                let next = segments.get(idx + 1);
                let long_line = is_straight(prev) && is_straight(next);
                let seg_p = match *seg {
                    PathSeg::L(p) | PathSeg::Q(_, p) | PathSeg::C(_, _, p) | PathSeg::A { p, .. } => p,
                    _ => current,
                };
                if let Some(pts) = corner_points(current, seg, long_line) {
                    for pt in pts {
                        output.push_str(&format!("L{}", pt_text(pt)));
                    }
                    output.push_str(&format!("L{}", pt_text(seg_p)));
                    changed = true;
                } else {
                    match *seg {
                        PathSeg::L(p) => output.push_str(&format!("L{}", pt_text(p))),
                        PathSeg::Q(q, p) => {
                            output.push_str(&format!("Q{} {}", pt_text(q), pt_text(p)))
                        }
                        PathSeg::C(c1, c2, p) => output.push_str(&format!(
                            "C{} {} {}",
                            pt_text(c1),
                            pt_text(c2),
                            pt_text(p)
                        )),
                        PathSeg::A {
                            rx,
                            ry,
                            rot,
                            large,
                            sweep,
                            p,
                        } => output.push_str(&format!(
                            "A{} {} {} {large} {sweep} {}",
                            num_text(rx),
                            num_text(ry),
                            num_text(rot),
                            pt_text(p)
                        )),
                        _ => {}
                    }
                }
                current = seg_p;
            }
        }
    }
    if changed { output } else { d.to_string() }
}

fn sharpen_element(el: &Value) -> Value {
    let mut cloned = el.clone();
    let tag = cloned
        .get("tag")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if tag == "rect"
        && let Some(a) = cloned.get_mut("a").and_then(Value::as_object_mut)
        && a.get("rx").is_some_and(|v| match v {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
            Value::String(s) => !s.is_empty(),
            _ => true,
        })
    {
        a.shift_remove("rx");
        a.shift_remove("ry");
        return cloned;
    }
    if tag == "path"
        && let Some(d_str) = cloned
            .get("a")
            .and_then(|a| a.get("d"))
            .and_then(Value::as_str)
            .map(String::from)
    {
        let sharp_d = sharpen_path(&d_str);
        if sharp_d != d_str
            && let Some(a) = cloned.get_mut("a").and_then(Value::as_object_mut)
        {
            a.insert("d".to_string(), Value::String(sharp_d));
        }
    }
    cloned
}

fn render_iconoven_elements(elements: &[Value]) -> String {
    let mut out = String::new();
    for el in elements {
        let tag = el["tag"].as_str().unwrap_or("");
        let mut attrs = Vec::new();
        if let Some(a) = el.get("a").and_then(Value::as_object) {
            for (k, v) in a {
                let vs = format_attr_value(v);
                attrs.push(format!(r#"{k}="{vs}""#));
            }
        }
        let sw = el.get("sw").and_then(Value::as_f64).unwrap_or(BASE);
        let width = num_text(sw);
        out.push_str(&format!(
            r#"<{tag} {} style="fill:none;stroke:currentColor" stroke-width="{width}"/>"#,
            attrs.join(" ")
        ));
    }
    out
}

fn render_iconoven(icon: &Value, sharp: bool) -> String {
    let els_raw = icon["els"].as_array().cloned().unwrap_or_default();
    let elements: Vec<Value> = if sharp {
        els_raw.iter().map(sharpen_element).collect()
    } else {
        els_raw
    };
    let name = icon["name"].as_str().unwrap_or("");
    let id = format!("ico-{name}-stroke{}", if sharp { "-sh" } else { "" });
    let mut body = if let Some(badge) = icon.get("badge").filter(|b| b.is_object()) {
        let badge_els_raw = badge["els"].as_array().cloned().unwrap_or_default();
        let badge_els: Vec<Value> = if sharp {
            badge_els_raw.iter().map(sharpen_element).collect()
        } else {
            badge_els_raw
        };
        let cx = format_attr_value(&badge["cx"]);
        let cy = format_attr_value(&badge["cy"]);
        let r = format_attr_value(&badge["r"]);
        format!(
            r#"<mask id="{id}-bx" maskUnits="userSpaceOnUse" x="0" y="0" width="24" height="24"><rect width="24" height="24" fill="white"/><circle cx="{cx}" cy="{cy}" r="{r}" fill="black"/></mask><g mask="url(#{id}-bx)">{}</g>{}"#,
            render_iconoven_elements(&elements),
            render_iconoven_elements(&badge_els)
        )
    } else {
        render_iconoven_elements(&elements)
    };
    if sharp {
        body = format!(
            r#"<g stroke-linecap="square" stroke-linejoin="miter" stroke-miterlimit="2">{body}</g>"#
        );
    }
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke-linecap="round" stroke-linejoin="round" width="24" height="24" aria-hidden="true">{body}</svg>"#
    )
}

fn collect_iconoven(
    options: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    let pattern = options
        .get("dataFile")
        .and_then(Value::as_str)
        .unwrap_or("dist/chunk-*.js");
    let source_file = only_file(access, pattern)?;
    let code = String::from_utf8(access.read(&source_file)?)
        .map_err(|e| format!("{source_file}: {e}"))?;
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, &code, SourceType::jsx()).parse();
    if !parsed.diagnostics.is_empty() {
        return Err(format!("{source_file}: {}", parsed.diagnostics[0]));
    }
    static NAME_RE: OnceLock<Regex> = OnceLock::new();
    let name_re = NAME_RE.get_or_init(|| Regex::new(r"^[a-z0-9]+(?:-[a-z0-9]+)*$").unwrap());
    let mut icons = BTreeMap::new();
    let mut categories: InsertionMap<Vec<String>> = InsertionMap::new();
    for stmt in &parsed.program.body {
        let Statement::VariableDeclaration(vd) = stmt else {
            continue;
        };
        for decl in &vd.declarations {
            let Some(Expression::ObjectExpression(_)) = &decl.init else {
                continue;
            };
            let value = eval_literal(decl.init.as_ref().unwrap())?;
            let Some(name) = value.get("name").and_then(Value::as_str) else {
                continue;
            };
            if !value.get("els").is_some_and(Value::is_array) {
                continue;
            }
            if !name_re.is_match(name) {
                return Err(format!("Unexpected IconOven icon name: {name:?}"));
            }
            if icons.contains_key(name) {
                return Err(format!("Duplicate IconOven icon name: {name}"));
            }
            let sharp = format!("{name}-sharp");
            icons.insert(
                name.to_string(),
                ExtractedIcon {
                    svg: render_iconoven(&value, false),
                    source_file: source_file.clone(),
                    source_files: Vec::new(),
                },
            );
            icons.insert(
                sharp.clone(),
                ExtractedIcon {
                    svg: render_iconoven(&value, true),
                    source_file: source_file.clone(),
                    source_files: Vec::new(),
                },
            );
            if let Some(cat) = value.get("category").and_then(Value::as_str)
                && !cat.is_empty()
            {
                let list = categories.entry(cat.to_string()).or_default();
                list.push(name.to_string());
                list.push(sharp);
            }
        }
    }
    Ok(ExtractedCollection {
        icons,
        aliases: InsertionMap::new(),
        categories,
        info: Map::new(),
    })
}

fn is_lsicon_camel_attr(name: &str) -> bool {
    matches!(
        name,
        "baseProfile"
            | "clipPathUnits"
            | "gradientTransform"
            | "gradientUnits"
            | "markerHeight"
            | "markerUnits"
            | "markerWidth"
            | "maskContentUnits"
            | "maskUnits"
            | "patternContentUnits"
            | "patternTransform"
            | "patternUnits"
            | "preserveAspectRatio"
            | "viewBox"
    )
}

fn lsicon_jsx_attr_name(name: &str) -> String {
    if is_lsicon_camel_attr(name) {
        return name.to_string();
    }
    match name {
        "clipPath" => "clip-path".to_string(),
        "clipRule" => "clip-rule".to_string(),
        "fillOpacity" => "fill-opacity".to_string(),
        "fillRule" => "fill-rule".to_string(),
        "strokeDasharray" => "stroke-dasharray".to_string(),
        "strokeDashoffset" => "stroke-dashoffset".to_string(),
        "strokeLinecap" => "stroke-linecap".to_string(),
        "strokeLinejoin" => "stroke-linejoin".to_string(),
        "strokeMiterlimit" => "stroke-miterlimit".to_string(),
        "strokeOpacity" => "stroke-opacity".to_string(),
        "strokeWidth" => "stroke-width".to_string(),
        "xmlnsXlink" => "xmlns:xlink".to_string(),
        "xlinkHref" => "xlink:href".to_string(),
        other => kebab_camel_first(other),
    }
}

fn lsicon_attr_val(attr: &JSXAttribute<'_>) -> Result<String, String> {
    let Some(val) = &attr.value else {
        return Ok("true".to_string());
    };
    match val {
        JSXAttributeValue::StringLiteral(s) => Ok(s.value.display().to_string()),
        JSXAttributeValue::ExpressionContainer(c) => match &c.expression {
            JSXExpression::StringLiteral(s) => Ok(s.value.display().to_string()),
            JSXExpression::NumericLiteral(n) => Ok(crate::adapters::common::format_js_number(n.value)),
            JSXExpression::BooleanLiteral(b) => Ok(if b.value { "true" } else { "false" }.to_string()),
            _ => Err("Non-static JSX attribute".to_string()),
        },
        _ => Err("Unsupported JSX attribute value".to_string()),
    }
}

fn render_lsicon_jsx(
    el: &JSXElement<'_>,
    adjust_root: bool,
    file: &str,
    saw_view_box: &mut bool,
) -> Result<String, String> {
    let tag = jsx_ident_name(&el.opening_element.name)
        .ok_or_else(|| "Unsupported JSX node: expected an SVG element".to_string())?;
    let mut attrs: Vec<(String, String)> = Vec::new();
    for item in &el.opening_element.attributes {
        match item {
            JSXAttributeItem::SpreadAttribute(_) => continue,
            JSXAttributeItem::Attribute(a) => {
                let raw_name = match &a.name {
                    JSXAttributeName::Identifier(id) => id.name.as_str(),
                    _ => return Err("Unsupported JSX attribute form".to_string()),
                };
                attrs.push((lsicon_jsx_attr_name(raw_name), lsicon_attr_val(a)?));
            }
        }
    }
    if adjust_root && tag == "svg" {
        if let Some((_, vb)) = attrs.iter().find(|(k, _)| k == "viewBox") {
            let parts: Vec<f64> = vb
                .split(|c: char| c.is_ascii_whitespace() || c == ',')
                .filter(|s| !s.is_empty())
                .filter_map(|s| s.parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .collect();
            if parts.len() != 4 {
                return Err(format!("{file}: invalid viewBox {vb:?}"));
            }
            *saw_view_box = true;
            let w_val = crate::adapters::common::format_js_number(parts[2]);
            let h_val = crate::adapters::common::format_js_number(parts[3]);
            for (key, val) in [("width", w_val), ("height", h_val)] {
                if let Some(existing) = attrs.iter_mut().find(|(k, _)| k == key) {
                    existing.1 = val;
                } else {
                    attrs.push((key.to_string(), val));
                }
            }
            if !attrs.iter().any(|(k, _)| k == "xmlns") {
                attrs.push(("xmlns".to_string(), "http://www.w3.org/2000/svg".to_string()));
            }
        }
    }
    let attr_text: String = attrs
        .iter()
        .map(|(k, v)| format!(r#" {k}="{}""#, escape_xml_attr(v)))
        .collect();
    let mut children_out = Vec::new();
    for ch in &el.children {
        match ch {
            JSXChild::Text(t) => {
                let tr = t.value.trim();
                if !tr.is_empty() {
                    children_out.push(escape_xml_attr(tr));
                }
            }
            JSXChild::Element(sub) => {
                children_out.push(render_lsicon_jsx(sub, false, file, saw_view_box)?);
            }
            _ => return Err("Unsupported JSX child".to_string()),
        }
    }
    if el.closing_element.is_none() || children_out.is_empty() {
        Ok(format!("<{tag}{attr_text}/>"))
    } else {
        Ok(format!("<{tag}{attr_text}>{}</{tag}>", children_out.join("")))
    }
}

fn collect_lsicon(
    options: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    let pattern = options
        .get("componentGlob")
        .and_then(Value::as_str)
        .unwrap_or("components/*.tsx");
    let mut icons = BTreeMap::new();
    let mut categories: InsertionMap<Vec<String>> = InsertionMap::new();
    for file in access.list(pattern, &[])? {
        let base_raw = file.rsplit_once('/').map_or(file.as_str(), |(_, f)| f);
        let base = if base_raw.len() >= 4
            && base_raw.as_bytes()[base_raw.len() - 4..].eq_ignore_ascii_case(b".tsx")
        {
            &base_raw[..base_raw.len() - 4]
        } else {
            base_raw
        };
        let name = if let Some(s) = base.strip_suffix("FilledIcon") {
            format!("{}-filled", kebab_camel_first(s))
        } else if let Some(s) = base.strip_suffix("Icon") {
            format!("{}-outline", kebab_camel_first(s))
        } else {
            continue;
        };
        let source = String::from_utf8(access.read(&file)?).map_err(|e| format!("{file}: {e}"))?;
        let allocator = Allocator::default();
        let parsed = Parser::new(&allocator, &source, SourceType::tsx()).parse();
        if !parsed.diagnostics.is_empty() {
            return Err(format!("{file}: {}", parsed.diagnostics[0]));
        }
        let mut found = Vec::new();
        find_jsx_elements_by_tag(&parsed.program.body, "svg", &mut found);
        let Some(root) = found.first() else {
            return Err(format!("{file}: no inline <svg> element"));
        };
        let mut saw_view_box = false;
        let svg = render_lsicon_jsx(root, true, &file, &mut saw_view_box)?;
        if !saw_view_box {
            return Err(format!("{file}: <svg> has no viewBox"));
        }
        if icons.contains_key(&name) {
            return Err(format!("Duplicate lsicon name: {name} ({file})"));
        }
        let cat = if name.ends_with("-filled") {
            "Filled"
        } else {
            "Outline"
        };
        icons.insert(
            name.clone(),
            ExtractedIcon {
                svg,
                source_file: file,
                source_files: Vec::new(),
            },
        );
        categories.entry(cat.to_string()).or_default().push(name);
    }
    Ok(ExtractedCollection {
        icons,
        aliases: InsertionMap::new(),
        categories,
        info: Map::new(),
    })
}

fn collect_svg_font(
    options: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    let font_pattern = options["fontFile"]
        .as_str()
        .ok_or_else(|| "svg-font: missing adapterOptions.fontFile".to_string())?;
    let file = only_file(access, font_pattern)?;
    let xml = String::from_utf8(access.read(&file)?).map_err(|e| format!("{file}: {e}"))?;
    let parsed = parse_svg_font(&xml, &file)?;
    if parsed.font_attrs.is_empty() || parsed.face_attrs.is_empty() {
        return Err(format!("{file}: no <font>/<font-face> metrics"));
    }
    let units = parsed
        .face_attrs
        .get("units-per-em")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite());
    let ascent = parsed
        .face_attrs
        .get("ascent")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite());
    let descent = parsed
        .face_attrs
        .get("descent")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite());
    let default_adv = parsed
        .font_attrs
        .get("horiz-adv-x")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite());
    let (Some(_units), Some(ascent), Some(descent), Some(default_adv)) =
        (units, ascent, descent, default_adv)
    else {
        return Err(format!("{file}: incomplete font metrics"));
    };
    let height = ascent - descent;
    let skip: HashSet<String> = options
        .get("skipGlyphs")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let uppercase_suffix = options
        .get("uppercaseSuffix")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let skip_single = options.get("singleCharacter").and_then(Value::as_str) == Some("skip");
    static VALID_NAME: OnceLock<Regex> = OnceLock::new();
    let valid_re = VALID_NAME.get_or_init(|| Regex::new(r"^[a-z0-9]+(?:-[a-z0-9]+)*$").unwrap());

    let mut icons: BTreeMap<String, ExtractedIcon> = BTreeMap::new();
    let mut icon_order: Vec<String> = Vec::new();
    for g in parsed.glyphs {
        let glyph_name = g.get("glyph-name").map(String::as_str).unwrap_or("");
        let unicode = g.get("unicode").map(String::as_str).unwrap_or("");
        let Some(d) = g.get("d").filter(|s| !s.is_empty()) else {
            continue;
        };
        if skip.contains(glyph_name) {
            continue;
        }
        let mut name = if unicode.chars().count() > 1 {
            unicode.to_string()
        } else {
            glyph_name.strip_prefix('_').unwrap_or(glyph_name).to_string()
        };
        if name.is_empty() {
            continue;
        }
        if name.len() == 1 && name.as_bytes()[0].is_ascii_uppercase() && uppercase_suffix {
            name = format!("{}-upper-case", name.to_ascii_lowercase());
        } else if name.chars().count() == 1 && skip_single {
            continue;
        }
        name = kebab_camel_first(&name).replace('%', "");
        if name.is_empty() || !valid_re.is_match(&name) {
            continue;
        }
        let adv = g
            .get("horiz-adv-x")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(default_adv);
        let d_esc = d.replace('&', "&amp;").replace('"', "&quot;");
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="0 0 {} {}"><g transform="translate(0 {}) scale(1 -1)"><path fill="currentColor" d="{d_esc}"/></g></svg>"#,
            num_text(adv),
            num_text(height),
            num_text(adv),
            num_text(height),
            num_text(ascent),
        );
        if let Some(existing) = icons.get(&name) {
            if existing.svg == svg {
                continue;
            }
            let authored = kebab_camel_first(glyph_name.strip_prefix('_').unwrap_or(glyph_name))
                .replace('%', "");
            if valid_re.is_match(&authored) && !icons.contains_key(&authored) {
                name = authored;
            } else {
                let base = name.clone();
                let mut suffix = 2usize;
                while icons.contains_key(&format!("{base}-{suffix}")) {
                    suffix += 1;
                }
                name = format!("{base}-{suffix}");
            }
        }
        icon_order.push(name.clone());
        icons.insert(
            name,
            ExtractedIcon {
                svg,
                source_file: file.clone(),
                source_files: Vec::new(),
            },
        );
    }
    let mut categories = InsertionMap::new();
    let cat = options
        .get("category")
        .and_then(Value::as_str)
        .unwrap_or("Glyphs");
    if !icon_order.is_empty() {
        let mut ordered = InsertionMap::new();
        for name in icon_order {
            ordered.insert(name, ());
        }
        let keys: Vec<String> = ordered
            .into_js_ordered_vec()
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        categories.insert(cat.to_string(), keys);
    }
    Ok(ExtractedCollection {
        icons,
        aliases: InsertionMap::new(),
        categories,
        info: Map::new(),
    })
}

pub fn collect(
    entry: &Value,
    access: &mut dyn PublisherAccess,
) -> Result<ExtractedCollection, String> {
    let Some(options) = entry.get("adapterOptions").filter(|o| o.is_object()) else {
        let name = entry
            .get("info")
            .and_then(|i| i.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("hard");
        return Err(format!("{name}: adapterOptions are required"));
    };
    match options.get("format").and_then(Value::as_str) {
        Some("iconoven-js") => collect_iconoven(options, access),
        Some("lsicon-tsx") => collect_lsicon(options, access),
        Some("svg-font") => collect_svg_font(options, access),
        other => Err(format!("Unsupported hard adapter format: {other:?}")),
    }
}
