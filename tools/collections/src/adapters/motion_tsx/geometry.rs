use std::f64::consts::PI;
use std::sync::OnceLock;

use oxc_ast::ast::{
    Expression, JSXAttributeItem, JSXAttributeName, JSXAttributeValue, JSXChild, JSXElement,
    LogicalOperator,
};
use regex::Regex;

use crate::adapters::motion_tsx::value::{
    Env, JsVal, OrderedMap, call_val, eval_expr, extract_map_cb_body, jsx_tag_name,
    parse_float_prefix, unwrap_jsx_expr,
};

#[derive(Clone, Copy, Debug)]
pub struct BBox {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

impl BBox {
    pub fn empty() -> Self {
        Self {
            min_x: f64::INFINITY,
            min_y: f64::INFINITY,
            max_x: f64::NEG_INFINITY,
            max_y: f64::NEG_INFINITY,
        }
    }
    pub fn is_valid(&self) -> bool {
        self.min_x.is_finite()
            && self.min_y.is_finite()
            && self.max_x >= self.min_x
            && self.max_y >= self.min_y
    }
    pub fn add_point(&mut self, x: f64, y: f64) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        if x < self.min_x {
            self.min_x = x;
        }
        if x > self.max_x {
            self.max_x = x;
        }
        if y < self.min_y {
            self.min_y = y;
        }
        if y > self.max_y {
            self.max_y = y;
        }
    }
    pub fn merge(&mut self, src: Option<BBox>) {
        if let Some(s) = src
            && s.is_valid()
        {
            if s.min_x < self.min_x {
                self.min_x = s.min_x;
            }
            if s.min_y < self.min_y {
                self.min_y = s.min_y;
            }
            if s.max_x > self.max_x {
                self.max_x = s.max_x;
            }
            if s.max_y > self.max_y {
                self.max_y = s.max_y;
            }
        }
    }
}

fn add_cubic_1d(p0: f64, p1: f64, p2: f64, p3: f64, mut record: impl FnMut(f64)) {
    record(p0);
    record(p3);
    let a = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
    let b = 2.0 * (p0 - 2.0 * p1 + p2);
    let c = p1 - p0;
    let mut eval_at = |t: f64| {
        if t > 0.0 && t < 1.0 {
            let mt = 1.0 - t;
            record(
                mt * mt * mt * p0
                    + 3.0 * mt * mt * t * p1
                    + 3.0 * mt * t * t * p2
                    + t * t * t * p3,
            );
        }
    };
    if a.abs() < 1e-9 {
        if b.abs() > 1e-9 {
            eval_at(-c / b);
        }
    } else {
        let disc = b * b - 4.0 * a * c;
        if disc >= 0.0 {
            let s = disc.sqrt();
            eval_at((-b + s) / (2.0 * a));
            eval_at((-b - s) / (2.0 * a));
        }
    }
}

