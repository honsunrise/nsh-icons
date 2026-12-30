//! Two-tone solid (Duotone) Kubai icon set: 814 icons on a 16×16 grid with
//! declarative hover animations rendered directly in Rust.

#[cfg(feature = "data")]
use std::sync::OnceLock;
use std::{collections::HashMap, fmt::Write as _};

use serde::Deserialize;

#[cfg(feature = "data")]
use crate::inflate;
use crate::{
    BadgeColor, Rgb,
    color::{mix, to_hex},
    svg_path::{fmt_num, path_length, push_num, sanitize_arc_budget},
};

#[cfg(feature = "data")]
#[rustfmt::skip]
#[path = "duotone_catalog.rs"]
mod catalog;

#[cfg(feature = "data")]
pub use catalog::{ALL_ICONS, Icon};

const SVG_OPEN: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\" width=\"96\" height=\"96\" fill=\"none\">";
const SVG_CLOSE: &str = "</svg>";
const MASK_BOX: &str = "maskUnits=\"userSpaceOnUse\" x=\"-2\" y=\"-2\" width=\"20\" height=\"20\"><rect x=\"-2\" y=\"-2\" width=\"20\" height=\"20\" fill=\"#fff\"/>";

/// Default primary accent for two-tone icons (`#5A76F2`, matching upstream).
pub const DEFAULT_ACCENT: Rgb = Rgb::new(0x5A, 0x76, 0xF2);

/// Hover duration defaults matching upstream `packages/core/src/duotone.js`.
pub const BASE_DURATION_MS: f64 = 480.0;
const STEP_DURATION_MS: f64 = 110.0;
/// Return-to-rest duration matching upstream `packages/core/src/duotone.js`.
pub const RETURN_DURATION_MS: f64 = 360.0;

const FORWARD_FRAME_COUNT: usize = 61;
const RETURN_FRAME_COUNT: usize = 31;

/// Colours used to render a two-tone solid icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IconStyle {
    /// Primary ink colour (defaults to `#5A76F2`).
    pub accent: Rgb,
    /// Optional explicit light-tone colour. When `None`, derived as `accent` at
    /// 40% over white (`#FFFFFF`), matching upstream CSS `color-mix()`.
    pub light: Option<Rgb>,
    /// Corner badge ink override.
    pub badge: BadgeColor,
}

impl Default for IconStyle {
    fn default() -> Self {
        Self {
            accent: DEFAULT_ACCENT,
            light: None,
            badge: BadgeColor::Default,
        }
    }
}

#[derive(Deserialize)]
struct DuoRecord {
    square: bool,
    layers: Vec<DuoLayer>,
    #[serde(default)]
    moves: HashMap<String, DuoMove>,
    #[serde(default)]
    ms: Option<f64>,
}

#[derive(Deserialize)]
struct DuoLayer {
    n: String,
    d: String,
    #[serde(default)]
    tone: Option<String>,
    #[serde(default)]
    part: Option<String>,
    #[serde(default)]
    sw: Option<f64>,
    #[serde(default)]
    gap: Option<f64>,
    #[serde(default)]
    clip: Option<String>,
    #[serde(default)]
    cut: Vec<DuoCut>,
}

#[derive(Deserialize)]
struct DuoCut {
    d: String,
    #[serde(default)]
    sw: Option<f64>,
}

#[derive(Default, Deserialize)]
struct DuoRest {
    x: Option<f64>,
    y: Option<f64>,
    r: Option<f64>,
    s: Option<f64>,
    sx: Option<f64>,
    sy: Option<f64>,
    a: Option<f64>,
    w: Option<f64>,
}

#[derive(Default, Deserialize)]
struct DuoMove {
    o: Option<[f64; 2]>,
    rest: Option<DuoRest>,
    x: Option<Vec<f64>>,
    y: Option<Vec<f64>>,
    r: Option<Vec<f64>>,
    s: Option<Vec<f64>>,
    sx: Option<Vec<f64>>,
    sy: Option<Vec<f64>>,
    a: Option<Vec<f64>>,
    w: Option<Vec<f64>>,
}

#[cfg(feature = "data")]
struct NdjsonIndex {
    raw: String,
    ranges: Vec<(u32, u32)>,
}

