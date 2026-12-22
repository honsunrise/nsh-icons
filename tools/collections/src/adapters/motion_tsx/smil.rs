use std::collections::HashSet;
use std::f64::consts::PI;

use crate::adapters::common::escape_xml_attr;
use crate::adapters::motion_tsx::value::{
    JsVal, OrderedMap, fmt_num, parse_float_prefix, parse_motion_num, scalar_rest, to_val_array,
};

#[derive(Clone, Debug)]
pub enum EaseSpec {
    Name(String),
    Bezier([f64; 4]),
    List(Vec<EaseSpec>),
}

#[derive(Clone, Debug)]
pub struct TransitionSpec {
    pub duration: f64,
    pub delay: f64,
    pub times: Option<Vec<f64>>,
    pub repeat: f64, // 0, positive integer, or INFINITY
    pub repeat_type: Option<String>,
    pub ease: Option<EaseSpec>,
}

impl Default for TransitionSpec {
    fn default() -> Self {
        Self {
            duration: 0.5,
            delay: 0.0,
            times: None,
            repeat: 0.0,
            repeat_type: None,
            ease: None,
        }
    }
}

pub struct ScaleWrapper {
    pub ox: f64,
    pub oy: f64,
    pub initial_transform: Option<String>,
    pub tag: String,
}

pub struct SmilResult {
    pub anim_children: Vec<String>,
    pub scale_wrappers: Vec<ScaleWrapper>,
    pub translate_wrappers: Vec<String>,
}

pub struct ReturnCtx<'a> {
    pub ret_start: f64,
    pub variant_normal: &'a OrderedMap<JsVal<'a>>,
}

pub fn clamp01(n: f64) -> f64 {
    n.clamp(0.0, 1.0)
}

pub fn jsval_to_ease(val: &JsVal<'_>) -> Option<EaseSpec> {
    match val {
        JsVal::Str(s) => Some(EaseSpec::Name(s.clone())),
        JsVal::Arr(arr) if !arr.is_empty() => {
            if arr.len() == 4 && arr.iter().all(|v| v.as_num().is_some_and(f64::is_finite)) {
                return Some(EaseSpec::Bezier([
                    arr[0].as_num().unwrap(),
                    arr[1].as_num().unwrap(),
                    arr[2].as_num().unwrap(),
                    arr[3].as_num().unwrap(),
                ]));
            }
            if !matches!(arr[0], JsVal::Num(_)) {
                let items: Vec<EaseSpec> = arr
                    .iter()
                    .map(|v| jsval_to_ease(v).unwrap_or_else(|| EaseSpec::Name("linear".into())))
                    .collect();
                return Some(EaseSpec::List(items));
            }
            None
        }
        _ => None,
    }
}

pub fn ease_to_jsval<'a>(ease: &EaseSpec) -> JsVal<'a> {
    match ease {
        EaseSpec::Name(s) => JsVal::Str(s.clone()),
        EaseSpec::Bezier(b) => JsVal::Arr(b.iter().copied().map(JsVal::Num).collect()),
        EaseSpec::List(items) => JsVal::Arr(items.iter().map(ease_to_jsval).collect()),
    }
}

fn named_easing(raw: &str) -> Option<Option<[f64; 4]>> {
    let key: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .collect();
    match key.as_str() {
        "linear" => Some(None),
        "easein" => Some(Some([0.42, 0.0, 1.0, 1.0])),
        "easeout" => Some(Some([0.0, 0.0, 0.58, 1.0])),
        "easeinout" => Some(Some([0.42, 0.0, 0.58, 1.0])),
        "circin" => Some(Some([0.55, 0.0, 1.0, 0.45])),
        "circout" => Some(Some([0.0, 0.55, 0.45, 1.0])),
        "circinout" => Some(Some([0.85, 0.0, 0.15, 1.0])),
        "backin" => Some(Some([0.36, 0.0, 0.66, 0.0])),
        "backout" => Some(Some([0.34, 1.0, 0.64, 1.0])),
        "backinout" | "anticipate" => Some(Some([0.68, 0.0, 0.32, 1.0])),
        _ => None,
    }
}

fn parse_single_ease(spec: &EaseSpec) -> Option<Option<[f64; 4]>> {
    match spec {
        EaseSpec::Name(s) => named_easing(s),
        EaseSpec::Bezier(b) => Some(Some([
            clamp01(b[0]),
            clamp01(b[1]),
            clamp01(b[2]),
            clamp01(b[3]),
        ])),
        EaseSpec::List(_) => None,
    }
}

fn build_key_splines(ease_spec: Option<&EaseSpec>, segment_count: usize) -> Option<Vec<[f64; 4]>> {
    let spec = ease_spec?;
    if segment_count < 1 {
        return None;
    }
    if let Some(single) = parse_single_ease(spec) {
        return single.map(|s| vec![s; segment_count]);
    }
    if let EaseSpec::List(items) = spec
        && !items.is_empty()
    {
        let mut resolved = Vec::with_capacity(segment_count);
        let mut any_spline = false;
        for i in 0..segment_count {
            let item = &items[i.min(items.len() - 1)];
            if let Some(Some(seg)) = parse_single_ease(item) {
                resolved.push(seg);
                any_spline = true;
            } else {
                resolved.push([0.0, 0.0, 1.0, 1.0]);
            }
        }
        return any_spline.then_some(resolved);
    }
    None
}

fn parse_repeat_val(val: &JsVal<'_>) -> f64 {
    match val {
        JsVal::Num(n) => *n,
        JsVal::Str(s) if s == "Infinity" => f64::INFINITY,
        _ => 0.0,
    }
}