fn add_quad_1d(p0: f64, p1: f64, p2: f64, mut record: impl FnMut(f64)) {
    record(p0);
    record(p2);
    let denom = p0 - 2.0 * p1 + p2;
    if denom.abs() > 1e-9 {
        let t = (p0 - p1) / denom;
        if t > 0.0 && t < 1.0 {
            let mt = 1.0 - t;
            record(mt * mt * p0 + 2.0 * mt * t * p1 + t * t * p2);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn add_arc_bbox(
    b: &mut BBox,
    x1: f64,
    y1: f64,
    rx_in: f64,
    ry_in: f64,
    phi_deg: f64,
    large_arc: u8,
    sweep: u8,
    x2: f64,
    y2: f64,
) {
    b.add_point(x1, y1);
    b.add_point(x2, y2);
    let mut rx = rx_in.abs();
    let mut ry = ry_in.abs();
    if rx < 1e-9 || ry < 1e-9 || ((x1 - x2).abs() < 1e-9 && (y1 - y2).abs() < 1e-9) {
        return;
    }
    let phi = (phi_deg * PI) / 180.0;
    let (sin_phi, cos_phi) = libm::sincos(phi);
    let dx2 = (x1 - x2) / 2.0;
    let dy2 = (y1 - y2) / 2.0;
    let x1p = cos_phi * dx2 + sin_phi * dy2;
    let y1p = -sin_phi * dx2 + cos_phi * dy2;
    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let scale = lambda.sqrt();
        rx *= scale;
        ry *= scale;
    }
    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let x1p2 = x1p * x1p;
    let y1p2 = y1p * y1p;
    let num = (rx2 * ry2 - rx2 * y1p2 - ry2 * x1p2).max(0.0);
    let den = rx2 * y1p2 + ry2 * x1p2;
    if den < 1e-12 {
        return;
    }
    let coef = if large_arc == sweep { -1.0 } else { 1.0 } * (num / den).sqrt();
    let cxp = coef * ((rx * y1p) / ry);
    let cyp = coef * (-(ry * x1p) / rx);
    let cx = cos_phi * cxp - sin_phi * cyp + (x1 + x2) / 2.0;
    let cy = sin_phi * cxp + cos_phi * cyp + (y1 + y2) / 2.0;

    let angle_between = |ux: f64, uy: f64, vx: f64, vy: f64| -> f64 {
        let dot = ux * vx + uy * vy;
        let len = libm::hypot(ux, uy) * libm::hypot(vx, vy);
        if len < 1e-12 {
            return 0.0;
        }
        let clamped = (dot / len).clamp(-1.0, 1.0);
        let sign = if ux * vy - uy * vx < 0.0 { -1.0 } else { 1.0 };
        sign * libm::acos(clamped)
    };
    let theta1 = angle_between(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry);
    let mut dtheta = angle_between(
        (x1p - cxp) / rx,
        (y1p - cyp) / ry,
        (-x1p - cxp) / rx,
        (-y1p - cyp) / ry,
    );
    if sweep == 0 && dtheta > 0.0 {
        dtheta -= 2.0 * PI;
    }
    if sweep != 0 && dtheta < 0.0 {
        dtheta += 2.0 * PI;
    }
    let t_min = theta1.min(theta1 + dtheta);
    let t_max = theta1.max(theta1 + dtheta);
    let candidates = [
        libm::atan2(-ry * sin_phi, rx * cos_phi),
        libm::atan2(ry * cos_phi, rx * sin_phi),
    ];
    for base in candidates {
        for k in -4..=4 {
            let t = base + k as f64 * PI;
            if t >= t_min && t <= t_max {
                let (st, ct) = libm::sincos(t);
                b.add_point(
                    cx + cos_phi * rx * ct - sin_phi * ry * st,
                    cy + sin_phi * rx * ct + cos_phi * ry * st,
                );
            }
        }
    }
}

pub fn path_bbox(d: &str) -> Option<BBox> {
    if d.trim().is_empty() {
        return None;
    }
    static NUM_RE: OnceLock<Regex> = OnceLock::new();
    let num_re =
        NUM_RE.get_or_init(|| Regex::new(r"^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?").unwrap());
    let mut b = BBox::empty();
    let bytes = d.as_bytes();
    let len = bytes.len();
    let mut pos = 0usize;
    let mut cmd: u8 = 0;

    let skip_ws = |p: &mut usize| {
        while *p < len && (bytes[*p].is_ascii_whitespace() || bytes[*p] == b',') {
            *p += 1;
        }
    };
    let peek_is_cmd = |p: &mut usize| -> bool {
        skip_ws(p);
        *p < len && bytes[*p].is_ascii_alphabetic()
    };
    let read_num = |p: &mut usize| -> Option<f64> {
        skip_ws(p);
        if *p >= len {
            return None;
        }
        let m = num_re.find(&d[*p..])?;
        *p += m.end();
        m.as_str().parse::<f64>().ok()
    };
    let read_flag = |p: &mut usize| -> Option<u8> {
        skip_ws(p);
        if *p >= len {
            return None;
        }
        match bytes[*p] {
            b'0' => {
                *p += 1;
                Some(0)
            }
            b'1' => {
                *p += 1;
                Some(1)
            }
            _ => None,
        }
    };

    let mut cx = 0.0;
    let mut cy = 0.0;
    let mut sx = 0.0;
    let mut sy = 0.0;
    let mut last_cpx = 0.0;
    let mut last_cpy = 0.0;
    let mut last_cmd: u8 = 0;

    while pos < len {
        skip_ws(&mut pos);
        if pos >= len {
            break;
        }
        if bytes[pos].is_ascii_alphabetic() {
            cmd = bytes[pos];
            pos += 1;
        } else if cmd == 0 {
            break;
        }
        let rel = cmd.is_ascii_lowercase();
        let u = cmd.to_ascii_uppercase();
        if u == b'Z' {
            cx = sx;
            cy = sy;
            last_cmd = u;
            cmd = 0;
            continue;
        }
        let mut first_in_cmd = true;
        while pos < len {
            if !first_in_cmd && peek_is_cmd(&mut pos) {
                break;
            }
            first_in_cmd = false;
            match u {
                b'M' => {
                    let (Some(x), Some(y)) = (read_num(&mut pos), read_num(&mut pos)) else {
                        return b.is_valid().then_some(b);
                    };
                    let nx = if rel { cx + x } else { x };
                    let ny = if rel { cy + y } else { y };
                    b.add_point(nx, ny);
                    cx = nx;
                    cy = ny;
                    sx = cx;
                    sy = cy;
                    last_cmd = cmd;
                    cmd = if rel { b'l' } else { b'L' };
                    break;
                }
                b'L' => {
                    let (Some(x), Some(y)) = (read_num(&mut pos), read_num(&mut pos)) else {
                        return b.is_valid().then_some(b);
                    };
                    let nx = if rel { cx + x } else { x };
                    let ny = if rel { cy + y } else { y };
                    b.add_point(cx, cy);
                    b.add_point(nx, ny);
                    cx = nx;
                    cy = ny;
                    last_cmd = cmd;
                }
                b'H' => {
                    let Some(x) = read_num(&mut pos) else {
                        return b.is_valid().then_some(b);
                    };
                    let nx = if rel { cx + x } else { x };
                    b.add_point(cx, cy);
                    b.add_point(nx, cy);
                    cx = nx;
                    last_cmd = cmd;
                }
                b'V' => {
                    let Some(y) = read_num(&mut pos) else {
                        return b.is_valid().then_some(b);
                    };
                    let ny = if rel { cy + y } else { y };
                    b.add_point(cx, cy);
                    b.add_point(cx, ny);
                    cy = ny;
                    last_cmd = cmd;
                }
                b'C' => {
                    let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                        read_num(&mut pos),
                        read_num(&mut pos),
                        read_num(&mut pos),
                        read_num(&mut pos),
                        read_num(&mut pos),
                        read_num(&mut pos),
                    ) else {
                        return b.is_valid().then_some(b);
                    };
                    let ax1 = if rel { cx + x1 } else { x1 };
                    let ay1 = if rel { cy + y1 } else { y1 };
                    let ax2 = if rel { cx + x2 } else { x2 };
                    let ay2 = if rel { cy + y2 } else { y2 };
                    let ax = if rel { cx + x } else { x };
                    let ay = if rel { cy + y } else { y };
                    add_cubic_1d(cx, ax1, ax2, ax, |vx| b.add_point(vx, cy));
                    add_cubic_1d(cy, ay1, ay2, ay, |vy| b.add_point(cx, vy));
                    b.add_point(ax, ay);
                    last_cpx = ax2;
                    last_cpy = ay2;
                    cx = ax;
                    cy = ay;
                    last_cmd = cmd;
                }
                b'S' => {
                    let (Some(x2), Some(y2), Some(x), Some(y)) = (
                        read_num(&mut pos),
                        read_num(&mut pos),
                        read_num(&mut pos),
                        read_num(&mut pos),
                    ) else {
                        return b.is_valid().then_some(b);
                    };
                    let has_prev = matches!(last_cmd, b'C' | b'c' | b'S' | b's');
                    let ax1 = if has_prev { 2.0 * cx - last_cpx } else { cx };
                    let ay1 = if has_prev { 2.0 * cy - last_cpy } else { cy };
                    let ax2 = if rel { cx + x2 } else { x2 };
                    let ay2 = if rel { cy + y2 } else { y2 };
                    let ax = if rel { cx + x } else { x };
                    let ay = if rel { cy + y } else { y };
                    add_cubic_1d(cx, ax1, ax2, ax, |vx| b.add_point(vx, cy));
                    add_cubic_1d(cy, ay1, ay2, ay, |vy| b.add_point(cx, vy));
                    b.add_point(ax, ay);
                    last_cpx = ax2;
                    last_cpy = ay2;
                    cx = ax;
                    cy = ay;
                    last_cmd = cmd;
                }
                b'Q' => {
                    let (Some(x1), Some(y1), Some(x), Some(y)) = (
                        read_num(&mut pos),
                        read_num(&mut pos),
                        read_num(&mut pos),
                        read_num(&mut pos),
                    ) else {
                        return b.is_valid().then_some(b);
                    };
                    let ax1 = if rel { cx + x1 } else { x1 };
                    let ay1 = if rel { cy + y1 } else { y1 };
                    let ax = if rel { cx + x } else { x };
                    let ay = if rel { cy + y } else { y };
                    add_quad_1d(cx, ax1, ax, |vx| b.add_point(vx, cy));
                    add_quad_1d(cy, ay1, ay, |vy| b.add_point(cx, vy));
                    b.add_point(ax, ay);
                    last_cpx = ax1;
                    last_cpy = ay1;
                    cx = ax;
                    cy = ay;
                    last_cmd = cmd;
                }
                b'T' => {
                    let (Some(x), Some(y)) = (read_num(&mut pos), read_num(&mut pos)) else {
                        return b.is_valid().then_some(b);
                    };
                    let has_prev = matches!(last_cmd, b'Q' | b'q' | b'T' | b't');
                    let ax1 = if has_prev { 2.0 * cx - last_cpx } else { cx };
                    let ay1 = if has_prev { 2.0 * cy - last_cpy } else { cy };
                    let ax = if rel { cx + x } else { x };
                    let ay = if rel { cy + y } else { y };
                    add_quad_1d(cx, ax1, ax, |vx| b.add_point(vx, cy));
                    add_quad_1d(cy, ay1, ay, |vy| b.add_point(cx, vy));
                    b.add_point(ax, ay);
                    last_cpx = ax1;
                    last_cpy = ay1;
                    cx = ax;
                    cy = ay;
                    last_cmd = cmd;
                }
                b'A' => {
                    let (Some(rx), Some(ry), Some(rot), Some(large), Some(sweep), Some(x), Some(y)) = (
                        read_num(&mut pos),
                        read_num(&mut pos),
                        read_num(&mut pos),
                        read_flag(&mut pos),
                        read_flag(&mut pos),
                        read_num(&mut pos),
                        read_num(&mut pos),
                    ) else {
                        return b.is_valid().then_some(b);
                    };
                    let ax = if rel { cx + x } else { x };
                    let ay = if rel { cy + y } else { y };
                    add_arc_bbox(&mut b, cx, cy, rx, ry, rot, large, sweep, ax, ay);
                    cx = ax;
                    cy = ay;
                    last_cmd = cmd;
                }
                _ => return b.is_valid().then_some(b),
            }
            if peek_is_cmd(&mut pos) {
                break;
            }
        }
    }
    b.is_valid().then_some(b)
}

fn mul_mat(m1: [f64; 6], m2: [f64; 6]) -> [f64; 6] {
    [
        m1[0] * m2[0] + m1[2] * m2[1],
        m1[1] * m2[0] + m1[3] * m2[1],
        m1[0] * m2[2] + m1[2] * m2[3],
        m1[1] * m2[2] + m1[3] * m2[3],
        m1[0] * m2[4] + m1[2] * m2[5] + m1[4],
        m1[1] * m2[4] + m1[3] * m2[5] + m1[5],
    ]
}

fn parse_svg_transform_matrix(raw: &str) -> Option<[f64; 6]> {
    if raw.trim().is_empty() {
        return None;
    }
    static TF_RE: OnceLock<Regex> = OnceLock::new();
    let re = TF_RE.get_or_init(|| Regex::new(r"([a-zA-Z]+)\s*\(([^)]*)\)").unwrap());
    let mut mat = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let mut matched = false;
    for cap in re.captures_iter(raw) {
        let fn_name = cap[1].to_ascii_lowercase();
        let nums: Vec<f64> = cap[2]
            .trim()
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .collect();
        let next = match fn_name.as_str() {
            "translate" if !nums.is_empty() => Some([1.0, 0.0, 0.0, 1.0, nums[0], *nums.get(1).unwrap_or(&0.0)]),
            "scale" if !nums.is_empty() => Some([nums[0], 0.0, 0.0, *nums.get(1).unwrap_or(&nums[0]), 0.0, 0.0]),
            "rotate" if !nums.is_empty() => {
                let rad = (nums[0] * PI) / 180.0;
                let (s, c) = libm::sincos(rad);
                if nums.len() >= 3 {
                    let (cx, cy) = (nums[1], nums[2]);
                    Some(mul_mat(
                        [1.0, 0.0, 0.0, 1.0, cx, cy],
                        mul_mat([c, s, -s, c, 0.0, 0.0], [1.0, 0.0, 0.0, 1.0, -cx, -cy]),
                    ))
                } else {
                    Some([c, s, -s, c, 0.0, 0.0])
                }
            }
            "skewx" if !nums.is_empty() => {
                Some([1.0, 0.0, libm::tan((nums[0] * PI) / 180.0), 1.0, 0.0, 0.0])
            }
            "skewy" if !nums.is_empty() => {
                Some([1.0, libm::tan((nums[0] * PI) / 180.0), 0.0, 1.0, 0.0, 0.0])
            }
            "matrix" if nums.len() >= 6 => Some([nums[0], nums[1], nums[2], nums[3], nums[4], nums[5]]),
            _ => None,
        };
        if let Some(m) = next {
            mat = mul_mat(mat, m);
            matched = true;
        }
    }
    matched.then_some(mat)
}

fn transform_bbox(b: BBox, mat: [f64; 6]) -> BBox {
    let mut out = BBox::empty();
    for x in [b.min_x, b.max_x] {
        for y in [b.min_y, b.max_y] {
            out.add_point(
                mat[0] * x + mat[2] * y + mat[4],
                mat[1] * x + mat[3] * y + mat[5],
            );
        }
    }
    out
}

fn is_non_rendered_tag(tag: &str) -> bool {
    matches!(
        tag,
        "defs" | "clipPath" | "mask" | "title" | "desc" | "pattern" | "filter"
    )
}

pub fn compute_jsx_elem_bbox<'a>(
    el: &'a JSXElement<'a>,
    env: &Env<'a>,
    apply_own_transform: bool,
) -> Option<BBox> {
    let tag = jsx_tag_name(&el.opening_element.name);
    if is_non_rendered_tag(&tag) {
        return None;
    }
    let get_attr = |name: &str| -> JsVal<'a> {
        for attr in &el.opening_element.attributes {
            let JSXAttributeItem::Attribute(a) = attr else {
                continue;
            };
            let JSXAttributeName::Identifier(id) = &a.name else {
                continue;
            };
            if id.name != name {
                continue;
            }
            return match &a.value {
                None => JsVal::Bool(true),
                Some(JSXAttributeValue::StringLiteral(s)) => {
                    JsVal::Str(s.value.display().to_string())
                }
                Some(JSXAttributeValue::ExpressionContainer(c)) => {
                    unwrap_jsx_expr(&c.expression).map_or(JsVal::Undefined, |e| eval_expr(e, env))
                }
                _ => JsVal::Undefined,
            };
        }
        JsVal::Undefined
    };
    let num_attr = |name: &str, def: f64| -> f64 {
        match get_attr(name) {
            JsVal::Num(n) if n.is_finite() => n,
            JsVal::Str(s) => parse_float_prefix(&s).unwrap_or(def),
            _ => def,
        }
    };

    let mut boxed: Option<BBox> = match tag.as_str() {
        "path" => {
            let mut d_val = get_attr("d").as_str().map(String::from);
            if d_val.as_deref().is_none_or(|s| s.trim().is_empty()) {
                let variants_val = get_attr("variants");
                let custom_val = get_attr("custom");
                let n_raw = variants_val
                    .get_prop("normal")
                    .or_else(|| variants_val.get_prop("initial"))
                    .or_else(|| variants_val.get_prop("rest"));
                if let Some(nr) = n_raw {
                    let n_obj = call_val(nr, &custom_val);
                    if let Some(ds) = n_obj.get_prop("d").and_then(JsVal::as_str) {
                        d_val = Some(ds.to_string());
                    }
                }
            }
            d_val.as_deref().and_then(path_bbox)
        }
        "circle" => {
            let cx = num_attr("cx", 0.0);
            let cy = num_attr("cy", 0.0);
            let r = num_attr("r", 0.0).abs();
            Some(BBox {
                min_x: cx - r,
                min_y: cy - r,
                max_x: cx + r,
                max_y: cy + r,
            })
        }
        "ellipse" => {
            let cx = num_attr("cx", 0.0);
            let cy = num_attr("cy", 0.0);
            let rx = num_attr("rx", 0.0).abs();
            let ry = num_attr("ry", 0.0).abs();
            Some(BBox {
                min_x: cx - rx,
                min_y: cy - ry,
                max_x: cx + rx,
                max_y: cy + ry,
            })
        }
        "rect" => {
            let x = num_attr("x", 0.0);
            let y = num_attr("y", 0.0);
            let w = num_attr("width", 0.0).abs();
            let h = num_attr("height", 0.0).abs();
            Some(BBox {
                min_x: x,
                min_y: y,
                max_x: x + w,
                max_y: y + h,
            })
        }
        "line" => {
            let x1 = num_attr("x1", 0.0);
            let y1 = num_attr("y1", 0.0);
            let x2 = num_attr("x2", 0.0);
            let y2 = num_attr("y2", 0.0);
            Some(BBox {
                min_x: x1.min(x2),
                min_y: y1.min(y2),
                max_x: x1.max(x2),
                max_y: y1.max(y2),
            })
        }
        "polyline" | "polygon" => {
            let pts_raw = get_attr("points").as_str().unwrap_or("").to_string();
            let pts: Vec<f64> = pts_raw
                .trim()
                .split(|c: char| c.is_ascii_whitespace() || c == ',')
                .filter(|s| !s.is_empty())
                .filter_map(|s| s.parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .collect();
            let mut b = BBox::empty();
            let mut i = 0;
            while i + 1 < pts.len() {
                b.add_point(pts[i], pts[i + 1]);
                i += 2;
            }
            b.is_valid().then_some(b)
        }
        _ => {
            let mut out = BBox::empty();
            for ch in &el.children {
                out.merge(compute_jsx_child_bbox(ch, env, true));
            }
            out.is_valid().then_some(out)
        }
    };

    if let Some(b) = boxed
        && apply_own_transform
        && let Some(tf) = get_attr("transform").as_str()
        && let Some(mat) = parse_svg_transform_matrix(tf)
    {
        boxed = Some(transform_bbox(b, mat));
    }
    boxed
}