#[cfg(feature = "data")]
fn data_index() -> &'static NdjsonIndex {
    static INDEX: OnceLock<NdjsonIndex> = OnceLock::new();
    INDEX.get_or_init(|| {
        let raw = inflate(catalog::DATA);
        let mut ranges = Vec::with_capacity(ALL_ICONS.len());
        let mut start = 0usize;
        for (idx, byte) in raw.bytes().enumerate() {
            if byte == b'\n' {
                if idx > start {
                    ranges.push((start as u32, idx as u32));
                }
                start = idx + 1;
            }
        }
        if start < raw.len() {
            ranges.push((start as u32, raw.len() as u32));
        }
        debug_assert_eq!(ranges.len(), ALL_ICONS.len());
        NdjsonIndex { raw, ranges }
    })
}

#[cfg(feature = "data")]
fn load_record(icon: Icon) -> DuoRecord {
    let index = data_index();
    let (start, end) = index.ranges[icon.index()];
    serde_json::from_str(&index.raw[start as usize..end as usize])
        .expect("embedded duotone icon record is valid JSON")
}

#[derive(Clone, Copy)]
struct PoseValues {
    x: f64,
    y: f64,
    r: f64,
    s: f64,
    sx: f64,
    sy: f64,
    a: Option<f64>,
    w: Option<f64>,
}

impl Default for PoseValues {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            r: 0.0,
            s: 1.0,
            sx: 1.0,
            sy: 1.0,
            a: None,
            w: None,
        }
    }
}

fn is_motion_only(n: &str) -> bool {
    let bytes = n.as_bytes();
    bytes.len() >= 2
        && (bytes[0] == b'c' || bytes[0] == b'a')
        && bytes[1..].iter().all(u8::is_ascii_digit)
}

fn bezier(x1: f64, y1: f64, x2: f64, y2: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;
    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;
    let mut t = x;
    for _ in 0..8 {
        let sx = ((ax * t + bx) * t + cx) * t - x;
        if sx.abs() < 1e-5 {
            break;
        }
        let dx = (3.0 * ax * t + 2.0 * bx) * t + cx;
        if dx.abs() < 1e-6 {
            break;
        }
        t -= sx / dx;
    }
    ((ay * t + by) * t + cy) * t
}

fn ease_in(x: f64) -> f64 {
    bezier(0.34, 1.56, 0.64, 1.0, x)
}

fn ease_back(x: f64) -> f64 {
    bezier(0.33, 1.0, 0.68, 1.0, x)
}

fn in_out(t: f64) -> f64 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