pub fn resolve_transition(
    prop: &str,
    anim_target: Option<&OrderedMap<JsVal<'_>>>,
    element_transition: Option<&OrderedMap<JsVal<'_>>>,
) -> TransitionSpec {
    let mut base = TransitionSpec::default();
    let mut apply = |tr: Option<&OrderedMap<JsVal<'_>>>| {
        let Some(tr) = tr else {
            return;
        };
        if let Some(d) = tr.get("duration").and_then(JsVal::as_num)
            && d > 0.0
        {
            base.duration = d;
        }
        if let Some(d) = tr.get("delay").and_then(JsVal::as_num)
            && d >= 0.0
        {
            base.delay = d;
        }
        if let Some(arr) = tr.get("times").and_then(JsVal::as_arr)
            && !arr.is_empty()
        {
            base.times = Some(arr.iter().filter_map(JsVal::as_num).collect());
        }
        if let Some(r) = tr.get("repeat") {
            base.repeat = parse_repeat_val(r);
        }
        if let Some(rt) = tr.get("repeatType").and_then(JsVal::as_str) {
            base.repeat_type = Some(rt.to_string());
        }
        if let Some(e) = tr.get("ease") {
            base.ease = jsval_to_ease(e);
        }
        if tr.get("type").and_then(JsVal::as_str) == Some("spring")
            && tr.get("duration").is_none()
        {
            base.duration = 0.45;
        }
    };
    apply(element_transition);
    let anim_tr = anim_target
        .and_then(|a| a.get("transition"))
        .and_then(JsVal::as_obj);
    apply(anim_tr);
    if let Some(p_tr) = anim_tr.and_then(|t| t.get(prop)).and_then(JsVal::as_obj) {
        apply(Some(p_tr));
    }
    if let Some(p_tr) = element_transition
        .and_then(|t| t.get(prop))
        .and_then(JsVal::as_obj)
    {
        apply(Some(p_tr));
    }
    base
}

fn is_palindromic_seq(vals: &[String], times: Option<&[f64]>) -> bool {
    let n = vals.len();
    for i in 0..(n / 2) {
        if vals[i] != vals[n - 1 - i] {
            return false;
        }
    }
    if let Some(ts) = times
        && ts.len() == n
    {
        for i in 0..(n / 2) {
            if (ts[i] + ts[n - 1 - i] - 1.0).abs() > 1e-3 {
                return false;
            }
        }
    }
    true
}

fn invert_ease(e: &EaseSpec) -> EaseSpec {
    match e {
        EaseSpec::Name(s) if s == "easeIn" => EaseSpec::Name("easeOut".into()),
        EaseSpec::Name(s) if s == "easeOut" => EaseSpec::Name("easeIn".into()),
        EaseSpec::Bezier(b) => EaseSpec::Bezier([1.0 - b[2], 1.0 - b[3], 1.0 - b[0], 1.0 - b[1]]),
        other => other.clone(),
    }
}

fn normalize_smil_key_times(
    mut vals: Vec<String>,
    mut tr: TransitionSpec,
) -> (Vec<String>, TransitionSpec) {
    let Some(mut ts) = tr.times.clone() else {
        return (vals, tr);
    };
    if vals.len() < 2 || ts.len() != vals.len() {
        return (vals, tr);
    }
    let mut seg_eases = match &tr.ease {
        Some(EaseSpec::List(items)) if !items.is_empty() => Some(
            (0..vals.len() - 1)
                .map(|i| items[i.min(items.len() - 1)].clone())
                .collect::<Vec<_>>(),
        ),
        _ => None,
    };
    if ts[0] > 1e-6 {
        ts.insert(0, 0.0);
        vals.insert(0, vals[0].clone());
        if let Some(ref mut eases) = seg_eases {
            eases.insert(0, EaseSpec::Name("linear".into()));
        }
    } else if ts[0] != 0.0 {
        ts[0] = 0.0;
    }
    if *ts.last().unwrap() < 1.0 - 1e-6 {
        ts.push(1.0);
        vals.push(vals.last().cloned().unwrap_or_default());
        if let Some(ref mut eases) = seg_eases {
            eases.push(EaseSpec::Name("linear".into()));
        }
    } else if *ts.last().unwrap() != 1.0 {
        *ts.last_mut().unwrap() = 1.0;
    }
    tr.times = Some(ts);
    if let Some(eases) = seg_eases {
        tr.ease = Some(EaseSpec::List(eases));
    }
    (vals, tr)
}

fn apply_repeat_type(vals: Vec<String>, tr: TransitionSpec) -> (Vec<String>, TransitionSpec) {
    let (vals, tr) = normalize_smil_key_times(vals, tr);
    let is_rev = matches!(tr.repeat_type.as_deref(), Some("reverse" | "mirror"));
    let repeats = tr.repeat.is_infinite() || tr.repeat > 0.0;
    if !is_rev || !repeats || vals.len() < 2 {
        return (vals, tr);
    }
    if is_palindromic_seq(&vals, tr.times.as_deref()) {
        return (vals, tr);
    }

    let n = vals.len();
    let fwd_times: Vec<f64> = match &tr.times {
        Some(ts) if ts.len() == n => ts.clone(),
        _ => (0..n).map(|i| i as f64 / (n - 1) as f64).collect(),
    };
    let seg_count = n - 1;
    let fwd_seg_eases: Option<Vec<EaseSpec>> = match &tr.ease {
        Some(EaseSpec::List(items)) if !items.is_empty() => Some(
            (0..seg_count)
                .map(|i| items[i.min(items.len() - 1)].clone())
                .collect(),
        ),
        Some(other) => Some(vec![other.clone(); seg_count]),
        None => None,
    };

    if tr.repeat.is_finite() && tr.repeat > 0.0 && ((tr.repeat as i64) + 1) % 2 == 1 {
        let total_plays = (tr.repeat as usize) + 1;
        let mut out_vals = vec![vals[0].clone()];
        let mut out_times = vec![0.0];
        let mut out_eases: Option<Vec<EaseSpec>> = fwd_seg_eases.as_ref().map(|_| Vec::new());
        for play in 0..total_plays {
            if play % 2 == 0 {
                for j in 1..n {
                    out_vals.push(vals[j].clone());
                    out_times.push((play as f64 + fwd_times[j]) / total_plays as f64);
                }
                if let (Some(oe), Some(fe)) = (&mut out_eases, &fwd_seg_eases) {
                    oe.extend(fe.iter().cloned());
                }
            } else {
                for j in (0..(n - 1)).rev() {
                    out_vals.push(vals[j].clone());
                    out_times.push((play as f64 + (1.0 - fwd_times[j])) / total_plays as f64);
                }
                if let (Some(oe), Some(fe)) = (&mut out_eases, &fwd_seg_eases) {
                    oe.extend(fe.iter().rev().map(invert_ease));
                }
            }
        }
        let mut next_tr = tr;
        next_tr.duration *= total_plays as f64;
        next_tr.times = Some(out_times);
        if let Some(oe) = out_eases {
            next_tr.ease = Some(EaseSpec::List(oe));
        }
        next_tr.repeat = 0.0;
        next_tr.repeat_type = None;
        return (out_vals, next_tr);
    }

    let mut out_vals = vals.clone();
    out_vals.extend(vals[..n - 1].iter().rev().cloned());
    let mut out_times: Vec<f64> = fwd_times.iter().map(|t| t * 0.5).collect();
    out_times.extend(fwd_times[..n - 1].iter().rev().map(|t| 1.0 - t * 0.5));
    let out_ease = fwd_seg_eases.map(|fe| {
        let mut list = fe.clone();
        list.extend(fe.iter().rev().map(invert_ease));
        EaseSpec::List(list)
    });
    let next_repeat = if tr.repeat.is_finite() && tr.repeat > 0.0 {
        (tr.repeat + 1.0) / 2.0 - 1.0
    } else {
        tr.repeat
    };
    let mut next_tr = tr;
    next_tr.duration *= 2.0;
    next_tr.times = Some(out_times);
    if out_ease.is_some() {
        next_tr.ease = out_ease;
    }
    next_tr.repeat = next_repeat;
    next_tr.repeat_type = None;
    (out_vals, next_tr)
}