fn compute_jsx_child_bbox<'a>(
    child: &'a JSXChild<'a>,
    env: &Env<'a>,
    apply_own_transform: bool,
) -> Option<BBox> {
    match child {
        JSXChild::Element(el) => compute_jsx_elem_bbox(el, env, apply_own_transform),
        JSXChild::Fragment(f) => {
            let mut out = BBox::empty();
            for c in &f.children {
                out.merge(compute_jsx_child_bbox(c, env, true));
            }
            out.is_valid().then_some(out)
        }
        JSXChild::ExpressionContainer(c) => {
            let expr = unwrap_jsx_expr(&c.expression)?;
            compute_expr_bbox(expr, env, apply_own_transform)
        }
        _ => None,
    }
}

fn compute_expr_bbox<'a>(
    expr: &'a Expression<'a>,
    env: &Env<'a>,
    apply_own_transform: bool,
) -> Option<BBox> {
    match expr {
        Expression::JSXElement(el) => compute_jsx_elem_bbox(el, env, apply_own_transform),
        Expression::JSXFragment(f) => {
            let mut out = BBox::empty();
            for c in &f.children {
                out.merge(compute_jsx_child_bbox(c, env, true));
            }
            out.is_valid().then_some(out)
        }
        Expression::ParenthesizedExpression(p) => {
            compute_expr_bbox(&p.expression, env, apply_own_transform)
        }
        Expression::CallExpression(c) => {
            if let Expression::StaticMemberExpression(m) = &c.callee
                && m.property.name == "map"
                && let Some(cb) = c.arguments.first().and_then(|a| a.as_expression())
                && let JsVal::Arr(arr) = eval_expr(&m.object, env)
                && let Some((p0, p1, body)) = extract_map_cb_body(cb)
            {
                let mut out = BBox::empty();
                for (i, item) in arr.iter().enumerate() {
                    let mut item_env = env.clone();
                    if let Some(n0) = p0 {
                        item_env.insert(n0.to_string(), item.clone());
                    }
                    if let Some(n1) = p1 {
                        item_env.insert(n1.to_string(), JsVal::Num(i as f64));
                    }
                    out.merge(compute_expr_bbox(body, &item_env, true));
                }
                return out.is_valid().then_some(out);
            }
            None
        }
        Expression::ConditionalExpression(c) => {
            let branch = if eval_expr(&c.test, env).is_truthy() {
                &c.consequent
            } else {
                &c.alternate
            };
            compute_expr_bbox(branch, env, apply_own_transform)
        }
        Expression::LogicalExpression(l) if l.operator == LogicalOperator::And => {
            if eval_expr(&l.left, env).is_truthy() {
                compute_expr_bbox(&l.right, env, apply_own_transform)
            } else {
                None
            }
        }
        _ => None,
    }
}