fn sign(v: f64) -> i8 {
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

fn track(from: f64, target: &[f64], q: f64, ease: fn(f64) -> f64) -> f64 {
    let mut pts = Vec::with_capacity(target.len() + 1);
    pts.push(from);
    pts.extend_from_slice(target);
    let m = pts.len() - 1;
    if m == 1 {
        return from + (pts[1] - from) * ease(q);
    }
    let k = (q * m as f64).clamp(0.0, m as f64 - 1e-9);
    let mut a = k.floor() as usize;
    let mut b = a + 1;
    let d = sign(pts[a + 1] - pts[a]);
    if d != 0 {
        while a > 0 && sign(pts[a] - pts[a - 1]) == d {
            a -= 1;
        }
        while b < m && sign(pts[b + 1] - pts[b]) == d {
            b += 1;
        }
    }
    let t = (k - a as f64) / (b - a) as f64;
    let factor = if b == m { ease(t) } else { in_out(t) };
    pts[a] + (pts[b] - pts[a]) * factor
}

fn move_keyframe_count(mv: &DuoMove) -> usize {
    [&mv.x, &mv.y, &mv.r, &mv.s, &mv.sx, &mv.sy, &mv.a, &mv.w]
        .into_iter()
        .flatten()
        .map(Vec::len)
        .max()
        .unwrap_or(1)
        .max(1)
}

fn eval_move(mv: &DuoMove, q: f64, forward: bool) -> PoseValues {
    let rest = mv.rest.as_ref();
    let rx = rest.and_then(|r| r.x).unwrap_or(0.0);
    let ry = rest.and_then(|r| r.y).unwrap_or(0.0);
    let rr = rest.and_then(|r| r.r).unwrap_or(0.0);
    let rs = rest.and_then(|r| r.s).unwrap_or(1.0);
    let rsx = rest.and_then(|r| r.sx).unwrap_or(1.0);
    let rsy = rest.and_then(|r| r.sy).unwrap_or(1.0);
    let ra = rest.and_then(|r| r.a).unwrap_or(1.0);
    let rw = rest.and_then(|r| r.w).unwrap_or(1.0);

    let eval_axis = |targets: &Option<Vec<f64>>, rest_val: f64| -> f64 {
        match targets {
            Some(vs) => {
                if forward {
                    track(rest_val, vs, q, ease_in)
                } else {
                    let held = *vs.last().unwrap_or(&rest_val);
                    track(held, &[rest_val], q, ease_back)
                }
            }
            None => rest_val,
        }
    };

    let has_a = mv.a.is_some() || rest.and_then(|r| r.a).is_some();
    let has_w = mv.w.is_some() || rest.and_then(|r| r.w).is_some();

    PoseValues {
        x: eval_axis(&mv.x, rx),
        y: eval_axis(&mv.y, ry),
        r: eval_axis(&mv.r, rr),
        s: eval_axis(&mv.s, rs),
        sx: eval_axis(&mv.sx, rsx),
        sy: eval_axis(&mv.sy, rsy),
        a: has_a.then(|| eval_axis(&mv.a, ra).clamp(0.0, 1.0)),
        w: has_w.then(|| eval_axis(&mv.w, rw).clamp(0.0, 1.0)),
    }
}

fn format_transform(mv: &DuoMove, v: PoseValues) -> String {
    let [ox, oy] = mv.o.unwrap_or([8.0, 8.0]);
    let mut out = String::with_capacity(64);
    out.push_str("translate(");
    push_num(&mut out, v.x + ox);
    out.push(' ');
    push_num(&mut out, v.y + oy);
    out.push_str(") rotate(");
    push_num(&mut out, v.r);
    out.push_str(") scale(");
    push_num(&mut out, v.s * v.sx);
    out.push(' ');
    push_num(&mut out, v.s * v.sy);
    out.push_str(") translate(");
    push_num(&mut out, -ox);
    out.push(' ');
    push_num(&mut out, -oy);
    out.push(')');
    out
}

fn render_shape(
    d: &str,
    sw: Option<f64>,
    ink: &str,
    extra: f64,
    k: f64,
    draw_w: Option<f64>,
) -> String {
    let d = sanitize_arc_budget(d);
    let d = d.as_ref();
    let mut out = String::with_capacity(d.len() + 96);
    if let Some(stroke_w) = sw {
        out.push_str("<path d=\"");
        out.push_str(d);
        out.push_str("\" fill=\"none\" stroke=\"");
        out.push_str(ink);
        out.push_str("\" stroke-width=\"");
        push_num(&mut out, (stroke_w + extra) / k);
        out.push_str("\" stroke-linecap=\"round\" stroke-linejoin=\"round\"");
        if let Some(w) = draw_w {
            let len = path_length(d).max(1e-3);
            let dash = (w * len).max(0.0);
            let gap = len * 2.0;
            out.push_str(" stroke-dasharray=\"");
            push_num(&mut out, dash);
            out.push(' ');
            push_num(&mut out, gap);
            out.push('"');
            if w < 0.01 {
                out.push_str(" stroke-opacity=\"0\"");
            }
        }
        out.push_str("/>");
    } else if extra > 0.0 {
        out.push_str("<path d=\"");
        out.push_str(d);
        out.push_str("\" fill=\"");
        out.push_str(ink);
        out.push_str("\" stroke=\"");
        out.push_str(ink);
        out.push_str("\" stroke-width=\"");
        push_num(&mut out, extra / k);
        out.push_str("\" stroke-linejoin=\"round\"/>");
    } else {
        out.push_str("<path d=\"");
        out.push_str(d);
        out.push_str("\" fill=\"");
        out.push_str(ink);
        out.push_str("\"/>");
    }
    out
}

fn render_svg(
    tone: Option<&str>,
    record: &DuoRecord,
    style: IconStyle,
    progress: Option<(f64, bool)>,
) -> String {
    let k = if record.square { 13.0 / 12.0 } else { 1.0 };
    let still = progress.is_none();

    let primary_hex = to_hex(style.accent);
    let light_rgb = style
        .light
        .unwrap_or_else(|| mix(style.accent, 0.40, Rgb::new(255, 255, 255)));
    let light_hex = to_hex(light_rgb);
    let badge_hex = match style.badge {
        BadgeColor::Default => primary_hex.clone(),
        BadgeColor::Semantic => tone
            .and_then(|t| Rgb::from_hex(t).ok())
            .map(to_hex)
            .unwrap_or_else(|| primary_hex.clone()),
        BadgeColor::Custom(rgb) => to_hex(rgb),
    };

    let pose_for = |key: &str| -> Option<(&DuoMove, PoseValues)> {
        let mv = record.moves.get(key)?;
        let (q, forward) = progress?;
        Some((mv, eval_move(mv, q.clamp(0.0, 1.0), forward)))
    };

    let wrap_group = |key: &str, inner: String| -> String {
        if let Some((mv, v)) = pose_for(key) {
            let tf = format_transform(mv, v);
            let mut open = format!("<g transform=\"{tf}\"");
            if let Some(a) = v.a {
                let _ = write!(open, " opacity=\"{}\"", fmt_num(a));
            }
            open.push('>');
            open.push_str(&inner);
            open.push_str("</g>");
            open
        } else {
            inner
        }
    };

    let mut defs = Vec::<String>::new();
    let mut pieces = Vec::<(String, String)>::new();

    for (i, layer) in record.layers.iter().enumerate() {
        if still && is_motion_only(&layer.n) {
            continue;
        }
        let part = layer.part.clone().unwrap_or_else(|| format!("#{i}"));
        let draw_w = pose_for(&layer.n).and_then(|(_, v)| v.w);

        if let Some(gap) = layer.gap {
            let mask_shape = wrap_group(
                &layer.n,
                render_shape(&layer.d, layer.sw, "#000", gap * 2.0, k, draw_w),
            );
            defs.push(format!("<mask id=\"k-g{i}\" {MASK_BOX}{mask_shape}</mask>"));
            for (p_part, p_svg) in &mut pieces {
                if *p_part != part {
                    *p_svg = format!("<g mask=\"url(#k-g{i})\">{p_svg}</g>");
                }
            }
        }
        if let Some(clip) = &layer.clip {
            let clip = sanitize_arc_budget(clip);
            defs.push(format!(
                "<clipPath id=\"k-c{i}\" clipPathUnits=\"userSpaceOnUse\"><path d=\"{clip}\"/></clipPath>"
            ));
        }
        if !layer.cut.is_empty() {
            let cuts: String = layer
                .cut
                .iter()
                .map(|c| render_shape(&c.d, c.sw, "#000", 0.0, k, None))
                .collect();
            defs.push(format!("<mask id=\"k-x{i}\" {MASK_BOX}{cuts}</mask>"));
        }

        let ink = if layer.tone.as_deref() == Some("b") {
            &light_hex
        } else if layer.part.as_deref() == Some("badge") {
            &badge_hex
        } else {
            &primary_hex
        };

        let mut piece = render_shape(&layer.d, layer.sw, ink, 0.0, k, draw_w);
        if layer.clip.is_some() {
            piece = format!("<g clip-path=\"url(#k-c{i})\">{piece}</g>");
        }
        if !layer.cut.is_empty() {
            piece = format!("<g mask=\"url(#k-x{i})\">{piece}</g>");
        }
        pieces.push((part, wrap_group(&layer.n, piece)));
    }

    let body: String = pieces.into_iter().map(|(_, s)| s).collect();
    let mut out = wrap_group("all", body);
    if (k - 1.0).abs() > 1e-6 {
        let ks = fmt_num(k);
        out = format!("<g transform=\"translate(8 8) scale({ks}) translate(-8 -8)\">{out}</g>");
    }

    let mut doc = String::with_capacity(SVG_OPEN.len() + out.len() + SVG_CLOSE.len() + 64);
    doc.push_str(SVG_OPEN);
    if !defs.is_empty() {
        doc.push_str("<defs>");
        for d in defs {
            doc.push_str(&d);
        }
        doc.push_str("</defs>");
    }
    doc.push_str(&out);
    doc.push_str(SVG_CLOSE);
    doc
}

fn record_duration_from(record: &DuoRecord) -> f64 {
    record.ms.unwrap_or_else(|| {
        let max_keys = record
            .moves
            .values()
            .map(move_keyframe_count)
            .max()
            .unwrap_or(1);
        BASE_DURATION_MS + STEP_DURATION_MS * (max_keys.saturating_sub(1)) as f64
    })
}

fn record_holds_offset(record: &DuoRecord) -> bool {
    record.moves.values().any(|mv| {
        let rest = mv.rest.as_ref();
        let axes = [
            (&mv.x, rest.and_then(|r| r.x).unwrap_or(0.0)),
            (&mv.y, rest.and_then(|r| r.y).unwrap_or(0.0)),
            (&mv.r, rest.and_then(|r| r.r).unwrap_or(0.0)),
            (&mv.s, rest.and_then(|r| r.s).unwrap_or(1.0)),
            (&mv.sx, rest.and_then(|r| r.sx).unwrap_or(1.0)),
            (&mv.sy, rest.and_then(|r| r.sy).unwrap_or(1.0)),
            (&mv.a, rest.and_then(|r| r.a).unwrap_or(1.0)),
            (&mv.w, rest.and_then(|r| r.w).unwrap_or(1.0)),
        ];
        axes.into_iter().any(|(targets, rest_val)| {
            targets
                .as_ref()
                .and_then(|vs| vs.last())
                .is_some_and(|&held| (held - rest_val).abs() > 1e-4)
        })
    })
}

fn record_motion_spec_from(record: &DuoRecord) -> nsh_icons_core::AnimationSpec {
    use nsh_icons_core::{AnimationSpec, PlaybackMode};

    let forward_ms = record_duration_from(record) as f32;
    if record_holds_offset(record) {
        AnimationSpec::new(
            PlaybackMode::Phased {
                forward_ms,
                reverse_ms: RETURN_DURATION_MS as f32,
                forward_count: FORWARD_FRAME_COUNT,
            },
            FORWARD_FRAME_COUNT + RETURN_FRAME_COUNT,
        )
    } else {
        AnimationSpec::new(
            PlaybackMode::OneShot {
                duration_ms: forward_ms,
                reset_on_end: true,
            },
            FORWARD_FRAME_COUNT,
        )
    }
}

fn record_playback_frames_from(
    tone: Option<&str>,
    record: &DuoRecord,
    style: IconStyle,
) -> Vec<String> {
    let holds = record_holds_offset(record);
    let total = if holds {
        FORWARD_FRAME_COUNT + RETURN_FRAME_COUNT
    } else {
        FORWARD_FRAME_COUNT
    };
    let mut frames = Vec::with_capacity(total);
    let fwd_den = (FORWARD_FRAME_COUNT - 1) as f64;
    for i in 0..FORWARD_FRAME_COUNT {
        frames.push(render_svg(
            tone,
            record,
            style,
            Some((i as f64 / fwd_den, true)),
        ));
    }
    if holds {
        let ret_den = (RETURN_FRAME_COUNT - 1) as f64;
        for i in 0..RETURN_FRAME_COUNT {
            frames.push(render_svg(
                tone,
                record,
                style,
                Some((i as f64 / ret_den, false)),
            ));
        }
    }
    frames
}

/// Hover-in duration in milliseconds for a single JSON-encoded Duotone record.
pub fn record_duration_ms(record_json: &str) -> f64 {
    let record: DuoRecord = serde_json::from_str(record_json).expect("valid duotone record JSON");
    record_duration_from(&record)
}

/// Returns the native [`nsh_icons_core::AnimationSpec`] for a single JSON-encoded
/// Duotone record: `OneShot` when the hover choreography returns to rest, or
/// `Phased` (61 forward + 31 direct held-to-rest return frames) when it holds an
/// offset pose while hovered.
pub fn record_motion_spec(record_json: &str) -> nsh_icons_core::AnimationSpec {
    let record: DuoRecord = serde_json::from_str(record_json).expect("valid duotone record JSON");
    record_motion_spec_from(&record)
}

/// Returns `true` when the raw duotone record JSON can emit an SVG `<mask>` in
/// either its resting pose or its animated frames (including motion-only layers).
pub fn record_uses_mask(record_json: &str) -> bool {
    let Ok(record) = serde_json::from_str::<DuoRecord>(record_json) else {
        return false;
    };
    record
        .layers
        .iter()
        .any(|l| l.gap.is_some() || !l.cut.is_empty())
}

/// Renders a single JSON-encoded Duotone record as a static SVG document.
pub fn render_record_json(record_json: &str, style: IconStyle, tone: Option<&str>) -> String {
    let record: DuoRecord = serde_json::from_str(record_json).expect("valid duotone record JSON");
    render_svg(tone, &record, style, None)
}

/// Renders 61 sampled forward animation frames from a single JSON-encoded Duotone record.
pub fn frames_record_json(record_json: &str, style: IconStyle, tone: Option<&str>) -> Vec<String> {
    let record: DuoRecord = serde_json::from_str(record_json).expect("valid duotone record JSON");
    (0..=60)
        .map(|i| render_svg(tone, &record, style, Some((i as f64 / 60.0, true))))
        .collect()
}

/// Renders playback frames matching [`record_motion_spec`]: 61 forward frames for
/// icons that end at rest, or 61 forward + 31 direct return frames for icons that
/// hold an offset pose while hovered.
pub fn playback_frames_record_json(
    record_json: &str,
    style: IconStyle,
    tone: Option<&str>,
) -> Vec<String> {
    let record: DuoRecord = serde_json::from_str(record_json).expect("valid duotone record JSON");
    record_playback_frames_from(tone, &record, style)
}

#[cfg(feature = "data")]
impl Icon {
    /// Returns `true` when this icon can emit an SVG `<mask>` in rest or animated frames.
    pub fn uses_mask(self) -> bool {
        let record = load_record(self);
        record
            .layers
            .iter()
            .any(|l| l.gap.is_some() || !l.cut.is_empty())
    }

    /// Hover-in duration of this icon's motion, in milliseconds.
    pub fn duration_ms(self) -> f64 {
        let record = load_record(self);
        record_duration_from(&record)
    }

    /// Native playback specification matching upstream hover-in and direct return physics.
    pub fn motion_spec(self) -> nsh_icons_core::AnimationSpec {
        let record = load_record(self);
        record_motion_spec_from(&record)
    }

    /// Renders this icon as a complete, standalone static SVG document (16×16 viewBox).
    pub fn svg(self, style: IconStyle) -> String {
        let record = load_record(self);
        render_svg(self.tone(), &record, style, None)
    }

    /// Renders this icon at progress `progress` (`0.0` rest .. `1.0` held hover pose).
    pub fn svg_at(self, style: IconStyle, progress: f64) -> String {
        let record = load_record(self);
        render_svg(self.tone(), &record, style, Some((progress, true)))
    }

    /// Renders a sampled hover animation as 61 standalone SVG documents (`0..=60`).
    #[cfg(feature = "animation")]
    pub fn frames(self, style: IconStyle) -> Vec<String> {
        let record = load_record(self);
        (0..=60)
            .map(|i| render_svg(self.tone(), &record, style, Some((i as f64 / 60.0, true))))
            .collect()
    }

    /// Renders playback frames matching [`Self::motion_spec`].
    #[cfg(feature = "animation")]
    pub fn playback_frames(self, style: IconStyle) -> Vec<String> {
        let record = load_record(self);
        record_playback_frames_from(self.tone(), &record, style)
    }
}

#[cfg(all(feature = "nsh", feature = "data"))]
pub use crate::nsh::{
    KubaiDuotoneIcon, KubaiDuotoneIconProps, duotone_icon as icon, duotone_icon_with as icon_with,
};

#[cfg(all(feature = "nsh", feature = "data", feature = "animation"))]
pub use crate::nsh::{duotone_animated_icon as animated_icon, duotone_hover_icon as hover_icon};

#[cfg(all(test, feature = "data", feature = "animation"))]
mod tests {
    use super::*;
    use nsh_icons_core::PlaybackMode;

    #[test]
    fn duotone_motion_spec_avoids_rewinding_one_shot_and_uses_direct_return_for_held_poses() {
        let style = IconStyle::default();

        let one_shot = Icon::from_name("abacus").expect("abacus exists");
        let one_shot_spec = one_shot.motion_spec();
        assert!(
            matches!(
                one_shot_spec.mode,
                PlaybackMode::OneShot {
                    reset_on_end: true,
                    ..
                }
            ),
            "icons returning to rest at q=1 must play as OneShot, got {:?}",
            one_shot_spec.mode
        );
        let one_shot_frames = one_shot.playback_frames(style);
        assert_eq!(one_shot_frames.len(), one_shot_spec.frame_count);
        assert_eq!(one_shot_frames.len(), FORWARD_FRAME_COUNT);

        let held = Icon::from_name("archive").expect("archive exists");
        let held_spec = held.motion_spec();
        assert!(
            matches!(
                held_spec.mode,
                PlaybackMode::Phased {
                    forward_count: FORWARD_FRAME_COUNT,
                    ..
                }
            ),
            "icons holding an offset pose at q=1 must use Phased direct return, got {:?}",
            held_spec.mode
        );
        let held_frames = held.playback_frames(style);
        assert_eq!(held_frames.len(), held_spec.frame_count);
        assert_eq!(held_frames.len(), FORWARD_FRAME_COUNT + RETURN_FRAME_COUNT);
        assert_eq!(
            held_frames[FORWARD_FRAME_COUNT - 1],
            held_frames[FORWARD_FRAME_COUNT],
            "return pass must start at the exact held hover pose"
        );
        assert_eq!(
            held_frames[0],
            held_frames[held_frames.len() - 1],
            "return pass must settle cleanly back to rest"
        );
    }
}