fn timing_attrs(tr: &TransitionSpec, len: usize) -> String {
    let mut parts = vec![format!(r#"dur="{}s""#, fmt_num(tr.duration.max(0.12)))];
    if tr.delay > 0.0 {
        parts.push(format!(r#"begin="{}s""#, fmt_num(tr.delay)));
    }
    let splines = if len >= 2 {
        build_key_splines(tr.ease.as_ref(), len - 1)
    } else {
        None
    };
    if let Some(ts) = &tr.times
        && ts.len() == len
    {
        let joined: Vec<String> = ts.iter().map(|t| fmt_num(*t)).collect();
        parts.push(format!(r#"keyTimes="{}""#, joined.join(";")));
    } else if splines.is_some() {
        let uniform: Vec<String> = (0..len)
            .map(|i| fmt_num(i as f64 / (len - 1) as f64))
            .collect();
        parts.push(format!(r#"keyTimes="{}""#, uniform.join(";")));
    }
    if let Some(sps) = splines {
        parts.push(r#"calcMode="spline""#.to_string());
        let joined: Vec<String> = sps
            .iter()
            .map(|s| {
                s.iter()
                    .map(|v| fmt_num(*v))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        parts.push(format!(r#"keySplines="{}""#, joined.join(";")));
    }
    if tr.repeat.is_infinite() {
        parts.push(r#"repeatCount="indefinite""#.to_string());
    } else if tr.repeat > 0.0 {
        parts.push(format!(r#"repeatCount="{}""#, fmt_num(tr.repeat + 1.0)));
        parts.push(r#"fill="freeze""#.to_string());
    } else {
        parts.push(r#"fill="freeze""#.to_string());
    }
    parts.join(" ")
}

struct ReturnSpec {
    ret_start: f64,
    ret_vals: Vec<String>,
    ret_dur: f64,
    ret_times: Option<Vec<f64>>,
    ret_ease: EaseSpec,
}

fn extend_with_return(
    vals: Vec<String>,
    tr: TransitionSpec,
    ret: ReturnSpec,
) -> (Vec<String>, TransitionSpec) {
    if tr.repeat.is_infinite() || tr.repeat > 0.0 {
        return (vals, tr);
    }
    let delay = tr.delay.max(0.0);
    let fwd_dur = tr.duration.max(0.12);
    let fwd_end = delay + fwd_dur;
    let hold_start = fwd_end.max(ret.ret_start);
    let total_dur = (hold_start - delay + ret.ret_dur).max(0.12);

    let fwd_times: Vec<f64> = match &tr.times {
        Some(ts) if ts.len() == vals.len() => ts.clone(),
        _ => (0..vals.len())
            .map(|i| {
                if vals.len() > 1 {
                    i as f64 / (vals.len() - 1) as f64
                } else {
                    0.0
                }
            })
            .collect(),
    };
    let mut out_vals = vals.clone();
    let mut out_abs_times: Vec<f64> = fwd_times.iter().map(|f| delay + f * fwd_dur).collect();

    let last_fwd = vals.last().cloned().unwrap_or_default();
    if hold_start > fwd_end + 1e-4 {
        out_vals.push(last_fwd.clone());
        out_abs_times.push(hold_start);
    }
    let r_vals = ret.ret_vals;
    if r_vals.len() >= 2
        && let Some(rt) = &ret.ret_times
        && rt.len() == r_vals.len()
        && rt[0] == 0.0
    {
        for (i, rv) in r_vals.iter().enumerate() {
            if i == 0 && *rv == last_fwd {
                continue;
            }
            out_vals.push(rv.clone());
            out_abs_times.push(hold_start + rt[i] * ret.ret_dur);
        }
    } else {
        let rlen = r_vals.len();
        for (i, rv) in r_vals.into_iter().enumerate() {
            let frac = if rlen == 1 {
                1.0
            } else {
                (i + 1) as f64 / rlen as f64
            };
            out_vals.push(rv);
            out_abs_times.push(hold_start + frac * ret.ret_dur);
        }
    }

    let mut norm_times: Vec<f64> = out_abs_times
        .iter()
        .map(|t| clamp01((t - delay) / total_dur))
        .collect();
    if !norm_times.is_empty() {
        norm_times[0] = 0.0;
        let last = norm_times.len() - 1;
        norm_times[last] = 1.0;
        for i in 1..norm_times.len() {
            if norm_times[i] < norm_times[i - 1] {
                norm_times[i] = norm_times[i - 1];
            }
        }
    }

    let fwd_seg_count = vals.len().saturating_sub(1);
    let fwd_ease = tr
        .ease
        .clone()
        .unwrap_or_else(|| EaseSpec::Name("easeInOut".into()));
    let seg_count = out_vals.len().saturating_sub(1);
    let mut seg_eases = Vec::with_capacity(seg_count);
    for i in 0..seg_count {
        if i < fwd_seg_count {
            match &fwd_ease {
                EaseSpec::List(items) if !items.is_empty() => {
                    seg_eases.push(items[i.min(items.len() - 1)].clone());
                }
                other => seg_eases.push(other.clone()),
            }
        } else if i == fwd_seg_count && hold_start > fwd_end + 1e-4 {
            seg_eases.push(EaseSpec::Name("linear".into()));
        } else {
            seg_eases.push(ret.ret_ease.clone());
        }
    }

    let mut next_tr = tr;
    next_tr.duration = total_dur;
    next_tr.times = Some(norm_times);
    next_tr.ease = Some(EaseSpec::List(seg_eases));
    (out_vals, next_tr)
}

fn fold_leading_hold(vals: Vec<String>, tr: TransitionSpec) -> (Vec<String>, TransitionSpec) {
    if !(tr.delay > 0.0) || tr.repeat.is_infinite() || tr.repeat > 0.0 {
        return (vals, tr);
    }
    let delay = tr.delay;
    let dur = tr.duration.max(0.12);
    let total = delay + dur;
    let n = vals.len();
    let base_times: Vec<f64> = match &tr.times {
        Some(ts) if ts.len() == n => ts.clone(),
        _ => (0..n).map(|i| i as f64 / (n - 1) as f64).collect(),
    };
    let mut out_vals = vec![vals[0].clone()];
    out_vals.extend(vals);
    let mut out_times = vec![0.0];
    out_times.extend(base_times.iter().map(|t| clamp01((delay + t * dur) / total)));
    let out_ease = tr.ease.as_ref().map(|e| {
        let segs: Vec<EaseSpec> = match e {
            EaseSpec::List(items) if !items.is_empty() => (0..(n - 1))
                .map(|i| items[i.min(items.len() - 1)].clone())
                .collect(),
            other => vec![other.clone(); n - 1],
        };
        let mut list = vec![EaseSpec::Name("linear".into())];
        list.extend(segs);
        EaseSpec::List(list)
    });
    let mut next_tr = tr;
    next_tr.delay = 0.0;
    next_tr.duration = total;
    next_tr.times = Some(out_times);
    next_tr.ease = out_ease;
    (out_vals, next_tr)
}

fn snap_cos(deg: f64) -> f64 {
    let c = libm::cos((deg * PI) / 180.0);
    if c.abs() < 1e-3 { 0.0 } else { c }
}

fn project_rot_3d(
    raw: &JsVal<'_>,
    norm_deg: &JsVal<'_>,
    base_times: Option<&[f64]>,
) -> (Vec<f64>, Option<Vec<f64>>, bool) {
    let fallback = if norm_deg.is_undefined() {
        JsVal::Num(0.0)
    } else {
        norm_deg.clone()
    };
    let degs: Vec<f64> = to_val_array(raw, &fallback)
        .iter()
        .map(|d| parse_motion_num(d, 360.0, 0.0))
        .collect();
    if degs.len() < 2 {
        return (degs.into_iter().map(snap_cos).collect(), None, false);
    }
    let src_times: Vec<f64> = match base_times {
        Some(ts) if ts.len() == degs.len() => ts.to_vec(),
        _ => (0..degs.len())
            .map(|i| i as f64 / (degs.len() - 1) as f64)
            .collect(),
    };
    let mut out_vals = vec![snap_cos(degs[0])];
    let mut out_times = vec![src_times[0]];
    let mut subdivided = false;
    for i in 0..(degs.len() - 1) {
        let d0 = degs[i];
        let d1 = degs[i + 1];
        let t0 = src_times[i];
        let t1 = src_times[i + 1];
        if d1 != d0 {
            let step = if d1 > d0 { 90.0 } else { -90.0 };
            let mut crit = if step > 0.0 {
                (d0 / 90.0 + 1e-6).floor() * 90.0 + 90.0
            } else {
                (d0 / 90.0 - 1e-6).ceil() * 90.0 - 90.0
            };
            while (step > 0.0 && crit < d1 - 1e-6) || (step < 0.0 && crit > d1 + 1e-6) {
                let frac = (crit - d0) / (d1 - d0);
                out_vals.push(snap_cos(crit));
                out_times.push(t0 + frac * (t1 - t0));
                subdivided = true;
                crit += step;
            }
        }
        out_vals.push(snap_cos(d1));
        out_times.push(t1);
    }
    (out_vals, subdivided.then_some(out_times), subdivided)
}

fn unique_count(vals: &[String]) -> usize {
    let set: HashSet<&str> = vals.iter().map(String::as_str).collect();
    set.len()
}

#[allow(clippy::too_many_arguments)]
pub fn build_smil_animations<'a>(
    normal: Option<&OrderedMap<JsVal<'a>>>,
    animate: Option<&OrderedMap<JsVal<'a>>>,
    element_transition: Option<&OrderedMap<JsVal<'a>>>,
    origin: [f64; 2],
    extra_attrs: &mut OrderedMap<String>,
    tag: &str,
    view_box: [f64; 4],
    return_ctx: Option<&ReturnCtx<'a>>,
    rotate_origins: Option<&[[f64; 2]]>,
    extra_stages: Option<&[OrderedMap<JsVal<'a>>]>,
) -> SmilResult {
    let mut anim_children = Vec::new();
    let mut scale_wrappers = Vec::new();
    let mut translate_wrappers = Vec::new();
    let empty_norm = OrderedMap::new();
    let norm = normal.unwrap_or(&empty_norm);

    const BASE_SEED_PROPS: &[(&str, &str)] = &[
        ("d", "d"),
        ("width", "width"),
        ("height", "height"),
        ("r", "r"),
        ("cx", "cx"),
        ("cy", "cy"),
        ("x1", "x1"),
        ("y1", "y1"),
        ("x2", "x2"),
        ("y2", "y2"),
        ("fill", "fill"),
        ("stroke", "stroke"),
        ("strokeWidth", "stroke-width"),
    ];
    for &(prop, attr) in BASE_SEED_PROPS {
        if extra_attrs.contains_key(attr) {
            continue;
        }
        if let Some(raw) = norm.get(prop) {
            match scalar_rest(raw) {
                JsVal::Num(n) if n.is_finite() => {
                    extra_attrs.insert(attr.to_string(), fmt_num(*n));
                }
                JsVal::Str(s) if !s.trim().is_empty() => {
                    extra_attrs.insert(attr.to_string(), s.clone());
                }
                _ => {}
            }
        }
    }

    let Some(animate) = animate else {
        return SmilResult {
            anim_children,
            scale_wrappers,
            translate_wrappers,
        };
    };

    let variant_normal = return_ctx.map(|r| r.variant_normal);
    let ret_start = return_ctx.map(|r| r.ret_start);
    let ret_normal_tr = variant_normal
        .and_then(|v| v.get("transition"))
        .and_then(JsVal::as_obj);
    let ret_dur_for = |prop: &str, fallback_dur: f64| -> f64 {
        if let Some(d) = ret_normal_tr
            .and_then(|t| t.get(prop))
            .and_then(JsVal::as_obj)
            .and_then(|p| p.get("duration"))
            .and_then(JsVal::as_num)
            && d > 0.0
        {
            return d;
        }
        if let Some(d) = ret_normal_tr
            .and_then(|t| t.get("duration"))
            .and_then(JsVal::as_num)
            && d > 0.0
        {
            return d;
        }
        (fallback_dur * 0.85).max(0.25)
    };
    let ret_ease_for = |prop: &str| -> EaseSpec {
        ret_normal_tr
            .and_then(|t| t.get(prop))
            .and_then(JsVal::as_obj)
            .and_then(|p| p.get("ease"))
            .and_then(jsval_to_ease)
            .or_else(|| {
                ret_normal_tr
                    .and_then(|t| t.get("ease"))
                    .and_then(jsval_to_ease)
            })
            .unwrap_or_else(|| EaseSpec::Name("easeInOut".into()))
    };

    let [ox, oy] = origin;
    let [_, _, vw, vh] = view_box;
    let tf_attr = if tag == "pattern" {
        "patternTransform"
    } else {
        "transform"
    };

    // 1. Translation (x, y, translateX, translateY)
    let raw_x = animate.get("x").or_else(|| animate.get("translateX"));
    let raw_y = animate.get("y").or_else(|| animate.get("translateY"));
    let norm_x = variant_normal.and_then(|v| v.get("x").or_else(|| v.get("translateX")));
    let norm_y = variant_normal.and_then(|v| v.get("y").or_else(|| v.get("translateY")));
    let has_ret_translate = ret_start.is_some() && (norm_x.is_some() || norm_y.is_some());
    if raw_x.is_some() || raw_y.is_some() || has_ret_translate {
        let zero = JsVal::Num(0.0);
        let n_x = norm.get("x").or_else(|| norm.get("translateX")).unwrap_or(&zero);
        let n_y = norm.get("y").or_else(|| norm.get("translateY")).unwrap_or(&zero);
        let xs = match raw_x {
            Some(rx) => to_val_array(rx, n_x),
            None => vec![if scalar_rest(n_x).is_undefined() {
                zero.clone()
            } else {
                scalar_rest(n_x).clone()
            }],
        };
        let ys = match raw_y {
            Some(ry) => to_val_array(ry, n_y),
            None => vec![if scalar_rest(n_y).is_undefined() {
                zero.clone()
            } else {
                scalar_rest(n_y).clone()
            }],
        };
        let len = xs.len().max(ys.len());
        if len >= 1 {
            let mut vals = Vec::with_capacity(len);
            for i in 0..len {
                let vx = parse_motion_num(&xs[i.min(xs.len() - 1)], vw, 0.0);
                let vy = parse_motion_num(&ys[i.min(ys.len() - 1)], vh, 0.0);
                vals.push(format!("{} {}", fmt_num(vx), fmt_num(vy)));
            }
            let mut tr = resolve_transition(
                if raw_x.is_some() { "x" } else { "y" },
                Some(animate),
                element_transition,
            );
            if has_ret_translate
                && let Some(rs) = ret_start
            {
                let rx = parse_motion_num(scalar_rest(norm_x.unwrap_or(&zero)), vw, 0.0);
                let ry = parse_motion_num(scalar_rest(norm_y.unwrap_or(&zero)), vh, 0.0);
                let target_str = format!("{} {}", fmt_num(rx), fmt_num(ry));
                if vals.last().map(String::as_str) != Some(target_str.as_str()) {
                    if vals.len() == 1 {
                        vals.push(vals[0].clone());
                    }
                    let ret_dur = ret_dur_for("x", tr.duration);
                    (vals, tr) = extend_with_return(
                        vals,
                        tr,
                        ReturnSpec {
                            ret_start: rs,
                            ret_vals: vec![target_str],
                            ret_dur,
                            ret_times: None,
                            ret_ease: ret_ease_for("x"),
                        },
                    );
                }
            }
            (vals, tr) = apply_repeat_type(vals, tr);
            if vals.len() >= 2 && unique_count(&vals) > 1 {
                translate_wrappers.push(format!(
                    r#"<animateTransform attributeName="{tf_attr}" type="translate" additive="sum" values="{}" {}/>"#,
                    vals.join(";"),
                    timing_attrs(&tr, vals.len())
                ));
            }
        }
    }

    // 2. Rotation (rotate)
    if let Some(raw_rot) = animate.get("rotate") {
        let zero = JsVal::Num(0.0);
        let rs = to_val_array(raw_rot, norm.get("rotate").unwrap_or(&zero));
        if rs.len() >= 2 {
            let mut vals: Vec<String> = rs
                .iter()
                .enumerate()
                .map(|(idx, deg)| {
                    let [fox, foy] = rotate_origins
                        .and_then(|o| o.get(idx).copied())
                        .unwrap_or([ox, oy]);
                    format!(
                        "{} {} {}",
                        fmt_num(parse_motion_num(deg, 360.0, 0.0)),
                        fmt_num(fox),
                        fmt_num(foy)
                    )
                })
                .collect();
            let mut tr = resolve_transition("rotate", Some(animate), element_transition);
            if let (Some(rs_t), Some(vn_rot)) = (ret_start, variant_normal.and_then(|v| v.get("rotate"))) {
                let target_str = format!(
                    "{} {} {}",
                    fmt_num(parse_motion_num(scalar_rest(vn_rot), 360.0, 0.0)),
                    fmt_num(ox),
                    fmt_num(oy)
                );
                if vals.last().map(String::as_str) != Some(target_str.as_str()) {
                    let ret_dur = ret_dur_for("rotate", tr.duration);
                    (vals, tr) = extend_with_return(
                        vals,
                        tr,
                        ReturnSpec {
                            ret_start: rs_t,
                            ret_vals: vec![target_str],
                            ret_dur,
                            ret_times: None,
                            ret_ease: ret_ease_for("rotate"),
                        },
                    );
                }
            }
            (vals, tr) = apply_repeat_type(vals, tr);
            if unique_count(&vals) > 1 {
                anim_children.push(format!(
                    r#"<animateTransform attributeName="{tf_attr}" type="rotate" additive="sum" values="{}" {}/>"#,
                    vals.join(";"),
                    timing_attrs(&tr, vals.len())
                ));
            }
        }
    }

    // 3. Scale + 2D signed projection of rotateX / rotateY
    let rot_y_tr_times = if animate.get("scaleX").is_none() && animate.get("rotateY").is_some() {
        resolve_transition("rotateY", Some(animate), element_transition).times
    } else {
        None
    };
    let rot_x_tr_times = if animate.get("scaleY").is_none() && animate.get("rotateX").is_some() {
        resolve_transition("rotateX", Some(animate), element_transition).times
    } else {
        None
    };
    let proj_rot_y = if animate.get("scaleX").is_none()
        && let Some(ry) = animate.get("rotateY")
    {
        Some(project_rot_3d(
            ry,
            norm.get("rotateY").unwrap_or(&JsVal::Undefined),
            rot_y_tr_times.as_deref(),
        ))
    } else {
        None
    };
    let proj_rot_x = if animate.get("scaleY").is_none()
        && let Some(rx) = animate.get("rotateX")
    {
        Some(project_rot_3d(
            rx,
            norm.get("rotateX").unwrap_or(&JsVal::Undefined),
            rot_x_tr_times.as_deref(),
        ))
    } else {
        None
    };
    let raw_s = animate.get("scale");
    let proj_y_val = proj_rot_y
        .as_ref()
        .map(|(v, _, _)| JsVal::Arr(v.iter().copied().map(JsVal::Num).collect()));
    let proj_x_val = proj_rot_x
        .as_ref()
        .map(|(v, _, _)| JsVal::Arr(v.iter().copied().map(JsVal::Num).collect()));
    let raw_sx = animate.get("scaleX").or(proj_y_val.as_ref());
    let raw_sy = animate.get("scaleY").or(proj_x_val.as_ref());
    let rot_proj_times: Option<&Vec<f64>> =
        if proj_rot_y.as_ref().is_some_and(|p| p.2)
            && proj_rot_x.is_none()
            && animate.get("scale").is_none()
            && animate.get("scaleY").is_none()
        {
            proj_rot_y.as_ref().and_then(|p| p.1.as_ref())
        } else if proj_rot_x.as_ref().is_some_and(|p| p.2)
            && proj_rot_y.is_none()
            && animate.get("scale").is_none()
            && animate.get("scaleX").is_none()
        {
            proj_rot_x.as_ref().and_then(|p| p.1.as_ref())
        } else {
            None
        };

    if raw_s.is_some() || raw_sx.is_some() || raw_sy.is_some() {
        let one = JsVal::Num(1.0);
        let n_sx = norm.get("scaleX").or_else(|| norm.get("scale")).unwrap_or(&one);
        let n_sy = norm.get("scaleY").or_else(|| norm.get("scale")).unwrap_or(&one);
        let sxs = if let Some(v) = raw_sx {
            to_val_array(v, n_sx)
        } else if let Some(v) = raw_s {
            to_val_array(v, n_sx)
        } else {
            vec![if scalar_rest(n_sx).is_undefined() {
                one.clone()
            } else {
                scalar_rest(n_sx).clone()
            }]
        };
        let sys = if let Some(v) = raw_sy {
            to_val_array(v, n_sy)
        } else if let Some(v) = raw_s {
            to_val_array(v, n_sy)
        } else {
            vec![if scalar_rest(n_sy).is_undefined() {
                one.clone()
            } else {
                scalar_rest(n_sy).clone()
            }]
        };
        let len = sxs.len().max(sys.len());
        if len >= 2 {
            let mut vals = Vec::with_capacity(len);
            for i in 0..len {
                let sx = parse_motion_num(&sxs[i.min(sxs.len() - 1)], 1.0, 1.0);
                let sy = parse_motion_num(&sys[i.min(sys.len() - 1)], 1.0, 1.0);
                vals.push(format!("{} {}", fmt_num(sx), fmt_num(sy)));
            }
            let scale_prop = if animate.get("scale").is_some() {
                "scale"
            } else if animate.get("scaleX").is_some() {
                "scaleX"
            } else if animate.get("scaleY").is_some() {
                "scaleY"
            } else if animate.get("rotateX").is_some() {
                "rotateX"
            } else {
                "rotateY"
            };
            let mut tr = resolve_transition(scale_prop, Some(animate), element_transition);
            if let Some(rpt) = rot_proj_times
                && rpt.len() == len
            {
                tr.times = Some(rpt.clone());
                tr.ease = None;
            }
            if let (Some(rs_t), Some(vn)) = (ret_start, variant_normal)
                && (vn.get("scale").is_some()
                    || vn.get("scaleX").is_some()
                    || vn.get("scaleY").is_some())
            {
                let rsx = parse_motion_num(
                    scalar_rest(vn.get("scaleX").or_else(|| vn.get("scale")).unwrap_or(&one)),
                    1.0,
                    1.0,
                );
                let rsy = parse_motion_num(
                    scalar_rest(vn.get("scaleY").or_else(|| vn.get("scale")).unwrap_or(&one)),
                    1.0,
                    1.0,
                );
                let target_str = format!("{} {}", fmt_num(rsx), fmt_num(rsy));
                if vals.last().map(String::as_str) != Some(target_str.as_str()) {
                    let ret_dur = ret_dur_for("scale", tr.duration);
                    (vals, tr) = extend_with_return(
                        vals,
                        tr,
                        ReturnSpec {
                            ret_start: rs_t,
                            ret_vals: vec![target_str],
                            ret_dur,
                            ret_times: None,
                            ret_ease: ret_ease_for("scale"),
                        },
                    );
                }
            }
            (vals, tr) = apply_repeat_type(vals, tr);
            let mut initial_transform = None;
            let norm_op_is_zero = norm
                .get("opacity")
                .map(scalar_rest)
                .is_some_and(|v| v.as_num() == Some(0.0));
            if tr.delay > 0.0
                && vals[0] == "0 0"
                && !norm_op_is_zero
                && extra_attrs.get("opacity").map(String::as_str) != Some("0")
            {
                let is_repeating = tr.repeat.is_infinite() || tr.repeat > 0.0;
                if is_repeating {
                    initial_transform = Some("scale(0 0)".to_string());
                } else {
                    (vals, tr) = fold_leading_hold(vals, tr);
                }
            }
            if unique_count(&vals) > 1 {
                scale_wrappers.push(ScaleWrapper {
                    ox,
                    oy,
                    initial_transform,
                    tag: format!(
                        r#"<animateTransform attributeName="transform" type="scale" values="{}" {}/>"#,
                        vals.join(";"),
                        timing_attrs(&tr, vals.len())
                    ),
                });
            }
        }
    }

    // 3b. Skew
    for (prop, smil_type) in [("skewX", "skewX"), ("skewY", "skewY")] {
        if let Some(raw_sk) = animate.get(prop) {
            let zero = JsVal::Num(0.0);
            let vals: Vec<String> = to_val_array(raw_sk, norm.get(prop).unwrap_or(&zero))
                .iter()
                .map(|deg| fmt_num(parse_motion_num(deg, 360.0, 0.0)))
                .collect();
            let tr = resolve_transition(prop, Some(animate), element_transition);
            let (vals, tr) = apply_repeat_type(vals, tr);
            if vals.len() >= 2 && unique_count(&vals) > 1 {
                scale_wrappers.push(ScaleWrapper {
                    ox,
                    oy,
                    initial_transform: None,
                    tag: format!(
                        r#"<animateTransform attributeName="transform" type="{smil_type}" values="{}" {}/>"#,
                        vals.join(";"),
                        timing_attrs(&tr, vals.len())
                    ),
                });
            }
        }
    }

    // 4. Stroke draw (pathLength / pathOffset / pathSpacing)
    if animate.get("pathLength").is_some()
        || animate.get("pathOffset").is_some()
        || animate.get("pathSpacing").is_some()
    {
        let one = JsVal::Num(1.0);
        let zero = JsVal::Num(0.0);
        let base_pl = norm
            .get("pathLength")
            .map(scalar_rest)
            .filter(|v| !v.is_undefined())
            .unwrap_or(&one);
        let base_po = norm
            .get("pathOffset")
            .map(scalar_rest)
            .filter(|v| !v.is_undefined())
            .unwrap_or(&zero);
        let base_ps = norm
            .get("pathSpacing")
            .map(scalar_rest)
            .filter(|v| !v.is_undefined())
            .unwrap_or(&one);
        let pls = animate
            .get("pathLength")
            .map(|v| to_val_array(v, base_pl))
            .unwrap_or_else(|| vec![base_pl.clone()]);
        let pos = animate
            .get("pathOffset")
            .map(|v| to_val_array(v, base_po))
            .unwrap_or_else(|| vec![base_po.clone()]);
        let pss = animate
            .get("pathSpacing")
            .map(|v| to_val_array(v, base_ps))
            .unwrap_or_else(|| vec![base_ps.clone()]);
        let len = pls.len().max(pos.len()).max(pss.len());
        let uses_offset_or_spacing = animate.get("pathOffset").is_some()
            || animate.get("pathSpacing").is_some()
            || norm.get("pathOffset").is_some()
            || norm.get("pathSpacing").is_some();

        if len >= 2 {
            extra_attrs.insert("pathLength".into(), "1".into());
            if uses_offset_or_spacing {
                let mut dash_vals = Vec::with_capacity(len);
                let mut off_vals = Vec::with_capacity(len);
                for i in 0..len {
                    let pl = parse_motion_num(&pls[i.min(pls.len() - 1)], 1.0, 1.0).max(0.0);
                    let ps = parse_motion_num(&pss[i.min(pss.len() - 1)], 1.0, 1.0).max(0.0);
                    let po = parse_motion_num(&pos[i.min(pos.len() - 1)], 1.0, 0.0);
                    dash_vals.push(format!("{} {}", fmt_num(pl), fmt_num(ps)));
                    off_vals.push(fmt_num(-po));
                }
                let dash_tr = resolve_transition("pathLength", Some(animate), element_transition);
                let mut off_tr = resolve_transition(
                    if animate.get("pathOffset").is_some() {
                        "pathOffset"
                    } else {
                        "pathLength"
                    },
                    Some(animate),
                    element_transition,
                );
                if let (Some(rs_t), Some(n_po)) = (
                    ret_start,
                    variant_normal.and_then(|v| v.get("pathOffset")),
                ) {
                    let last_off = parse_float_prefix(off_vals.last().unwrap()).unwrap_or(0.0);
                    let ret_off_vals = if let JsVal::Arr(arr) = n_po
                        && arr.len() >= 2
                    {
                        let delta = parse_motion_num(arr.last().unwrap(), 1.0, 0.0)
                            - parse_motion_num(&arr[0], 1.0, 0.0);
                        vec![fmt_num(last_off - delta)]
                    } else {
                        let target_off = -parse_motion_num(scalar_rest(n_po), 1.0, 0.0);
                        vec![fmt_num(target_off)]
                    };
                    if ret_off_vals.last() != off_vals.last() {
                        let ret_dur = ret_dur_for("pathOffset", off_tr.duration);
                        (off_vals, off_tr) = extend_with_return(
                            off_vals,
                            off_tr,
                            ReturnSpec {
                                ret_start: rs_t,
                                ret_vals: ret_off_vals,
                                ret_dur,
                                ret_times: None,
                                ret_ease: ret_ease_for("pathOffset"),
                            },
                        );
                    }
                }
                let (dash_vals, dash_tr) = apply_repeat_type(dash_vals, dash_tr);
                let (off_vals, off_tr) = apply_repeat_type(off_vals, off_tr);

                if unique_count(&dash_vals) > 1 {
                    if dash_tr.delay > 0.0 {
                        extra_attrs.insert("stroke-dasharray".into(), dash_vals[0].clone());
                    }
                    anim_children.push(format!(
                        r#"<animate attributeName="stroke-dasharray" values="{}" {}/>"#,
                        dash_vals.join(";"),
                        timing_attrs(&dash_tr, dash_vals.len())
                    ));
                } else {
                    extra_attrs.insert("stroke-dasharray".into(), dash_vals[0].clone());
                }

                if unique_count(&off_vals) > 1 {
                    if off_tr.delay > 0.0 {
                        extra_attrs.insert("stroke-dashoffset".into(), off_vals[0].clone());
                    }
                    anim_children.push(format!(
                        r#"<animate attributeName="stroke-dashoffset" values="{}" {}/>"#,
                        off_vals.join(";"),
                        timing_attrs(&off_tr, off_vals.len())
                    ));
                } else if off_vals[0] != "0" {
                    extra_attrs.insert("stroke-dashoffset".into(), off_vals[0].clone());
                }
            } else {
                extra_attrs.insert("stroke-dasharray".into(), "1".into());
                let vals: Vec<String> = (0..len)
                    .map(|i| {
                        let pl = parse_motion_num(&pls[i.min(pls.len() - 1)], 1.0, 1.0);
                        fmt_num((1.0 - pl).max(0.0))
                    })
                    .collect();
                let tr = resolve_transition("pathLength", Some(animate), element_transition);
                let (vals, tr) = apply_repeat_type(vals, tr);
                if unique_count(&vals) > 1 {
                    if tr.delay > 0.0 {
                        extra_attrs.insert("stroke-dashoffset".into(), vals[0].clone());
                    }
                    anim_children.push(format!(
                        r#"<animate attributeName="stroke-dashoffset" values="{}" {}/>"#,
                        vals.join(";"),
                        timing_attrs(&tr, vals.len())
                    ));
                }
            }
        }
    }

    // Scalar strokeDasharray during animation
    if let Some(sd) = animate.get("strokeDasharray").and_then(JsVal::as_str)
        && sd != "none"
        && !extra_attrs.contains_key("stroke-dasharray")
    {
        let base_dash = norm
            .get("strokeDasharray")
            .and_then(JsVal::as_str)
            .unwrap_or("none");
        let tr = resolve_transition("strokeDashoffset", Some(animate), element_transition);
        anim_children.push(format!(
            r#"<animate attributeName="stroke-dasharray" calcMode="discrete" values="{};{}" keyTimes="0;1" {}/>"#,
            escape_xml_attr(sd),
            escape_xml_attr(base_dash),
            timing_attrs(&tr, 2)
        ));
    }

    // 5. Direct scalar / path / paint attributes
    const DIRECT_PROPS: &[(&str, &str, Option<f64>)] = &[
        ("opacity", "opacity", Some(1.0)),
        ("fillOpacity", "fill-opacity", Some(1.0)),
        ("strokeOpacity", "stroke-opacity", Some(1.0)),
        ("strokeWidth", "stroke-width", Some(2.0)),
        ("strokeDashoffset", "stroke-dashoffset", Some(0.0)),
        ("fill", "fill", None),
        ("stroke", "stroke", None),
        ("r", "r", None),
        ("cx", "cx", None),
        ("cy", "cy", None),
        ("width", "width", None),
        ("height", "height", None),
        ("x1", "x1", None),
        ("y1", "y1", None),
        ("x2", "x2", None),
        ("y2", "y2", None),
        ("d", "d", None),
    ];
    for &(prop, attr, def_val) in DIRECT_PROPS {
        let Some(anim_v) = animate.get(prop) else {
            continue;
        };
        let start_val = norm
            .get(prop)
            .map(scalar_rest)
            .filter(|v| !v.is_undefined())
            .cloned()
            .or_else(|| extra_attrs.get(attr).map(|s| JsVal::Str(s.clone())))
            .or_else(|| def_val.map(JsVal::Num))
            .unwrap_or(JsVal::Undefined);
        let vals = to_val_array(anim_v, &start_val);
        if vals.len() < 2 {
            continue;
        }
        let mut tr = resolve_transition(prop, Some(animate), element_transition);
        let mut formatted: Vec<String> = vals
            .iter()
            .map(|v| match v {
                JsVal::Num(n) => fmt_num(*n),
                other => other.to_js_string(),
            })
            .collect();
        if let (Some(rs_t), Some(vn_v)) = (ret_start, variant_normal.and_then(|v| v.get(prop))) {
            let target_raw = scalar_rest(vn_v);
            let target_str = match target_raw {
                JsVal::Num(n) => fmt_num(*n),
                other => other.to_js_string(),
            };
            if formatted.last().map(String::as_str) != Some(target_str.as_str()) {
                let ret_times = if prop == "opacity"
                    && let Some(ts) = ret_normal_tr
                        .and_then(|t| t.get("times"))
                        .and_then(JsVal::as_arr)
                    && ts.len() == 3
                    && let Some(mid) = ts[1].as_num()
                {
                    Some(vec![0.0, mid, 1.0])
                } else {
                    None
                };
                let ret_vals = if ret_times.is_some() {
                    let last = formatted.last().cloned().unwrap_or_default();
                    vec![last.clone(), last, target_str]
                } else {
                    vec![target_str]
                };
                let ret_dur = ret_dur_for(prop, tr.duration);
                (formatted, tr) = extend_with_return(
                    formatted,
                    tr,
                    ReturnSpec {
                        ret_start: rs_t,
                        ret_vals,
                        ret_dur,
                        ret_times,
                        ret_ease: ret_ease_for(prop),
                    },
                );
            }
        }
        (formatted, tr) = apply_repeat_type(formatted, tr);
        let effective_base = extra_attrs
            .get(attr)
            .cloned()
            .or_else(|| def_val.map(fmt_num));
        if unique_count(&formatted) <= 1 && effective_base.as_deref() == Some(formatted[0].as_str()) {
            continue;
        }
        let is_discrete_paint = (prop == "fill" || prop == "stroke")
            && formatted.iter().any(|v| v.eq_ignore_ascii_case("none"));
        if is_discrete_paint && formatted.len() == 2 {
            let d_vals = vec![
                formatted[0].clone(),
                formatted[1].clone(),
                formatted[1].clone(),
            ];
            let mut d_tr = tr;
            d_tr.times = Some(vec![0.0, 0.15, 1.0]);
            d_tr.ease = None;
            anim_children.push(format!(
                r#"<animate attributeName="{attr}" calcMode="discrete" values="{}" {}/>"#,
                escape_xml_attr(&d_vals.join(";")),
                timing_attrs(&d_tr, d_vals.len())
            ));
            continue;
        }
        let is_opacity_prop = matches!(prop, "opacity" | "fillOpacity" | "strokeOpacity");
        let motion_rest = norm.get(prop).map(scalar_rest);
        let is_multi_pulse_from_visible = is_opacity_prop
            && motion_rest.is_some_and(|v| v.as_num() == Some(1.0))
            && formatted.len() > 2
            && formatted[0] == "0"
            && (formatted.last().map(String::as_str) == Some("1")
                || (tr.repeat.is_infinite()
                    && formatted.last().map(String::as_str) == Some("0")));
        if is_opacity_prop
            && motion_rest.is_some_and(|v| v.as_num() == Some(0.0))
            && (tr.delay > 0.0 || (formatted[0] == "0" && !extra_attrs.contains_key(attr)))
        {
            extra_attrs.insert(attr.to_string(), "0".into());
        } else if tr.delay > 0.0
            && effective_base.as_deref() != Some(formatted[0].as_str())
            && !is_multi_pulse_from_visible
        {
            extra_attrs.insert(attr.to_string(), formatted[0].clone());
        }
        anim_children.push(format!(
            r#"<animate attributeName="{attr}" values="{}" {}/>"#,
            escape_xml_attr(&formatted.join(";")),
            timing_attrs(&tr, formatted.len())
        ));
    }

    // 6. Extra stages (disjoint / trailing-indefinite)
    if let Some(stages) = extra_stages {
        for stage in stages {
            let sub = build_smil_animations(
                Some(norm),
                Some(stage),
                element_transition,
                origin,
                extra_attrs,
                tag,
                view_box,
                None,
                None,
                None,
            );
            anim_children.extend(sub.anim_children);
            scale_wrappers.extend(sub.scale_wrappers);
            translate_wrappers.extend(sub.translate_wrappers);
        }
    }

    SmilResult {
        anim_children,
        scale_wrappers,
        translate_wrappers,
    }
}