pub fn parse_tailwind_origin(class_name: Option<&str>) -> Option<&'static str> {
    let cn = class_name?;
    for tok in cn.split_whitespace() {
        let mapped = match tok {
            "origin-center" => Some("center"),
            "origin-top" => Some("top"),
            "origin-top-right" => Some("top right"),
            "origin-right" => Some("right"),
            "origin-bottom-right" => Some("bottom right"),
            "origin-bottom" => Some("bottom"),
            "origin-bottom-left" => Some("bottom left"),
            "origin-left" => Some("left"),
            "origin-top-left" => Some("top left"),
            _ => None,
        };
        if mapped.is_some() {
            return mapped;
        }
    }
    None
}

pub fn parse_origin(
    origin_spec: &OrderedMap<JsVal<'_>>,
    view_box: [f64; 4],
    elem_bbox: Option<BBox>,
    is_root: bool,
) -> [f64; 2] {
    let [vx, vy, _vw, _vh] = view_box;
    let elem_rect = match elem_bbox.filter(BBox::is_valid) {
        Some(b) => [b.min_x, b.min_y, b.max_x - b.min_x, b.max_y - b.min_y],
        None => view_box,
    };
    let tbox = origin_spec
        .get("transformBox")
        .and_then(JsVal::as_str)
        .map(|s| s.trim().to_ascii_lowercase());
    let explicit_elem_box = matches!(
        tbox.as_deref(),
        Some("fill-box" | "content-box" | "stroke-box")
    );
    let use_fill_box = if explicit_elem_box {
        true
    } else if tbox.as_deref() == Some("view-box") {
        false
    } else {
        !is_root
    };
    let [rx, ry, rw, rh] = if use_fill_box { elem_rect } else { view_box };
    let cx = rx + rw / 2.0;
    let cy = ry + rh / 2.0;

    let parse_axis = |raw: &JsVal<'_>, min: f64, span: f64, vb_min: f64, fallback: f64| -> f64 {
        match raw {
            JsVal::Num(n) if n.is_finite() => min + span * n,
            JsVal::Str(s) => {
                let low = s.trim().to_ascii_lowercase();
                if low == "center" {
                    return fallback;
                }
                if low == "left" || low == "top" {
                    return min;
                }
                if low == "right" || low == "bottom" {
                    return min + span;
                }
                if low.ends_with('%')
                    && let Some(p) = parse_float_prefix(&low)
                {
                    return min + span * (p / 100.0);
                }
                if let Some(n) = parse_float_prefix(&low) {
                    return (if explicit_elem_box { min } else { vb_min }) + n;
                }
                fallback
            }
            _ => fallback,
        }
    };

    let mut ox = cx;
    let mut oy = cy;
    if let Some(orig) = origin_spec.get("transformOrigin").and_then(JsVal::as_str)
        && !orig.trim().is_empty()
    {
        let parts: Vec<&str> = orig.split_whitespace().collect();
        let (x_tok, y_tok) = if parts.len() == 1 {
            let p0 = parts[0].to_ascii_lowercase();
            if p0 == "top" || p0 == "bottom" {
                ("center", parts[0])
            } else if p0 == "left" || p0 == "right" {
                (parts[0], "center")
            } else {
                (parts[0], "center")
            }
        } else {
            let p0 = parts[0].to_ascii_lowercase();
            let p1 = parts[1].to_ascii_lowercase();
            if p0 == "top" || p0 == "bottom" || p1 == "left" || p1 == "right" {
                (parts[1], parts[0])
            } else {
                (parts[0], parts[1])
            }
        };
        ox = parse_axis(&JsVal::Str(x_tok.to_string()), rx, rw, vx, cx);
        oy = parse_axis(&JsVal::Str(y_tok.to_string()), ry, rh, vy, cy);
    }
    if let Some(ox_raw) = origin_spec.get("originX") {
        ox = parse_axis(ox_raw, rx, rw, vx, ox);
    }
    if let Some(oy_raw) = origin_spec.get("originY") {
        oy = parse_axis(oy_raw, ry, rh, vy, oy);
    }
    [ox, oy]
}
