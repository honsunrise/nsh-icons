//! Native SVG SMIL and CSS `@keyframes` frame sampler.
//!
//! Evaluates `<animate>`, `<animateTransform>`, `<animateMotion>`, `<set>`,
//! and CSS `@keyframes` rules (both `<style>` stylesheets and inline `style`
//! attributes) at discrete timestamps into standalone static SVG documents
//! that render identically across every Native Shell backend without requiring
//! browser SMIL or CSS animation engines.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use roxmltree::{Document, Node, NodeId};

use crate::{
    Rgb,
    animation::{AnimationSpec, PlaybackMode, solve_cubic_bezier},
    svg,
};

const ANIMATION_TAGS: &[&str] = &[
    "animate",
    "animateTransform",
    "animateMotion",
    "animateColor",
    "set",
    "discard",
];

#[derive(Clone, Debug)]
struct Timing {
    begins: Vec<f32>,
    dur: f32,
    indefinite: bool,
    repeat_count: f32,
    fill_forwards: bool,
    fill_backwards: bool,
    /// Resolved loop period in seconds when this SMIL node belongs to a cyclic `begin` graph.
    cycle_period: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CalcMode {
    Linear,
    Discrete,
    Spline,
}

#[derive(Clone, Debug)]
struct SmilTrack {
    attr: String,
    transform_type: Option<String>,
    motion_path: Option<String>,
    additive_sum: bool,
    values: Vec<String>,
    key_times: Vec<f32>,
    key_splines: Vec<[f32; 4]>,
    calc_mode: CalcMode,
    timing: Timing,
}

#[derive(Clone, Debug, Default)]
struct SmilSchedule {
    id_timings: HashMap<String, (f32, f32)>,
    node_cycle_periods: HashMap<NodeId, f32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum CssEasing {
    CubicBezier(f32, f32, f32, f32),
    Steps { count: u32, jump_start: bool },
}

impl Default for CssEasing {
    fn default() -> Self {
        Self::CubicBezier(0.25, 0.1, 0.25, 1.0)
    }
}

impl CssEasing {
    fn evaluate(self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        match self {
            Self::CubicBezier(x1, y1, x2, y2) => solve_cubic_bezier(x, x1, y1, x2, y2),
            Self::Steps { count, jump_start } => {
                let n = count.max(1) as f32;
                if x >= 1.0 {
                    return 1.0;
                }
                if jump_start {
                    ((x * n).floor() + 1.0).min(n) / n
                } else {
                    (x * n).floor() / n
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum CssDirection {
    #[default]
    Normal,
    Reverse,
    Alternate,
    AlternateReverse,
}

impl CssDirection {
    fn initial_progress(self) -> f32 {
        match self {
            Self::Normal | Self::Alternate => 0.0,
            Self::Reverse | Self::AlternateReverse => 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct CssFillMode {
    forwards: bool,
    backwards: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum CssTransformBox {
    /// W3C CSS Transforms default on SVG elements: percentages and `center` resolve against `viewBox`.
    #[default]
    ViewBox,
    /// `transform-box: fill-box` / `content-box`: resolve against the element's own bounding box.
    FillBox,
}

#[derive(Clone, Debug)]
struct CssKeyframe {
    offset: f32,
    props: HashMap<String, String>,
    timing_function: Option<CssEasing>,
}

#[derive(Clone, Debug)]
struct CssAnimBinding {
    name: String,
    dur: f32,
    delay: f32,
    indefinite: bool,
    repeat_count: f32,
    fill_forwards: bool,
    fill_backwards: bool,
    easing: CssEasing,
    direction: CssDirection,
}

#[derive(Clone, Debug, Default)]
struct CssAnimDecl {
    /// `Some(vec![])` represents explicit `animation: none`, clearing inherited tracks.
    shorthand: Option<Vec<CssAnimBinding>>,
    names: Option<Vec<String>>,
    durations: Option<Vec<f32>>,
    delays: Option<Vec<f32>>,
    iterations: Option<Vec<(bool, f32)>>,
    easings: Option<Vec<CssEasing>>,
    directions: Option<Vec<CssDirection>>,
    fill_modes: Option<Vec<CssFillMode>>,
    transform_origin: Option<String>,
    transform_box: Option<CssTransformBox>,
}

impl CssAnimDecl {
    fn is_empty(&self) -> bool {
        self.shorthand.is_none()
            && self.names.is_none()
            && self.durations.is_none()
            && self.delays.is_none()
            && self.iterations.is_none()
            && self.easings.is_none()
            && self.directions.is_none()
            && self.fill_modes.is_none()
            && self.transform_origin.is_none()
            && self.transform_box.is_none()
    }
}

/// Cascaded CSS animation property state for a single element.
#[derive(Clone, Debug, Default)]
struct CssAnimCascade {
    names: Vec<String>,
    durations: Vec<f32>,
    delays: Vec<f32>,
    iterations: Vec<(bool, f32)>,
    easings: Vec<CssEasing>,
    directions: Vec<CssDirection>,
    fill_modes: Vec<CssFillMode>,
    transform_origin: Option<String>,
    transform_box: CssTransformBox,
}

impl CssAnimCascade {
    fn apply(&mut self, decl: &CssAnimDecl) {
        if let Some(o) = &decl.transform_origin {
            self.transform_origin = Some(o.clone());
        }
        if let Some(tb) = decl.transform_box {
            self.transform_box = tb;
        }
        // Shorthand resets all animation longhands per CSS Animations cascade rules.
        if let Some(shorthand) = &decl.shorthand {
            self.names = shorthand.iter().map(|b| b.name.clone()).collect();
            self.durations = shorthand.iter().map(|b| b.dur).collect();
            self.delays = shorthand.iter().map(|b| b.delay).collect();
            self.iterations = shorthand.iter().map(|b| (b.indefinite, b.repeat_count)).collect();
            self.easings = shorthand.iter().map(|b| b.easing).collect();
            self.directions = shorthand.iter().map(|b| b.direction).collect();
            self.fill_modes = shorthand
                .iter()
                .map(|b| CssFillMode {
                    forwards: b.fill_forwards,
                    backwards: b.fill_backwards,
                })
                .collect();
        }
        if let Some(names) = &decl.names {
            self.names = names
                .iter()
                .filter(|n| !n.eq_ignore_ascii_case("none"))
                .cloned()
                .collect();
        }
        if let Some(durs) = &decl.durations {
            self.durations = durs.clone();
        }
        if let Some(delays) = &decl.delays {
            self.delays = delays.clone();
        }
        if let Some(iters) = &decl.iterations {
            self.iterations = iters.clone();
        }
        if let Some(easings) = &decl.easings {
            self.easings = easings.clone();
        }
        if let Some(dirs) = &decl.directions {
            self.directions = dirs.clone();
        }
        if let Some(fills) = &decl.fill_modes {
            self.fill_modes = fills.clone();
        }
    }

    fn materialize(self) -> (Vec<CssAnimBinding>, Option<String>, CssTransformBox) {
        let mut out = Vec::with_capacity(self.names.len());
        for (idx, name) in self.names.into_iter().enumerate() {
            let dur = if self.durations.is_empty() {
                1.0
            } else {
                self.durations[idx % self.durations.len()].max(0.05)
            };
            let delay = if self.delays.is_empty() {
                0.0
            } else {
                self.delays[idx % self.delays.len()]
            };
            let (indefinite, repeat_count) = if self.iterations.is_empty() {
                (false, 1.0)
            } else {
                self.iterations[idx % self.iterations.len()]
            };
            let easing = if self.easings.is_empty() {
                CssEasing::default()
            } else {
                self.easings[idx % self.easings.len()]
            };
            let direction = if self.directions.is_empty() {
                CssDirection::Normal
            } else {
                self.directions[idx % self.directions.len()]
            };
            let fill = if self.fill_modes.is_empty() {
                CssFillMode::default()
            } else {
                self.fill_modes[idx % self.fill_modes.len()]
            };
            out.push(CssAnimBinding {
                name,
                dur,
                delay,
                indefinite,
                repeat_count,
                fill_forwards: fill.forwards,
                fill_backwards: fill.backwards,
                easing,
                direction,
            });
        }
        (out, self.transform_origin, self.transform_box)
    }
}

#[derive(Clone, Debug, Default)]
struct CssStyleInfo {
    keyframes: HashMap<String, Vec<CssKeyframe>>,
    rules: Vec<CssRule>,
    static_css_props: std::collections::HashSet<String>,
}

#[derive(Clone, Debug)]
struct CssRule {
    selectors: Vec<String>,
    decl: CssAnimDecl,
}

#[derive(Clone, Copy, Debug)]
struct InspectionDetails {
    spec: AnimationSpec,
    /// Offset in seconds into steady-state playback for looping CSS animations with positive startup delays.
    loop_steady_offset: f32,
}

/// Inspects an SVG document for SMIL or CSS animations and returns its playback specification.
///
/// Returns `None` when the document has no animatable tracks.
pub fn inspect_svg_animation(raw_svg: &str) -> Option<AnimationSpec> {
    let doc = Document::parse(raw_svg).ok()?;
    let css = parse_stylesheet(&doc);
    let schedule = collect_smil_schedule(&doc);
    inspect_parsed(&doc, &css, &schedule).map(|d| d.spec)
}

fn inspect_parsed(
    doc: &Document<'_>,
    css: &CssStyleInfo,
    schedule: &SmilSchedule,
) -> Option<InspectionDetails> {
    let mut any = false;
    let mut has_loop = false;
    let mut loop_periods: Vec<f32> = Vec::new();
    let mut max_loop_delay = 0.0_f32;
    let mut max_finite_end = 0.0_f32;

    for node in doc.descendants().filter(|n| n.is_element()) {
        if let Some(track) = parse_smil_track(node, schedule) {
            if let Some(ref path_d) = track.motion_path {
                if sample_motion_path(path_d, 0.0).is_none() {
                    continue;
                }
            }
            any = true;
            if let Some(period) = track.timing.cycle_period {
                has_loop = true;
                loop_periods.push(period);
            } else if track.timing.indefinite {
                has_loop = true;
                loop_periods.push(track.timing.dur);
                let latest_begin = track.timing.begins.iter().copied().fold(0.0_f32, f32::max);
                if latest_begin > 0.0 {
                    max_loop_delay = max_loop_delay.max(latest_begin);
                }
            } else {
                let latest_begin = track
                    .timing
                    .begins
                    .iter()
                    .copied()
                    .fold(0.0_f32, f32::max);
                let end = latest_begin.max(0.0) + track.timing.dur * track.timing.repeat_count;
                max_finite_end = max_finite_end.max(end);
            }
        }

        if !css.keyframes.is_empty() {
            let (anims, _, _) = resolve_element_css(node, css);
            for anim in anims {
                if css.keyframes.contains_key(&anim.name) {
                    any = true;
                    if anim.indefinite {
                        has_loop = true;
                        let cycle_dur = match anim.direction {
                            CssDirection::Alternate | CssDirection::AlternateReverse => {
                                anim.dur * 2.0
                            }
                            CssDirection::Normal | CssDirection::Reverse => anim.dur,
                        };
                        loop_periods.push(cycle_dur);
                        if anim.delay > 0.0 {
                            max_loop_delay = max_loop_delay.max(anim.delay);
                        }
                    } else {
                        let end = anim.delay.max(0.0) + anim.dur * anim.repeat_count;
                        max_finite_end = max_finite_end.max(end);
                    }
                }
            }
        }
    }

    if !any {
        return None;
    }

    if has_loop {
        let combined = combine_loop_periods(&loop_periods);
        let loop_secs = combined.clamp(0.25, 12.0);
        let loop_frames = if loop_secs <= 1.2 {
            36
        } else if loop_secs <= 3.0 {
            48
        } else {
            60
        };
        if max_finite_end > 0.05 {
            let intro_secs = max_finite_end.clamp(0.05, 4.0);
            let intro_frames = ((intro_secs * 24.0).round() as usize).clamp(6, 24);
            Some(InspectionDetails {
                spec: AnimationSpec::new(
                    PlaybackMode::IntroLoop {
                        intro_ms: intro_secs * 1000.0,
                        loop_ms: loop_secs * 1000.0,
                        intro_frames,
                    },
                    intro_frames + loop_frames,
                ),
                loop_steady_offset: max_loop_delay.max(max_finite_end),
            })
        } else {
            Some(InspectionDetails {
                spec: AnimationSpec::new(
                    PlaybackMode::Loop {
                        duration_ms: loop_secs * 1000.0,
                    },
                    loop_frames,
                ),
                loop_steady_offset: max_loop_delay,
            })
        }
    } else {
        let dur_secs = max_finite_end.clamp(0.2, 4.0);
        let frames = if dur_secs <= 1.2 { 36 } else { 48 };
        Some(InspectionDetails {
            spec: AnimationSpec::new(
                PlaybackMode::OneShot {
                    duration_ms: dur_secs * 1000.0,
                    reset_on_end: false,
                },
                frames,
            ),
            loop_steady_offset: 0.0,
        })
    }
}

/// Samples `frame_count` standalone static SVG documents evenly across the icon's animation cycle.
///
/// When animated strokes or transforms extend beyond the authored `viewBox` (for example a `scale(1.2)`
/// hover pulse), every sampled frame's `viewBox` is expanded uniformly so standalone SVG renderers do
/// not clip the motion. Use [`sample_svg_frames_with_bleed`] to also receive the normalized bleed ratio
/// for zero-jump layout alignment in UI containers.
pub fn sample_svg_frames(raw_svg: &str, frame_count: usize, color: Option<Rgb>) -> Vec<String> {
    sample_svg_frames_with_bleed(raw_svg, frame_count, color).0
}

/// Samples `frame_count` standalone static SVG documents together with the uniform normalized
/// bleed ratio (`0.0` when all frames remain inside the authored `viewBox`, up to `0.55`).
///
/// When `bleed > 0.0`, every returned SVG has its `viewBox` expanded symmetrically by
/// `bleed * width` on left/right and `bleed * height` on top/bottom so rendering it in a box
/// inset by `-bleed` with size `1.0 + 2.0 * bleed` preserves exact 1:1 resting pixel alignment
/// while letting overflowing animations render unclipped.
pub fn sample_svg_frames_with_bleed(
    raw_svg: &str,
    frame_count: usize,
    color: Option<Rgb>,
) -> (Vec<String>, f32) {
    let recolored;
    let source = match color {
        Some(rgb) => {
            recolored = svg::recolor_adaptive(raw_svg, rgb);
            recolored.as_str()
        }
        None => raw_svg,
    };

    let count = frame_count.max(2);
    let Ok(doc) = Document::parse(source) else {
        return (vec![source.to_owned(); count], 0.0);
    };
    let css = parse_stylesheet(&doc);
    let schedule = collect_smil_schedule(&doc);
    let Some(details) = inspect_parsed(&doc, &css, &schedule) else {
        return (vec![source.to_owned(); count], 0.0);
    };

    let root = doc.root_element();
    let view_box = parse_view_box(root);
    let bleed_view_box = reliable_view_box(root);

    let mut frames: Vec<String> = match details.spec.mode {
        PlaybackMode::IntroLoop {
            intro_ms,
            loop_ms,
            intro_frames,
        } => {
            let intro_secs = (intro_ms / 1000.0).max(0.05);
            let loop_secs = (loop_ms / 1000.0).max(0.05);
            let eff_intro = if count == details.spec.frame_count {
                intro_frames.min(count - 1).max(1)
            } else {
                ((intro_frames as f32 / details.spec.frame_count.max(1) as f32) * count as f32)
                    .round()
                    .clamp(1.0, (count - 1) as f32) as usize
            };
            let eff_loop = (count - eff_intro).max(1);
            let offset = details.loop_steady_offset;
            (0..count)
                .map(|i| {
                    let time = if i < eff_intro {
                        (i as f32 / eff_intro as f32) * intro_secs
                    } else {
                        offset + ((i - eff_intro) as f32 / eff_loop as f32) * loop_secs
                    };
                    render_node_at(root, time, &css, &schedule, view_box)
                })
                .collect()
        }
        _ => {
            let duration_secs = (details.spec.duration_ms() / 1000.0).max(0.05);
            let loops = details.spec.loops();
            let offset = if loops { details.loop_steady_offset } else { 0.0 };
            (0..count)
                .map(|i| {
                    let progress = if loops {
                        i as f32 / count as f32
                    } else {
                        i as f32 / (count - 1) as f32
                    };
                    let time = offset + progress * duration_secs;
                    render_node_at(root, time, &css, &schedule, view_box)
                })
                .collect()
        }
    };

    let bleed = match bleed_view_box {
        Some(vb) => {
            let b = compute_frames_bleed(&frames, vb);
            if b > 0.0 {
                for frame in &mut frames {
                    *frame = expand_svg_view_box(frame, vb, b);
                }
            }
            b
        }
        None => 0.0,
    };
    (frames, bleed)
}

/// Evaluates `raw_svg` at a single timestamp `time_secs` into a standalone static SVG document.
pub fn sample_svg_at(raw_svg: &str, time_secs: f32, color: Option<Rgb>) -> String {
    let recolored;
    let source = match color {
        Some(rgb) => {
            recolored = svg::recolor_adaptive(raw_svg, rgb);
            recolored.as_str()
        }
        None => raw_svg,
    };
    let Ok(doc) = Document::parse(source) else {
        return source.to_owned();
    };
    let css = parse_stylesheet(&doc);
    let schedule = collect_smil_schedule(&doc);
    let root = doc.root_element();
    let view_box = parse_view_box(root);
    render_node_at(root, time_secs, &css, &schedule, view_box)
}

/// Where an SVG animation's authored static resting pose sits on its sampled timeline.
#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum RestAnchor {
    /// Resting pose matches frame 0; deactivating mid-flight reverses smoothly back to frame 0.
    Start,
    /// Draw-in `OneShot` whose frame 0 hides strokes/opacity and whose final frame matches
    /// the static resting pose; deactivating mid-flight completes forward to the end pose.
    End,
    /// Looping animation whose static resting pose was sampled mid-cycle (normalized `0.0..1.0`
    /// inside the steady-state loop).
    LoopPhase(f32),
}

fn needs_mid_cycle_static_pose(
    doc: &Document<'_>,
    css: &CssStyleInfo,
    schedule: &SmilSchedule,
) -> bool {
    !css.keyframes.is_empty()
        || doc.descendants().filter(|n| n.is_element()).any(|n| {
            parse_smil_track(n, schedule).is_some_and(|t| {
                if !(t.timing.indefinite || t.timing.cycle_period.is_some()) {
                    return false;
                }
                match t.attr.as_str() {
                    "r" | "rx" | "ry" | "cx" | "cy" | "x" | "y" | "width" | "height" => true,
                    "stroke-dasharray" | "stroke-dashoffset" => {
                        let parent = n.parent_element();
                        let has_inherited_dash = parent.is_some_and(|p| {
                            p.ancestors()
                                .any(|a| a.is_element() && a.attribute("stroke-dasharray").is_some())
                        });
                        let has_solid_none = parent.is_some_and(|p| {
                            p.children().filter(|c| c.is_element()).any(|c| {
                                parse_smil_track(c, schedule).is_some_and(|st| {
                                    st.attr == "stroke-dasharray"
                                        && st
                                            .values
                                            .iter()
                                            .any(|v| v.trim().eq_ignore_ascii_case("none"))
                                })
                            })
                        });
                        !has_solid_none && (has_inherited_dash || t.attr == "stroke-dasharray")
                    }
                    _ => false,
                }
            })
        })
}

#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
fn is_draw_in_oneshot(doc: &Document<'_>, css: &CssStyleInfo, schedule: &SmilSchedule) -> bool {
    let smil_draw_in = doc.descendants().filter(|n| n.is_element()).any(|n| {
        parse_smil_track(n, schedule).is_some_and(|t| {
            if t.timing.indefinite || t.timing.cycle_period.is_some() || t.values.len() < 2 {
                return false;
            }
            let first = t.values.first().and_then(|v| parse_f32_prefix(v));
            let last = t.values.last().and_then(|v| parse_f32_prefix(v));
            match (t.attr.as_str(), first, last) {
                ("stroke-dashoffset", Some(a), Some(b)) => a.abs() > 0.5 && b.abs() <= 0.5,
                ("opacity" | "fill-opacity" | "stroke-opacity", Some(a), Some(b)) => {
                    a <= 0.05 && b >= 0.9
                }
                _ => false,
            }
        })
    });
    if smil_draw_in {
        return true;
    }
    css.keyframes.values().any(|frames| {
        let Some(first) = frames.first() else {
            return false;
        };
        let Some(last) = frames.last() else {
            return false;
        };
        if first.offset > 0.05 || last.offset < 0.95 {
            return false;
        }
        let opacity_draw_in = first
            .props
            .get("opacity")
            .and_then(|v| parse_f32_prefix(v))
            .is_some_and(|a| a <= 0.05)
            && last
                .props
                .get("opacity")
                .and_then(|v| parse_f32_prefix(v))
                .is_some_and(|b| b >= 0.9);
        let dash_draw_in = first
            .props
            .get("stroke-dashoffset")
            .and_then(|v| parse_f32_prefix(v))
            .is_some_and(|a| a.abs() > 0.5)
            && last
                .props
                .get("stroke-dashoffset")
                .and_then(|v| parse_f32_prefix(v))
                .is_some_and(|b| b.abs() <= 0.5);
        opacity_draw_in || dash_draw_in
    })
}

/// Determines where the static resting pose aligns on an animated SVG's timeline.
#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
pub(crate) fn inspect_svg_rest_anchor(raw_svg: &str) -> RestAnchor {
    let Ok(doc) = Document::parse(raw_svg) else {
        return RestAnchor::Start;
    };
    let css = parse_stylesheet(&doc);
    let schedule = collect_smil_schedule(&doc);
    let Some(details) = inspect_parsed(&doc, &css, &schedule) else {
        return RestAnchor::Start;
    };
    if details.spec.loops() {
        if needs_mid_cycle_static_pose(&doc, &css, &schedule) {
            return RestAnchor::LoopPhase(0.35);
        }
        return RestAnchor::Start;
    }
    if matches!(details.spec.mode, PlaybackMode::OneShot { .. })
        && is_draw_in_oneshot(&doc, &css, &schedule)
    {
        return RestAnchor::End;
    }
    RestAnchor::Start
}

/// Samples a representative mid-cycle still pose for looping SVG animations
/// whose un-animated markup would otherwise collapse (CSS `@keyframes` loops
/// or SMIL loops animating geometry / dash attributes such as `r`, `cx`, `width`,
/// `height`, `stroke-dasharray`, `stroke-dashoffset`).
///
/// Returns `None` for non-animated icons, one-shot animations, and pure
/// transform/opacity loops (whose authored resting `static_svg` is already
/// complete and unclipped).
pub fn sample_static_pose(raw_svg: &str, color: Option<Rgb>) -> Option<String> {
    let recolored;
    let source = match color {
        Some(rgb) => {
            recolored = svg::recolor_adaptive(raw_svg, rgb);
            recolored.as_str()
        }
        None => raw_svg,
    };
    let doc = Document::parse(source).ok()?;
    let css = parse_stylesheet(&doc);
    let schedule = collect_smil_schedule(&doc);
    let details = inspect_parsed(&doc, &css, &schedule)?;
    if !details.spec.loops() || !needs_mid_cycle_static_pose(&doc, &css, &schedule) {
        return None;
    }
    let duration_secs = match details.spec.mode {
        PlaybackMode::IntroLoop { loop_ms, .. } => (loop_ms / 1000.0).max(0.05),
        _ => (details.spec.duration_ms() / 1000.0).max(0.05),
    };
    let time = details.loop_steady_offset + duration_secs * 0.35;
    let root = doc.root_element();
    let view_box = parse_view_box(root);
    Some(render_node_at(root, time, &css, &schedule, view_box))
}

fn parse_view_box(root: Node<'_, '_>) -> [f32; 4] {
    if let Some(vb) = root.attribute("viewBox") {
        let nums = parse_number_list(vb);
        if nums.len() >= 4 {
            return [nums[0], nums[1], nums[2], nums[3]];
        }
    }
    let w = root.attribute("width").and_then(parse_f32_prefix).unwrap_or(24.0);
    let h = root.attribute("height").and_then(parse_f32_prefix).unwrap_or(24.0);
    [0.0, 0.0, w, h]
}

/// Returns a reliable user-space `viewBox` only when authored explicitly or derivable
/// from pure CSS-pixel `width`/`height` attributes (never physical units like `1in`).
fn reliable_view_box(root: Node<'_, '_>) -> Option<[f32; 4]> {
    if let Some(vb) = root.attribute("viewBox") {
        let nums = parse_number_list(vb);
        if nums.len() >= 4 && nums[2] > 0.0 && nums[3] > 0.0 {
            return Some([nums[0], nums[1], nums[2], nums[3]]);
        }
        return None;
    }
    let w = root.attribute("width").and_then(parse_px_attr)?;
    let h = root.attribute("height").and_then(parse_px_attr)?;
    (w > 0.0 && h > 0.0).then_some([0.0, 0.0, w, h])
}

fn render_node_at(
    node: Node<'_, '_>,
    time: f32,
    css: &CssStyleInfo,
    schedule: &SmilSchedule,
    view_box: [f32; 4],
) -> String {
    let mut out = String::with_capacity(512);
    write_element(&mut out, node, time, css, schedule, view_box, true);
    out
}

/// Combines looping track periods via exact LCM (at 10 ms granularity) when the
/// combined period stays within a seamless 12-second ceiling (e.g. `ring-resize`
/// 2s + 1.5s = 6s, `gooey-balls-2` 2s + 0.75s = 6s, `clock` 9s + 0.75s = 9s,
/// `rocket` 6s reverse round-trip = 12s).
fn combine_loop_periods(periods: &[f32]) -> f32 {
    const MAX_COMBINED_CS: u64 = 1200; // 12.0 seconds in 10 ms centiseconds
    let mut max_dur = 0.0_f32;
    let mut acc_cs: u64 = 0;
    for &p in periods {
        if !p.is_finite() || p <= 0.0 {
            continue;
        }
        max_dur = max_dur.max(p);
        let cs = (p * 100.0).round().max(1.0) as u64;
        if acc_cs == 0 {
            acc_cs = cs;
        } else {
            let g = gcd_u64(acc_cs, cs);
            let lcm = acc_cs.saturating_mul(cs / g);
            if lcm <= MAX_COMBINED_CS {
                acc_cs = lcm;
            }
        }
    }
    let lcm_secs = acc_cs as f32 / 100.0;
    max_dur.max(lcm_secs)
}

fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a.max(1)
}

fn resolve_element_css(
    node: Node<'_, '_>,
    css: &CssStyleInfo,
) -> (Vec<CssAnimBinding>, Option<String>, CssTransformBox) {
    let mut cascade = CssAnimCascade::default();
    for rule in &css.rules {
        if rule_matches(rule, node) {
            cascade.apply(&rule.decl);
        }
    }
    if let Some(style_attr) = node.attribute("style") {
        let decls = parse_declarations(style_attr);
        let inline_decl = parse_css_anim_decl(&decls);
        if !inline_decl.is_empty() {
            cascade.apply(&inline_decl);
        }
    }
    cascade.materialize()
}

fn write_element(
    out: &mut String,
    node: Node<'_, '_>,
    time: f32,
    css: &CssStyleInfo,
    schedule: &SmilSchedule,
    view_box: [f32; 4],
    is_root: bool,
) {
    let tag = node.tag_name().name();
    if ANIMATION_TAGS.contains(&tag) {
        return;
    }

    if tag == "style" {
        let cleaned = strip_animation_css(node.text().unwrap_or(""), css, time);
        if !cleaned.trim().is_empty() {
            out.push_str("<style>");
            out.push_str(&cleaned);
            out.push_str("</style>");
        }
        return;
    }

    let transform_attr_name = if tag == "pattern" {
        "patternTransform"
    } else if tag == "linearGradient" || tag == "radialGradient" {
        "gradientTransform"
    } else {
        "transform"
    };

    // Collect animated attribute overrides from SMIL child elements using SMIL sandwich priority:
    // active intervals beat frozen intervals; among equal states, most recently started wins.
    let mut smil_attrs: HashMap<String, (bool, f32, usize, String)> = HashMap::new();
    let mut transform_base = node.attribute(transform_attr_name).map(str::to_owned);
    let mut transform_extra: Vec<String> = Vec::new();
    let mut transform_replaced: Option<(bool, f32, usize, String)> = None;

    for (doc_order, child) in node.children().filter(|c| c.is_element()).enumerate() {
        if let Some(track) = parse_smil_track(child, schedule) {
            if let Some(path_d) = &track.motion_path {
                if let Some((_, _, t)) = track.timing.eval_smil(time) {
                    if let Some((x, y)) = sample_motion_path(path_d, t) {
                        transform_extra.push(format!("translate({} {})", fmt_num(x), fmt_num(y)));
                    }
                }
            } else if let Some((is_active, started_at, val)) =
                evaluate_smil_track_timed(&track, time, node.attribute(track.attr.as_str()))
            {
                if let Some(kind) = &track.transform_type {
                    let formatted = format_smil_transform(kind, &val);
                    if track.additive_sum {
                        transform_extra.push(formatted);
                    } else {
                        let replace = match &transform_replaced {
                            None => true,
                            Some((old_act, old_start, old_ord, _)) => {
                                smil_beats((is_active, started_at, doc_order), (*old_act, *old_start, *old_ord))
                            }
                        };
                        if replace {
                            transform_replaced = Some((is_active, started_at, doc_order, formatted));
                        }
                    }
                } else {
                    let replace = match smil_attrs.get(&track.attr) {
                        None => true,
                        Some((old_act, old_start, old_ord, _)) => {
                            smil_beats((is_active, started_at, doc_order), (*old_act, *old_start, *old_ord))
                        }
                    };
                    if replace {
                        smil_attrs.insert(track.attr.clone(), (is_active, started_at, doc_order, val));
                    }
                }
            }
        }
    }

    let mut attr_overrides: HashMap<String, String> = smil_attrs
        .into_iter()
        .map(|(k, (_, _, _, v))| (k, v))
        .collect();
    let mut replaced_transform = transform_replaced.map(|(_, _, _, v)| v);

    // Collect animated attribute overrides from cascaded CSS rules and inline `style`.
    // Per CSS Animations default `replace` composition, the last active animation wins per property.
    let mut css_transform: Option<String> = None;
    let (css_anims, css_origin, css_tbox) = resolve_element_css(node, css);
    for anim in &css_anims {
        let Some(frames) = css.keyframes.get(&anim.name) else {
            continue;
        };
        let evaluated = evaluate_css_animation(anim, frames, time, node);
        for (prop, value) in evaluated {
            if prop == "transform" {
                css_transform = Some(value);
            } else if prop != "transform-origin" && prop != "transform-box" {
                attr_overrides.insert(prop.clone(), sanitize_svg_attr_value(&prop, value));
            }
        }
    }

    // Per CSS Transforms / SVG2 spec, CSS `transform` overrides the SVG `transform` presentation attribute.
    if let Some(ct) = css_transform {
        if let Some(svg_t) =
            css_transform_to_svg(&ct, css_origin.as_deref(), css_tbox, node, view_box)
        {
            replaced_transform = Some(svg_t);
        }
    }

    let has_animated_transform = replaced_transform.is_some() || !transform_extra.is_empty();
    let final_transform = compose_transforms(transform_base.take(), replaced_transform, &transform_extra);
    // SVG root `<svg>` does not reliably apply `transform` across renderers;
    // wrap root children in a `<g transform="...">` instead.
    let root_wrapper_transform = if is_root {
        final_transform
    } else {
        if has_animated_transform
            && let Some(t) = final_transform
        {
            attr_overrides.insert(transform_attr_name.to_owned(), t);
        }
        None
    };

    out.push('<');
    out.push_str(tag);

    if is_root && node.attribute("xmlns").is_none() {
        out.push_str(" xmlns=\"http://www.w3.org/2000/svg\"");
    }
    if is_root && node.attribute("viewBox").is_none() {
        if let (Some(w), Some(h)) = (
            node.attribute("width").and_then(parse_px_attr),
            node.attribute("height").and_then(parse_px_attr),
        ) {
            let vb = format!("0 0 {} {}", fmt_num(w), fmt_num(h));
            push_attr(out, "viewBox", &vb);
        }
    }

    let transform_overridden = has_animated_transform;
    let css_inline_overrides: Vec<(&str, &str)> = if !css.static_css_props.is_empty() {
        let mut list: Vec<(&str, &str)> = attr_overrides
            .iter()
            .filter(|(k, _)| {
                is_css_presentation_prop(k) && css.static_css_props.contains(&k.to_ascii_lowercase())
            })
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        list.sort_by_key(|(k, _)| *k);
        list
    } else {
        Vec::new()
    };

    let mut written_attrs: Vec<&str> = Vec::new();
    let mut wrote_style_attr = false;
    for attr in node.attributes() {
        let name = attr.name();
        let qualified = match attr.namespace() {
            Some("http://www.w3.org/1999/xlink") => format!("xlink:{name}"),
            _ => name.to_owned(),
        };
        if qualified == "style" {
            let mut cleaned =
                strip_inline_animation_style(attr.value(), &attr_overrides, transform_overridden);
            for &(prop, val) in &css_inline_overrides {
                if !cleaned.is_empty() {
                    cleaned.push(';');
                }
                cleaned.push_str(prop);
                cleaned.push(':');
                cleaned.push_str(val);
            }
            if !cleaned.is_empty() {
                push_attr(out, "style", &cleaned);
            }
            wrote_style_attr = true;
            written_attrs.push(name);
            continue;
        }
        if is_root && root_wrapper_transform.is_some() && qualified == transform_attr_name {
            written_attrs.push(name);
            continue;
        }
        if let Some(override_val) = attr_overrides.get(&qualified) {
            push_attr(out, &qualified, override_val);
            written_attrs.push(name);
            continue;
        }
        push_attr(out, &qualified, attr.value());
        written_attrs.push(name);
    }

    if !wrote_style_attr && !css_inline_overrides.is_empty() {
        let style_str = css_inline_overrides
            .iter()
            .map(|(k, v)| format!("{k}:{v}"))
            .collect::<Vec<_>>()
            .join(";");
        push_attr(out, "style", &style_str);
    }

    // Ensure xmlns:xlink is emitted if needed on root.
    if is_root
        && node.lookup_namespace_uri(Some("xlink")).is_some()
        && node.attribute("xmlns:xlink").is_none()
    {
        out.push_str(" xmlns:xlink=\"http://www.w3.org/1999/xlink\"");
    }

    let mut extra_keys: Vec<&String> = attr_overrides
        .keys()
        .filter(|k| !written_attrs.iter().any(|w| *w == k.as_str()))
        .collect();
    extra_keys.sort();
    for key in extra_keys {
        push_attr(out, key, &attr_overrides[key]);
    }

    let has_renderable_child = node.children().any(|c| {
        if c.is_element() {
            !ANIMATION_TAGS.contains(&c.tag_name().name())
        } else {
            c.is_text() && !c.text().unwrap_or("").trim().is_empty()
        }
    });

    if !has_renderable_child {
        out.push_str("/>");
        return;
    }

    out.push('>');
    if let Some(ref wrapper_t) = root_wrapper_transform {
        out.push_str("<g");
        push_attr(out, "transform", wrapper_t);
        out.push('>');
    }
    for child in node.children() {
        if child.is_element() {
            write_element(out, child, time, css, schedule, view_box, false);
        } else if child.is_text() {
            if let Some(txt) = child.text() {
                if !txt.trim().is_empty() {
                    escape_xml_text(out, txt);
                }
            }
        }
    }
    if root_wrapper_transform.is_some() {
        out.push_str("</g>");
    }
    out.push_str("</");
    out.push_str(tag);
    out.push('>');
}

fn smil_beats(candidate: (bool, f32, usize), incumbent: (bool, f32, usize)) -> bool {
    if candidate.0 != incumbent.0 {
        return candidate.0;
    }
    if (candidate.1 - incumbent.1).abs() > 1e-4 {
        return candidate.1 > incumbent.1;
    }
    candidate.2 >= incumbent.2
}

fn push_attr(out: &mut String, name: &str, value: &str) {
    out.push(' ');
    out.push_str(name);
    out.push_str("=\"");
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("&quot;"),
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out.push('"');
}

fn escape_xml_text(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
}

fn compose_transforms(
    base: Option<String>,
    replaced: Option<String>,
    extra: &[String],
) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(rep) = replaced {
        if !rep.trim().is_empty() {
            parts.push(rep);
        }
    } else if let Some(b) = base {
        if !b.trim().is_empty() {
            parts.push(b);
        }
    }
    for e in extra {
        if !e.trim().is_empty() {
            parts.push(e.clone());
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

// --- SMIL parsing & evaluation ----------------------------------------------

fn collect_smil_schedule(doc: &Document<'_>) -> SmilSchedule {
    let mut map: HashMap<String, (f32, f32)> = HashMap::new();
    let anim_nodes: Vec<Node<'_, '_>> = doc
        .descendants()
        .filter(|n| {
            n.is_element()
                && matches!(
                    n.tag_name().name(),
                    "animate" | "animateTransform" | "animateMotion" | "set"
                )
        })
        .collect();

    // Map each SMIL `id` to its NodeId and collect `begin` dependency edges (`src_id -> dependent_node`).
    let mut id_to_node: HashMap<String, NodeId> = HashMap::new();
    let mut dependents: HashMap<NodeId, Vec<NodeId>> = HashMap::new();
    for &node in &anim_nodes {
        if let Some(id) = node.attribute("id") {
            id_to_node.insert(id.to_owned(), node.id());
        }
    }
    for &node in &anim_nodes {
        let Some(raw_begin) = node.attribute("begin") else {
            continue;
        };
        for tok in raw_begin.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(ref_id) = extract_syncbase_id(tok) {
                if let Some(&src_node) = id_to_node.get(ref_id) {
                    dependents.entry(src_node).or_default().push(node.id());
                }
            }
        }
    }

    // Iterate until convergence so long id.begin / id.end chains (e.g. 12-dot spinners) resolve completely.
    let max_passes = (anim_nodes.len() + 2).min(64);
    for _ in 0..max_passes {
        let mut changed = false;
        for &node in &anim_nodes {
            let Some(id) = node.attribute("id") else {
                continue;
            };
            let begin = parse_begin_first(node.attribute("begin"), &map).unwrap_or(0.0);
            let dur = parse_duration(node.attribute("dur")).unwrap_or(0.0);
            let entry = (begin, begin + dur);
            let prev = map.get(id).copied();
            if prev.map_or(true, |(b, e)| (b - entry.0).abs() > 1e-4 || (e - entry.1).abs() > 1e-4) {
                map.insert(id.to_owned(), entry);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    // Identify true cyclic SMIL graphs: a node whose `begin` contains a resolved first start AND a
    // syncbase reference (`otherId.end...` / `otherId.begin...`) reachable from this node in the
    // dependency graph. Only members of that cyclic component and its downstream dependents loop.
    let mut node_cycle_periods: HashMap<NodeId, f32> = HashMap::new();
    for &node in &anim_nodes {
        let Some(raw_begin) = node.attribute("begin") else {
            continue;
        };
        let parts: Vec<&str> = raw_begin
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if parts.len() < 2 {
            continue;
        }
        let Some(first) = parse_begin_token(parts[0], &map) else {
            continue;
        };
        for &later in &parts[1..] {
            let Some(ref_id) = extract_syncbase_id(later) else {
                // Constant second start time (e.g. `begin="0s;1s"`) is a finite schedule, not a cycle.
                continue;
            };
            let Some(&target_node) = id_to_node.get(ref_id) else {
                continue;
            };
            let Some(second) = parse_begin_token(later, &map) else {
                continue;
            };
            let period = second - first;
            if period <= 0.05 {
                continue;
            }
            // BFS forward from `node.id()` through `dependents` to confirm `target_node` is reachable
            // (proving a genuine cycle) and collect every downstream track driven by this cycle.
            let mut visited: HashSet<NodeId> = HashSet::new();
            let mut queue: Vec<NodeId> = vec![node.id()];
            visited.insert(node.id());
            while let Some(cur) = queue.pop() {
                if let Some(nexts) = dependents.get(&cur) {
                    for &nxt in nexts {
                        if visited.insert(nxt) {
                            queue.push(nxt);
                        }
                    }
                }
            }
            if visited.contains(&target_node) {
                for member in visited {
                    node_cycle_periods
                        .entry(member)
                        .and_modify(|p| *p = p.max(period))
                        .or_insert(period);
                }
            }
        }
    }

    SmilSchedule {
        id_timings: map,
        node_cycle_periods,
    }
}

fn extract_syncbase_id(token: &str) -> Option<&str> {
    let (id, tail) = token.trim().split_once('.')?;
    let id = id.trim();
    if id.is_empty() {
        return None;
    }
    if tail.starts_with("end") || tail.starts_with("begin") {
        Some(id)
    } else {
        None
    }
}

fn parse_smil_track(node: Node<'_, '_>, schedule: &SmilSchedule) -> Option<SmilTrack> {
    let tag = node.tag_name().name();
    if !matches!(tag, "animate" | "animateTransform" | "animateMotion" | "set") {
        return None;
    }

    let cycle_period_opt = schedule.node_cycle_periods.get(&node.id()).copied();
    let begins = if cycle_period_opt.is_some() {
        vec![parse_begin_first(node.attribute("begin"), &schedule.id_timings).unwrap_or(0.0)]
    } else {
        let mut list = parse_begin_all(node.attribute("begin"), &schedule.id_timings);
        if list.is_empty() {
            list.push(0.0);
        }
        list
    };
    let fill_forwards = node
        .attribute("fill")
        .is_some_and(|v| v.eq_ignore_ascii_case("freeze"));

    if tag == "animateMotion" {
        let path_d = node.attribute("path")?.trim().to_owned();
        if path_d.is_empty() {
            return None;
        }
        let dur = parse_duration(node.attribute("dur"))?;
        if dur <= 0.0 {
            return None;
        }
        let (indefinite, repeat_count) = parse_repeat_count(node.attribute("repeatCount"));
        let cycle_period = if indefinite { None } else { cycle_period_opt };
        return Some(SmilTrack {
            attr: "transform".to_owned(),
            transform_type: None,
            motion_path: Some(path_d),
            additive_sum: true,
            values: Vec::new(),
            key_times: Vec::new(),
            key_splines: Vec::new(),
            calc_mode: CalcMode::Linear,
            timing: Timing {
                begins,
                dur,
                indefinite,
                repeat_count,
                fill_forwards,
                fill_backwards: false,
                cycle_period,
            },
        });
    }

    let attr = node.attribute("attributeName")?.trim().to_owned();
    let transform_type = if tag == "animateTransform" {
        Some(node.attribute("type").unwrap_or("translate").trim().to_owned())
    } else {
        None
    };

    if tag == "set" {
        let to = node.attribute("to")?.trim().to_owned();
        let dur = parse_duration(node.attribute("dur")).unwrap_or(0.001);
        return Some(SmilTrack {
            attr,
            transform_type: None,
            motion_path: None,
            additive_sum: false,
            values: vec![to],
            key_times: vec![0.0],
            key_splines: Vec::new(),
            calc_mode: CalcMode::Discrete,
            timing: Timing {
                begins,
                dur,
                indefinite: false,
                repeat_count: 1.0,
                fill_forwards,
                fill_backwards: false,
                cycle_period: cycle_period_opt,
            },
        });
    }

    let dur = parse_duration(node.attribute("dur"))?;
    if dur <= 0.0 {
        return None;
    }
    let (indefinite, repeat_count) = parse_repeat_count(node.attribute("repeatCount"));
    let cycle_period = if indefinite { None } else { cycle_period_opt };

    let values: Vec<String> = if let Some(raw_values) = node.attribute("values") {
        raw_values
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    } else if let (Some(from), Some(to)) = (node.attribute("from"), node.attribute("to")) {
        vec![from.trim().to_owned(), to.trim().to_owned()]
    } else if let Some(to) = node.attribute("to") {
        // Initial value comes from parent element attribute at evaluation time.
        vec![String::new(), to.trim().to_owned()]
    } else {
        return None;
    };
    if values.is_empty() {
        return None;
    }

    let calc_mode = match node.attribute("calcMode").map(str::trim) {
        Some(m) if m.eq_ignore_ascii_case("discrete") => CalcMode::Discrete,
        Some(m) if m.eq_ignore_ascii_case("spline") => CalcMode::Spline,
        _ => CalcMode::Linear,
    };

    let key_times: Vec<f32> = node
        .attribute("keyTimes")
        .map(|kt| {
            kt.split(';')
                .filter_map(|s| s.trim().parse::<f32>().ok())
                .collect()
        })
        .unwrap_or_default();

    let key_splines: Vec<[f32; 4]> = node
        .attribute("keySplines")
        .map(|ks| {
            ks.split(';')
                .filter_map(|seg| {
                    let nums = parse_number_list(seg);
                    if nums.len() == 4 {
                        Some([nums[0], nums[1], nums[2], nums[3]])
                    } else {
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let additive_sum = node
        .attribute("additive")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("sum"));

    Some(SmilTrack {
        attr,
        transform_type,
        motion_path: None,
        additive_sum,
        values,
        key_times,
        key_splines,
        calc_mode,
        timing: Timing {
            begins,
            dur,
            indefinite,
            repeat_count,
            fill_forwards,
            fill_backwards: false,
            cycle_period,
        },
    })
}

fn parse_repeat_count(raw: Option<&str>) -> (bool, f32) {
    match raw {
        Some(v) if v.trim().eq_ignore_ascii_case("indefinite") => (true, f32::INFINITY),
        Some(v) => (false, v.trim().parse::<f32>().unwrap_or(1.0).max(1.0)),
        None => (false, 1.0),
    }
}

fn evaluate_smil_track_timed(
    track: &SmilTrack,
    time: f32,
    base_attr: Option<&str>,
) -> Option<(bool, f32, String)> {
    let (is_active, started_at, t) = track.timing.eval_smil(time)?;
    let value = interpolate_smil_value(track, t, base_attr);
    Some((is_active, started_at, value))
}

fn interpolate_smil_value(track: &SmilTrack, t: f32, base_attr: Option<&str>) -> String {
    if track.values.len() == 1 {
        return track.values[0].clone();
    }

    let first_owned;
    let first_str = if track.values[0].is_empty() {
        first_owned = base_attr.unwrap_or("0").trim().to_owned();
        first_owned.as_str()
    } else {
        track.values[0].as_str()
    };

    let n = track.values.len();
    let get_val = |idx: usize| -> &str {
        if idx == 0 {
            first_str
        } else {
            track.values[idx].as_str()
        }
    };

    let times: Vec<f32> = if track.key_times.len() == n {
        track.key_times.clone()
    } else if track.calc_mode == CalcMode::Discrete {
        (0..n).map(|i| i as f32 / n as f32).collect()
    } else {
        (0..n).map(|i| i as f32 / (n - 1) as f32).collect()
    };

    if track.calc_mode == CalcMode::Discrete {
        let mut seg = 0;
        while seg + 1 < n && t + 1e-6 >= times[seg + 1] {
            seg += 1;
        }
        return get_val(seg).to_owned();
    }

    if t <= times[0] {
        return get_val(0).to_owned();
    }
    if t >= times[n - 1] {
        return get_val(n - 1).to_owned();
    }

    let mut seg = 0;
    while seg + 1 < n && t > times[seg + 1] {
        seg += 1;
    }
    let t0 = times[seg];
    let t1 = times[seg + 1];
    let raw_frac = if (t1 - t0).abs() < 1e-6 {
        1.0
    } else {
        ((t - t0) / (t1 - t0)).clamp(0.0, 1.0)
    };

    let is_path_d = track.attr == "d";
    match track.calc_mode {
        CalcMode::Discrete => get_val(seg).to_owned(),
        CalcMode::Linear => {
            if is_path_d {
                interpolate_path_d(get_val(seg), get_val(seg + 1), raw_frac)
            } else {
                interpolate_value(get_val(seg), get_val(seg + 1), raw_frac)
            }
        }
        CalcMode::Spline => {
            let eased = track
                .key_splines
                .get(seg)
                .map_or(raw_frac, |s| solve_cubic_bezier(raw_frac, s[0], s[1], s[2], s[3]));
            if is_path_d {
                interpolate_path_d(get_val(seg), get_val(seg + 1), eased)
            } else {
                interpolate_value(get_val(seg), get_val(seg + 1), eased)
            }
        }
    }
}

impl Timing {
    /// Evaluates SMIL timing, returning `(is_active, instance_begin, local_progress)`.
    fn eval_smil(&self, time: f32) -> Option<(bool, f32, f32)> {
        if let Some(period) = self.cycle_period {
            let base_begin = self.begins.first().copied().unwrap_or(0.0);
            let k = ((time - base_begin) / period).floor();
            let started_at = base_begin + k * period;
            let wrapped = time - started_at;
            if wrapped <= self.dur {
                return Some((true, started_at, (wrapped / self.dur).clamp(0.0, 1.0)));
            }
            if self.fill_forwards {
                return Some((false, started_at, 1.0));
            }
            return None;
        }

        // Choose the most recent begin instance at or before `time`.
        let begin = self
            .begins
            .iter()
            .copied()
            .filter(|&b| b <= time + 1e-6)
            .reduce(f32::max)?;
        let elapsed = (time - begin).max(0.0);
        if self.indefinite {
            let wrapped = elapsed.rem_euclid(self.dur);
            return Some((true, begin, (wrapped / self.dur).clamp(0.0, 1.0)));
        }
        let total = self.dur * self.repeat_count;
        if elapsed >= total {
            if self.fill_forwards {
                return Some((false, begin, 1.0));
            }
            return None;
        }
        let cycle = (elapsed % self.dur) / self.dur;
        Some((true, begin, cycle.clamp(0.0, 1.0)))
    }

    /// Evaluates CSS animation timing with full `fill-mode` (`forwards`/`backwards`/`both`) and `direction`.
    fn local_progress_directed(&self, time: f32, direction: CssDirection) -> Option<f32> {
        let begin = self.begins.first().copied().unwrap_or(0.0);
        let elapsed = time - begin;
        if elapsed < 0.0 {
            if self.fill_backwards {
                return Some(direction.initial_progress());
            }
            return None;
        }
        let (cycle_idx, raw_cycle) = if self.indefinite {
            let idx = (elapsed / self.dur).floor() as i64;
            let wrapped = elapsed.rem_euclid(self.dur);
            (idx, (wrapped / self.dur).clamp(0.0, 1.0))
        } else {
            let total = self.dur * self.repeat_count;
            if elapsed >= total {
                if !self.fill_forwards {
                    return None;
                }
                let final_cycle = (self.repeat_count.ceil() as i64).saturating_sub(1).max(0);
                (final_cycle, 1.0)
            } else {
                let idx = (elapsed / self.dur).floor() as i64;
                let cycle = (elapsed % self.dur) / self.dur;
                (idx, cycle.clamp(0.0, 1.0))
            }
        };

        let directed = match direction {
            CssDirection::Normal => raw_cycle,
            CssDirection::Reverse => 1.0 - raw_cycle,
            CssDirection::Alternate => {
                if cycle_idx.rem_euclid(2) == 1 {
                    1.0 - raw_cycle
                } else {
                    raw_cycle
                }
            }
            CssDirection::AlternateReverse => {
                if cycle_idx.rem_euclid(2) == 0 {
                    1.0 - raw_cycle
                } else {
                    raw_cycle
                }
            }
        };
        Some(directed.clamp(0.0, 1.0))
    }
}

fn format_smil_transform(kind: &str, value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.contains('(') {
        return trimmed.to_owned();
    }
    format!("{kind}({trimmed})")
}

// --- SMIL <animateMotion> path sampling -------------------------------------

fn sample_motion_path(path_d: &str, t: f32) -> Option<(f32, f32)> {
    let pts = flatten_svg_path(path_d);
    if pts.len() < 2 {
        return None;
    }

    let mut cumulative = Vec::with_capacity(pts.len());
    cumulative.push(0.0_f32);
    let mut total = 0.0_f32;
    for w in pts.windows(2) {
        let dx = w[1].0 - w[0].0;
        let dy = w[1].1 - w[0].1;
        total += (dx * dx + dy * dy).sqrt();
        cumulative.push(total);
    }
    if total <= 1e-5 {
        return None;
    }

    let target = t.clamp(0.0, 1.0) * total;
    let mut idx = 0;
    while idx + 1 < cumulative.len() && cumulative[idx + 1] < target {
        idx += 1;
    }
    if idx + 1 >= pts.len() {
        return pts.last().copied();
    }
    let seg_len = cumulative[idx + 1] - cumulative[idx];
    let f = if seg_len <= 1e-6 {
        0.0
    } else {
        ((target - cumulative[idx]) / seg_len).clamp(0.0, 1.0)
    };
    let (x0, y0) = pts[idx];
    let (x1, y1) = pts[idx + 1];
    Some((x0 + (x1 - x0) * f, y0 + (y1 - y0) * f))
}

fn flatten_svg_path(d: &str) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::new();
    let bytes = d.as_bytes();
    let mut pos = 0;
    let mut cmd: u8 = 0;
    let mut cur = (0.0_f32, 0.0_f32);
    let mut start = (0.0_f32, 0.0_f32);
    let mut last_cubic_ctrl: Option<(f32, f32)> = None;
    let mut last_quad_ctrl: Option<(f32, f32)> = None;

    let skip_sep = |p: &mut usize| {
        while *p < bytes.len() && matches!(bytes[*p], b' ' | b'\t' | b'\n' | b'\r' | b',') {
            *p += 1;
        }
    };

    let read_num = |p: &mut usize| -> Option<f32> {
        skip_sep(p);
        if *p >= bytes.len() {
            return None;
        }
        let s = *p;
        if matches!(bytes[*p], b'+' | b'-') {
            *p += 1;
        }
        let mut has_dot = false;
        while *p < bytes.len() {
            match bytes[*p] {
                b'0'..=b'9' => *p += 1,
                b'.' if !has_dot => {
                    has_dot = true;
                    *p += 1;
                }
                b'e' | b'E' => {
                    *p += 1;
                    if *p < bytes.len() && matches!(bytes[*p], b'+' | b'-') {
                        *p += 1;
                    }
                }
                _ => break,
            }
        }
        if *p == s {
            return None;
        }
        d[s..*p].parse::<f32>().ok()
    };

    let read_flag = |p: &mut usize| -> Option<bool> {
        skip_sep(p);
        if *p >= bytes.len() {
            return None;
        }
        match bytes[*p] {
            b'0' => {
                *p += 1;
                Some(false)
            }
            b'1' => {
                *p += 1;
                Some(true)
            }
            _ => None,
        }
    };

    while pos < bytes.len() {
        skip_sep(&mut pos);
        if pos >= bytes.len() {
            break;
        }
        let iter_start = pos;
        if bytes[pos].is_ascii_alphabetic() {
            cmd = bytes[pos];
            pos += 1;
        } else if cmd == 0 {
            // Trailing numeric or malformed data without an active command: stop safely.
            break;
        }
        match cmd {
            b'M' | b'm' => {
                let Some(x) = read_num(&mut pos) else { break };
                let Some(y) = read_num(&mut pos) else { break };
                cur = if cmd == b'm' { (cur.0 + x, cur.1 + y) } else { (x, y) };
                start = cur;
                out.push(cur);
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
                cmd = if cmd == b'm' { b'l' } else { b'L' };
            }
            b'L' | b'l' => {
                let Some(x) = read_num(&mut pos) else { break };
                let Some(y) = read_num(&mut pos) else { break };
                cur = if cmd == b'l' { (cur.0 + x, cur.1 + y) } else { (x, y) };
                out.push(cur);
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            b'H' | b'h' => {
                let Some(x) = read_num(&mut pos) else { break };
                cur.0 = if cmd == b'h' { cur.0 + x } else { x };
                out.push(cur);
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            b'V' | b'v' => {
                let Some(y) = read_num(&mut pos) else { break };
                cur.1 = if cmd == b'v' { cur.1 + y } else { y };
                out.push(cur);
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            b'C' | b'c' => {
                let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                    read_num(&mut pos),
                    read_num(&mut pos),
                    read_num(&mut pos),
                    read_num(&mut pos),
                    read_num(&mut pos),
                    read_num(&mut pos),
                ) else {
                    break;
                };
                let (p1, p2, p3) = if cmd == b'c' {
                    ((cur.0 + x1, cur.1 + y1), (cur.0 + x2, cur.1 + y2), (cur.0 + x, cur.1 + y))
                } else {
                    ((x1, y1), (x2, y2), (x, y))
                };
                push_cubic(&mut out, cur, p1, p2, p3);
                last_cubic_ctrl = Some(p2);
                last_quad_ctrl = None;
                cur = p3;
            }
            b'S' | b's' => {
                let (Some(x2), Some(y2), Some(x), Some(y)) = (
                    read_num(&mut pos),
                    read_num(&mut pos),
                    read_num(&mut pos),
                    read_num(&mut pos),
                ) else {
                    break;
                };
                let p1 = match last_cubic_ctrl {
                    Some((lx, ly)) => (2.0 * cur.0 - lx, 2.0 * cur.1 - ly),
                    None => cur,
                };
                let (p2, p3) = if cmd == b's' {
                    ((cur.0 + x2, cur.1 + y2), (cur.0 + x, cur.1 + y))
                } else {
                    ((x2, y2), (x, y))
                };
                push_cubic(&mut out, cur, p1, p2, p3);
                last_cubic_ctrl = Some(p2);
                last_quad_ctrl = None;
                cur = p3;
            }
            b'Q' | b'q' => {
                let (Some(x1), Some(y1), Some(x), Some(y)) = (
                    read_num(&mut pos),
                    read_num(&mut pos),
                    read_num(&mut pos),
                    read_num(&mut pos),
                ) else {
                    break;
                };
                let (p1, p2) = if cmd == b'q' {
                    ((cur.0 + x1, cur.1 + y1), (cur.0 + x, cur.1 + y))
                } else {
                    ((x1, y1), (x, y))
                };
                push_quad(&mut out, cur, p1, p2);
                last_quad_ctrl = Some(p1);
                last_cubic_ctrl = None;
                cur = p2;
            }
            b'T' | b't' => {
                let (Some(x), Some(y)) = (read_num(&mut pos), read_num(&mut pos)) else {
                    break;
                };
                let p1 = match last_quad_ctrl {
                    Some((lx, ly)) => (2.0 * cur.0 - lx, 2.0 * cur.1 - ly),
                    None => cur,
                };
                let p2 = if cmd == b't' {
                    (cur.0 + x, cur.1 + y)
                } else {
                    (x, y)
                };
                push_quad(&mut out, cur, p1, p2);
                last_quad_ctrl = Some(p1);
                last_cubic_ctrl = None;
                cur = p2;
            }
            b'A' | b'a' => {
                let (Some(rx), Some(ry), Some(rot), Some(large_arc), Some(sweep), Some(x), Some(y)) = (
                    read_num(&mut pos),
                    read_num(&mut pos),
                    read_num(&mut pos),
                    read_flag(&mut pos),
                    read_flag(&mut pos),
                    read_num(&mut pos),
                    read_num(&mut pos),
                ) else {
                    break;
                };
                let end = if cmd == b'a' {
                    (cur.0 + x, cur.1 + y)
                } else {
                    (x, y)
                };
                push_arc(&mut out, cur, rx, ry, rot, large_arc, sweep, end);
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
                cur = end;
            }
            b'Z' | b'z' => {
                if (cur.0 - start.0).abs() > 1e-4 || (cur.1 - start.1).abs() > 1e-4 {
                    out.push(start);
                }
                cur = start;
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
                // Require an explicit new command after subpath close.
                cmd = 0;
            }
            _ => {
                break;
            }
        }
        if pos == iter_start {
            break;
        }
    }
    out
}

fn push_cubic(out: &mut Vec<(f32, f32)>, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), p3: (f32, f32)) {
    for step in 1..=16 {
        let u = step as f32 / 16.0;
        let inv = 1.0 - u;
        let px = inv * inv * inv * p0.0
            + 3.0 * inv * inv * u * p1.0
            + 3.0 * inv * u * u * p2.0
            + u * u * u * p3.0;
        let py = inv * inv * inv * p0.1
            + 3.0 * inv * inv * u * p1.1
            + 3.0 * inv * u * u * p2.1
            + u * u * u * p3.1;
        out.push((px, py));
    }
}

fn push_quad(out: &mut Vec<(f32, f32)>, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32)) {
    for step in 1..=12 {
        let u = step as f32 / 12.0;
        let inv = 1.0 - u;
        let px = inv * inv * p0.0 + 2.0 * inv * u * p1.0 + u * u * p2.0;
        let py = inv * inv * p0.1 + 2.0 * inv * u * p1.1 + u * u * p2.1;
        out.push((px, py));
    }
}

/// Tessellates an SVG elliptical arc (W3C SVG 1.1 Appendix F.6.5) into 16 polyline segments.
fn push_arc(
    out: &mut Vec<(f32, f32)>,
    start: (f32, f32),
    rx_in: f32,
    ry_in: f32,
    x_axis_rot_deg: f32,
    large_arc: bool,
    sweep: bool,
    end: (f32, f32),
) {
    let dx = (start.0 - end.0) * 0.5;
    let dy = (start.1 - end.1) * 0.5;
    if dx.abs() < 1e-6 && dy.abs() < 1e-6 {
        return;
    }
    let mut rx = rx_in.abs();
    let mut ry = ry_in.abs();
    if rx < 1e-6 || ry < 1e-6 {
        out.push(end);
        return;
    }
    let phi = x_axis_rot_deg.to_radians();
    let (sin_phi, cos_phi) = phi.sin_cos();
    let x1p = cos_phi * dx + sin_phi * dy;
    let y1p = -sin_phi * dx + cos_phi * dy;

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
    let den = (rx2 * y1p2 + ry2 * x1p2).max(1e-12);
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let coef = sign * (num / den).sqrt();
    let cxp = coef * (rx * y1p / ry);
    let cyp = coef * (-ry * x1p / rx);

    let cx = cos_phi * cxp - sin_phi * cyp + (start.0 + end.0) * 0.5;
    let cy = sin_phi * cxp + cos_phi * cyp + (start.1 + end.1) * 0.5;

    let angle = |ux: f32, uy: f32, vx: f32, vy: f32| -> f32 {
        let dot = ux * vx + uy * vy;
        let len = ((ux * ux + uy * uy) * (vx * vx + vy * vy)).sqrt().max(1e-12);
        let cos_a = (dot / len).clamp(-1.0, 1.0);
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
        dtheta -= std::f32::consts::TAU;
    } else if sweep && dtheta < 0.0 {
        dtheta += std::f32::consts::TAU;
    }

    for step in 1..=16 {
        let theta = theta1 + dtheta * (step as f32 / 16.0);
        let (st, ct) = theta.sin_cos();
        let px = cos_phi * rx * ct - sin_phi * ry * st + cx;
        let py = sin_phi * rx * ct + cos_phi * ry * st + cy;
        out.push((px, py));
    }
}

// --- CSS @keyframes parsing & evaluation ------------------------------------

fn parse_stylesheet(doc: &Document<'_>) -> CssStyleInfo {
    let mut info = CssStyleInfo::default();
    let mut combined = String::new();
    for node in doc.descendants().filter(|n| n.is_element() && n.tag_name().name() == "style") {
        if let Some(txt) = node.text() {
            combined.push_str(txt);
            combined.push('\n');
        }
    }
    if combined.is_empty() {
        return info;
    }
    let clean = strip_css_comments(&combined);
    let mut pos = 0;
    let bytes = clean.as_bytes();
    while pos < bytes.len() {
        skip_ws(&clean, &mut pos);
        if pos >= bytes.len() {
            break;
        }
        if clean[pos..].starts_with('@') {
            let start = pos;
            let Some(brace) = clean[pos..].find('{') else {
                break;
            };
            let header = clean[start..pos + brace].trim();
            let block_start = pos + brace + 1;
            let Some(block_end) = find_matching_brace(&clean, block_start) else {
                break;
            };
            let body = &clean[block_start..block_end];
            if let Some(name) = parse_keyframes_name(header) {
                let frames = parse_keyframe_blocks(body);
                if !frames.is_empty() {
                    info.keyframes.insert(name, frames);
                }
            }
            pos = block_end + 1;
        } else {
            let start = pos;
            let Some(brace) = clean[pos..].find('{') else {
                break;
            };
            let sel_str = clean[start..pos + brace].trim();
            let block_start = pos + brace + 1;
            let Some(block_end) = find_matching_brace(&clean, block_start) else {
                break;
            };
            let body = &clean[block_start..block_end];
            for decl in body.split(';') {
                if let Some((prop, _)) = decl.split_once(':') {
                    let p = prop.trim().to_ascii_lowercase();
                    if is_css_presentation_prop(&p) {
                        info.static_css_props.insert(p);
                    }
                }
            }
            if let Some(rule) = parse_css_rule(sel_str, body) {
                info.rules.push(rule);
            }
            pos = block_end + 1;
        }
    }
    info
}

fn parse_keyframes_name(header: &str) -> Option<String> {
    let lower = header.to_ascii_lowercase();
    for prefix in ["@keyframes", "@-webkit-keyframes", "@-moz-keyframes"] {
        if lower.starts_with(prefix) {
            let rest = header[prefix.len()..].trim();
            if !rest.is_empty() {
                return Some(rest.to_owned());
            }
        }
    }
    None
}

fn parse_keyframe_blocks(body: &str) -> Vec<CssKeyframe> {
    let mut frames: Vec<CssKeyframe> = Vec::new();
    let mut pos = 0;
    while pos < body.len() {
        skip_ws(body, &mut pos);
        let Some(brace) = body[pos..].find('{') else {
            break;
        };
        let sel = body[pos..pos + brace].trim();
        let block_start = pos + brace + 1;
        let Some(block_end) = find_matching_brace(body, block_start) else {
            break;
        };
        let decls = parse_declarations(&body[block_start..block_end]);
        for part in sel.split(',') {
            let p = part.trim().to_ascii_lowercase();
            let offset = if p == "from" {
                Some(0.0)
            } else if p == "to" {
                Some(1.0)
            } else if let Some(pct) = p.strip_suffix('%') {
                pct.trim().parse::<f32>().ok().map(|v| (v / 100.0).clamp(0.0, 1.0))
            } else {
                None
            };
            if let Some(off) = offset {
                let mut props = decls.clone();
                let timing_function = props
                    .remove("animation-timing-function")
                    .or_else(|| props.remove("-webkit-animation-timing-function"))
                    .and_then(|v| parse_css_easing(&v));
                if let Some(existing) = frames.iter_mut().find(|f| (f.offset - off).abs() < 1e-4) {
                    existing.props.extend(props);
                    if timing_function.is_some() {
                        existing.timing_function = timing_function;
                    }
                } else {
                    frames.push(CssKeyframe {
                        offset: off,
                        props,
                        timing_function,
                    });
                }
            }
        }
        pos = block_end + 1;
    }
    frames.sort_by(|a, b| a.offset.total_cmp(&b.offset));
    frames
}

fn parse_css_anim_decl(decls: &HashMap<String, String>) -> CssAnimDecl {
    let mut out = CssAnimDecl::default();
    for (k, v) in decls {
        match k.as_str() {
            "animation" | "-webkit-animation" => {
                let segments = split_top_level_commas(v);
                if segments.len() == 1 && segments[0].trim().eq_ignore_ascii_case("none") {
                    out.shorthand = Some(Vec::new());
                } else {
                    let list: Vec<CssAnimBinding> = segments
                        .into_iter()
                        .filter_map(|seg| parse_animation_shorthand(seg.trim()))
                        .collect();
                    if !list.is_empty() {
                        out.shorthand = Some(list);
                    }
                }
            }
            "animation-name" | "-webkit-animation-name" => {
                let list: Vec<String> = split_top_level_commas(v)
                    .into_iter()
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect();
                if !list.is_empty() {
                    out.names = Some(list);
                }
            }
            "animation-duration" | "-webkit-animation-duration" => {
                let list: Vec<f32> = split_top_level_commas(v)
                    .into_iter()
                    .filter_map(|s| parse_duration(Some(s.trim())))
                    .collect();
                if !list.is_empty() {
                    out.durations = Some(list);
                }
            }
            "animation-delay" | "-webkit-animation-delay" => {
                let list: Vec<f32> = split_top_level_commas(v)
                    .into_iter()
                    .filter_map(|s| parse_duration(Some(s.trim())))
                    .collect();
                if !list.is_empty() {
                    out.delays = Some(list);
                }
            }
            "animation-iteration-count" | "-webkit-animation-iteration-count" => {
                let list: Vec<(bool, f32)> = split_top_level_commas(v)
                    .into_iter()
                    .filter_map(|s| {
                        let t = s.trim();
                        if t.eq_ignore_ascii_case("infinite") {
                            Some((true, f32::INFINITY))
                        } else {
                            t.parse::<f32>().ok().map(|n| (false, n.max(1.0)))
                        }
                    })
                    .collect();
                if !list.is_empty() {
                    out.iterations = Some(list);
                }
            }
            "animation-timing-function" | "-webkit-animation-timing-function" => {
                let list: Vec<CssEasing> = split_top_level_commas(v)
                    .into_iter()
                    .filter_map(|s| parse_css_easing(s.trim()))
                    .collect();
                if !list.is_empty() {
                    out.easings = Some(list);
                }
            }
            "animation-direction" | "-webkit-animation-direction" => {
                let list: Vec<CssDirection> = split_top_level_commas(v)
                    .into_iter()
                    .filter_map(|s| parse_css_direction(s.trim()))
                    .collect();
                if !list.is_empty() {
                    out.directions = Some(list);
                }
            }
            "animation-fill-mode" | "-webkit-animation-fill-mode" => {
                let list: Vec<CssFillMode> = split_top_level_commas(v)
                    .into_iter()
                    .filter_map(|s| parse_css_fill_mode(s.trim()))
                    .collect();
                if !list.is_empty() {
                    out.fill_modes = Some(list);
                }
            }
            "transform-origin" | "-webkit-transform-origin" => {
                out.transform_origin = Some(v.clone());
            }
            "transform-box" => {
                match v.trim().to_ascii_lowercase().as_str() {
                    "fill-box" | "content-box" | "stroke-box" => {
                        out.transform_box = Some(CssTransformBox::FillBox)
                    }
                    "view-box" | "border-box" => {
                        out.transform_box = Some(CssTransformBox::ViewBox)
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    out
}

fn parse_css_rule(selectors_raw: &str, body: &str) -> Option<CssRule> {
    let selectors: Vec<String> = selectors_raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    if selectors.is_empty() {
        return None;
    }
    let decls = parse_declarations(body);
    let decl = parse_css_anim_decl(&decls);
    if decl.is_empty() {
        return None;
    }
    Some(CssRule { selectors, decl })
}

fn parse_css_direction(tok: &str) -> Option<CssDirection> {
    match tok.to_ascii_lowercase().as_str() {
        "normal" => Some(CssDirection::Normal),
        "reverse" => Some(CssDirection::Reverse),
        "alternate" => Some(CssDirection::Alternate),
        "alternate-reverse" => Some(CssDirection::AlternateReverse),
        _ => None,
    }
}

fn parse_css_fill_mode(tok: &str) -> Option<CssFillMode> {
    match tok.to_ascii_lowercase().as_str() {
        "none" => Some(CssFillMode {
            forwards: false,
            backwards: false,
        }),
        "forwards" => Some(CssFillMode {
            forwards: true,
            backwards: false,
        }),
        "backwards" => Some(CssFillMode {
            forwards: false,
            backwards: true,
        }),
        "both" => Some(CssFillMode {
            forwards: true,
            backwards: true,
        }),
        _ => None,
    }
}

fn parse_animation_shorthand(shorthand: &str) -> Option<CssAnimBinding> {
    let tokens = split_css_tokens(shorthand);
    let mut name: Option<String> = None;
    let mut times: Vec<f32> = Vec::new();
    let mut indefinite = false;
    let mut repeat_count = 1.0_f32;
    let mut fill = CssFillMode::default();
    let mut easing = CssEasing::default();
    let mut direction = CssDirection::Normal;

    for tok in tokens {
        let lower = tok.to_ascii_lowercase();
        if lower == "infinite" {
            indefinite = true;
            repeat_count = f32::INFINITY;
        } else if let Some(fm) = parse_css_fill_mode(&lower) {
            if lower != "none" {
                fill = fm;
            }
        } else if let Some(d) = parse_css_direction(&lower) {
            direction = d;
        } else if matches!(lower.as_str(), "running" | "paused") {
            continue;
        } else if let Some(e) = parse_css_easing(&tok) {
            easing = e;
        } else if (lower.ends_with("ms") || lower.ends_with('s')) && parse_duration(Some(&tok)).is_some() {
            if let Some(d) = parse_duration(Some(&tok)) {
                times.push(d);
            }
        } else if let Ok(n) = tok.parse::<f32>() {
            repeat_count = n.max(1.0);
        } else if name.is_none() {
            name = Some(tok);
        }
    }

    let name = name?;
    let dur = times.first().copied().unwrap_or(1.0).max(0.05);
    let delay = times.get(1).copied().unwrap_or(0.0);
    Some(CssAnimBinding {
        name,
        dur,
        delay,
        indefinite,
        repeat_count,
        fill_forwards: fill.forwards,
        fill_backwards: fill.backwards,
        easing,
        direction,
    })
}

fn evaluate_css_animation(
    anim: &CssAnimBinding,
    frames: &[CssKeyframe],
    time: f32,
    node: Node<'_, '_>,
) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let timing = Timing {
        begins: vec![anim.delay],
        dur: anim.dur,
        indefinite: anim.indefinite,
        repeat_count: anim.repeat_count,
        fill_forwards: anim.fill_forwards,
        fill_backwards: anim.fill_backwards,
        cycle_period: None,
    };
    let Some(t) = timing.local_progress_directed(time, anim.direction) else {
        return out;
    };

    let mut prop_names: Vec<&String> = frames.iter().flat_map(|f| f.props.keys()).collect();
    prop_names.sort();
    prop_names.dedup();

    for prop in prop_names {
        let mut stops: Vec<(f32, String, Option<CssEasing>)> = frames
            .iter()
            .filter_map(|f| {
                f.props
                    .get(prop)
                    .map(|v| (f.offset, v.clone(), f.timing_function))
            })
            .collect();
        if stops.is_empty() {
            continue;
        }
        // Per CSS Animations spec, synthesize implicit 0% / 100% stops from the element's neutral value.
        if stops[0].0 > 1e-4 {
            let base = neutral_css_value(prop, &stops[0].1, node);
            stops.insert(0, (0.0, base, None));
        }
        if stops.last().is_some_and(|(off, _, _)| *off < 1.0 - 1e-4) {
            let sample = stops.last().map(|(_, v, _)| v.as_str()).unwrap_or("");
            let base = neutral_css_value(prop, sample, node);
            stops.push((1.0, base, None));
        }

        if stops.len() == 1 || t <= stops[0].0 {
            out.insert(prop.clone(), stops[0].1.clone());
            continue;
        }
        if t >= stops[stops.len() - 1].0 {
            out.insert(prop.clone(), stops[stops.len() - 1].1.clone());
            continue;
        }
        let mut seg = 0;
        while seg + 1 < stops.len() && t > stops[seg + 1].0 {
            seg += 1;
        }
        let (t0, ref v0, seg_easing) = stops[seg];
        let (t1, ref v1, _) = stops[seg + 1];
        let raw = if (t1 - t0).abs() < 1e-6 {
            1.0
        } else {
            ((t - t0) / (t1 - t0)).clamp(0.0, 1.0)
        };
        let eased = seg_easing.unwrap_or(anim.easing).evaluate(raw);
        let value = if prop == "transform" {
            interpolate_css_transform(v0, v1, eased)
        } else {
            interpolate_value(v0, v1, eased)
        };
        out.insert(prop.clone(), value);
    }
    out
}

fn neutral_css_value(prop: &str, sample_val: &str, node: Node<'_, '_>) -> String {
    if prop == "transform" {
        return identity_css_transform_like(sample_val);
    }
    if matches!(prop, "opacity" | "fill-opacity" | "stroke-opacity") {
        return node.attribute(prop).unwrap_or("1").to_owned();
    }
    node.attribute(prop).unwrap_or("0").to_owned()
}

fn identity_css_transform_like(sample: &str) -> String {
    let funcs = parse_css_transform_functions(sample);
    if funcs.is_empty() {
        return "none".to_owned();
    }
    let mut parts = Vec::with_capacity(funcs.len());
    for (name, args) in funcs {
        let unit = if name == "rotate" || name == "rotatez" || name.starts_with("skew") {
            "deg"
        } else {
            ""
        };
        let formatted: Vec<String> = (0..args.len().max(1))
            .map(|i| format!("{}{unit}", fmt_num(default_transform_arg(&name, i))))
            .collect();
        parts.push(format!("{name}({})", formatted.join(",")));
    }
    parts.join(" ")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Combinator {
    Descendant,
    Child,
}

fn parse_selector_chain(sel: &str) -> Vec<(Option<Combinator>, String)> {
    let normalized = sel.replace('>', " > ");
    let mut out: Vec<(Option<Combinator>, String)> = Vec::new();
    let mut pending_comb: Option<Combinator> = None;
    for tok in normalized.split_whitespace() {
        if tok == ">" {
            pending_comb = Some(Combinator::Child);
        } else {
            let comb = if out.is_empty() {
                None
            } else {
                Some(pending_comb.unwrap_or(Combinator::Descendant))
            };
            out.push((comb, tok.to_owned()));
            pending_comb = None;
        }
    }
    out
}

fn simple_selector_matches(part: &str, node: Node<'_, '_>) -> bool {
    let base = part.split(':').next().unwrap_or("").trim();
    if base.is_empty() || base == "*" {
        return true;
    }
    let tag = node.tag_name().name();
    let id = node.attribute("id");
    let classes: Vec<&str> = node
        .attribute("class")
        .map(|c| c.split_whitespace().collect())
        .unwrap_or_default();

    // Support compound selectors such as `path.a.b`, `.a.b`, `#id.a`, `g#id`.
    let mut rest = base;
    let mut expected_tag: Option<&str> = None;
    let mut expected_id: Option<&str> = None;
    let mut expected_classes: Vec<&str> = Vec::new();

    if !rest.starts_with('.') && !rest.starts_with('#') {
        let end = rest.find(['.', '#']).unwrap_or(rest.len());
        expected_tag = Some(&rest[..end]);
        rest = &rest[end..];
    }
    while !rest.is_empty() {
        let kind = rest.as_bytes()[0];
        let tail = &rest[1..];
        let end = tail.find(['.', '#']).unwrap_or(tail.len());
        let ident = &tail[..end];
        if kind == b'.' && !ident.is_empty() {
            expected_classes.push(ident);
        } else if kind == b'#' && !ident.is_empty() {
            expected_id = Some(ident);
        }
        rest = &tail[end..];
    }

    if let Some(t) = expected_tag {
        if t != "*" && t != tag {
            return false;
        }
    }
    if let Some(target_id) = expected_id {
        if id != Some(target_id) {
            return false;
        }
    }
    expected_classes.iter().all(|c| classes.contains(c))
}

fn rule_matches(rule: &CssRule, node: Node<'_, '_>) -> bool {
    rule.selectors.iter().any(|sel| {
        let chain = parse_selector_chain(sel);
        let Some((_, last_sel)) = chain.last() else {
            return false;
        };
        if !simple_selector_matches(last_sel, node) {
            return false;
        }
        if chain.len() == 1 {
            return true;
        }
        let mut cur = node;
        for idx in (1..chain.len()).rev() {
            let comb = chain[idx].0.unwrap_or(Combinator::Descendant);
            let target_sel = &chain[idx - 1].1;
            match comb {
                Combinator::Child => {
                    let Some(parent) = cur.parent().filter(|p| p.is_element()) else {
                        return false;
                    };
                    if !simple_selector_matches(target_sel, parent) {
                        return false;
                    }
                    cur = parent;
                }
                Combinator::Descendant => {
                    let mut p_opt = cur.parent();
                    let mut found = None;
                    while let Some(p) = p_opt {
                        p_opt = p.parent();
                        if p.is_element() && simple_selector_matches(target_sel, p) {
                            found = Some(p);
                            break;
                        }
                    }
                    let Some(matched_parent) = found else {
                        return false;
                    };
                    cur = matched_parent;
                }
            }
        }
        true
    })
}

fn css_transform_to_svg(
    css_transform: &str,
    origin: Option<&str>,
    transform_box: CssTransformBox,
    node: Node<'_, '_>,
    view_box: [f32; 4],
) -> Option<String> {
    let trimmed = css_transform.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return None;
    }
    let funcs = parse_css_transform_functions(trimmed);
    if funcs.is_empty() {
        return None;
    }

    let mut ops: Vec<String> = Vec::new();
    for (name, args) in funcs {
        match name.as_str() {
            "rotate" | "rotatez" => {
                if let Some(&deg) = args.first() {
                    ops.push(format!("rotate({})", fmt_num(deg)));
                }
            }
            "scale" | "scale3d" => {
                if args.len() == 1 {
                    ops.push(format!("scale({})", fmt_num(args[0])));
                } else if args.len() >= 2 {
                    if (args[0] - args[1]).abs() < 1e-4 {
                        ops.push(format!("scale({})", fmt_num(args[0])));
                    } else {
                        ops.push(format!("scale({} {})", fmt_num(args[0]), fmt_num(args[1])));
                    }
                }
            }
            "scalex" => {
                if let Some(&sx) = args.first() {
                    ops.push(format!("scale({} 1)", fmt_num(sx)));
                }
            }
            "scaley" => {
                if let Some(&sy) = args.first() {
                    ops.push(format!("scale(1 {})", fmt_num(sy)));
                }
            }
            "translate" | "translate3d" => {
                let x = args.first().copied().unwrap_or(0.0);
                let y = args.get(1).copied().unwrap_or(0.0);
                ops.push(format!("translate({} {})", fmt_num(x), fmt_num(y)));
            }
            "translatex" => {
                if let Some(&x) = args.first() {
                    ops.push(format!("translate({} 0)", fmt_num(x)));
                }
            }
            "translatey" => {
                if let Some(&y) = args.first() {
                    ops.push(format!("translate(0 {})", fmt_num(y)));
                }
            }
            "skewx" => {
                if let Some(&a) = args.first() {
                    ops.push(format!("skewX({})", fmt_num(a)));
                }
            }
            "skewy" => {
                if let Some(&a) = args.first() {
                    ops.push(format!("skewY({})", fmt_num(a)));
                }
            }
            _ => {}
        }
    }
    if ops.is_empty() {
        return None;
    }

    let (ox, oy) = resolve_transform_origin(origin, transform_box, node, view_box);
    let inner = ops.join(" ");
    if ox.abs() > 1e-4 || oy.abs() > 1e-4 {
        Some(format!(
            "translate({} {}) {} translate({} {})",
            fmt_num(ox),
            fmt_num(oy),
            inner,
            fmt_num(-ox),
            fmt_num(-oy),
        ))
    } else {
        Some(inner)
    }
}

/// Strips CSS `px` suffixes from SVG geometry attributes (`cx`, `cy`, `r`, `x`, `y`, `width`, `height`, etc.)
/// so SVG 1.1 parsers and `resvg` always honor the animated user-space coordinates.
fn sanitize_svg_attr_value(prop: &str, value: String) -> String {
    if matches!(
        prop,
        "x" | "y" | "cx" | "cy" | "r" | "rx" | "ry" | "width" | "height" | "x1" | "y1" | "x2" | "y2"
    ) {
        if let Some((num, unit)) = parse_num_with_unit(&value) {
            if unit.is_empty() || unit.eq_ignore_ascii_case("px") {
                return fmt_num(num);
            }
        }
    }
    value
}

fn resolve_transform_origin(
    origin: Option<&str>,
    transform_box: CssTransformBox,
    node: Node<'_, '_>,
    view_box: [f32; 4],
) -> (f32, f32) {
    let Some(raw) = origin else {
        return (0.0, 0.0);
    };
    let parts: Vec<&str> = raw.split_whitespace().collect();
    if parts.is_empty() {
        return (0.0, 0.0);
    }

    let (ref_x, ref_y, ref_w, ref_h) = match transform_box {
        CssTransformBox::ViewBox => (view_box[0], view_box[1], view_box[2], view_box[3]),
        CssTransformBox::FillBox => infer_element_box(node, view_box),
    };
    let cx = ref_x + ref_w * 0.5;
    let cy = ref_y + ref_h * 0.5;
    let parse_axis = |tok: &str, min: f32, span: f32, center: f32| -> f32 {
        match tok.to_ascii_lowercase().as_str() {
            "center" => center,
            "left" | "top" => min,
            "right" | "bottom" => min + span,
            s if s.ends_with('%') => {
                let pct = s[..s.len() - 1].parse::<f32>().unwrap_or(50.0) / 100.0;
                min + span * pct
            }
            s => match parse_f32_prefix(s) {
                Some(val) if matches!(transform_box, CssTransformBox::FillBox) => min + val,
                Some(val) => val,
                None => center,
            },
        }
    };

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

    (
        parse_axis(x_tok, ref_x, ref_w, cx),
        parse_axis(y_tok, ref_y, ref_h, cy),
    )
}

#[derive(Clone, Copy, Debug)]
struct BBox {
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
}

impl BBox {
    fn empty() -> Self {
        Self {
            min_x: f32::INFINITY,
            min_y: f32::INFINITY,
            max_x: f32::NEG_INFINITY,
            max_y: f32::NEG_INFINITY,
        }
    }

    fn is_valid(self) -> bool {
        self.min_x.is_finite()
            && self.min_y.is_finite()
            && self.max_x.is_finite()
            && self.max_y.is_finite()
            && self.max_x >= self.min_x
            && self.max_y >= self.min_y
    }

    fn include_point(&mut self, x: f32, y: f32) {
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

    fn merge(&mut self, other: BBox) {
        if !other.is_valid() {
            return;
        }
        self.min_x = self.min_x.min(other.min_x);
        self.min_y = self.min_y.min(other.min_y);
        self.max_x = self.max_x.max(other.max_x);
        self.max_y = self.max_y.max(other.max_y);
    }

    fn expand(self, margin: f32) -> Self {
        if !self.is_valid() || margin <= 0.0 {
            return self;
        }
        Self {
            min_x: self.min_x - margin,
            min_y: self.min_y - margin,
            max_x: self.max_x + margin,
            max_y: self.max_y + margin,
        }
    }

    fn intersect(self, other: BBox) -> Option<Self> {
        if !self.is_valid() || !other.is_valid() {
            return None;
        }
        let res = Self {
            min_x: self.min_x.max(other.min_x),
            min_y: self.min_y.max(other.min_y),
            max_x: self.max_x.min(other.max_x),
            max_y: self.max_y.min(other.max_y),
        };
        res.is_valid().then_some(res)
    }

    fn transform(self, m: [f32; 6]) -> Self {
        if !self.is_valid() {
            return self;
        }
        let mut out = Self::empty();
        for x in [self.min_x, self.max_x] {
            for y in [self.min_y, self.max_y] {
                out.include_point(m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
            }
        }
        out
    }
}

fn mat_mul(m1: [f32; 6], m2: [f32; 6]) -> [f32; 6] {
    [
        m1[0] * m2[0] + m1[2] * m2[1],
        m1[1] * m2[0] + m1[3] * m2[1],
        m1[0] * m2[2] + m1[2] * m2[3],
        m1[1] * m2[2] + m1[3] * m2[3],
        m1[0] * m2[4] + m1[2] * m2[5] + m1[4],
        m1[1] * m2[4] + m1[3] * m2[5] + m1[5],
    ]
}

fn mat_max_scale(m: [f32; 6]) -> f32 {
    let sx = m[0].hypot(m[1]);
    let sy = m[2].hypot(m[3]);
    sx.max(sy)
}

#[inline]
fn mat_point(m: [f32; 6], x: f32, y: f32) -> (f32, f32) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

#[inline]
fn mat_vec(m: [f32; 6], x: f32, y: f32) -> (f32, f32) {
    (m[0] * x + m[2] * y, m[1] * x + m[3] * y)
}

fn parse_svg_transform_matrix(raw: &str) -> [f32; 6] {
    let mut mat = [1.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0];
    let mut rest = raw;
    while let Some(open) = rest.find('(') {
        let name = rest[..open].trim().trim_start_matches(',');
        let after = &rest[open + 1..];
        let Some(close) = after.find(')') else {
            break;
        };
        let args = parse_number_list(&after[..close]);
        let fn_name = name
            .split(|c: char| c.is_whitespace() || c == ',')
            .next_back()
            .unwrap_or("")
            .to_ascii_lowercase();
        let next = match fn_name.as_str() {
            "translate" if !args.is_empty() => {
                Some([1.0, 0.0, 0.0, 1.0, args[0], args.get(1).copied().unwrap_or(0.0)])
            }
            "scale" if !args.is_empty() => Some([
                args[0],
                0.0,
                0.0,
                args.get(1).copied().unwrap_or(args[0]),
                0.0,
                0.0,
            ]),
            "rotate" if !args.is_empty() => {
                let rad = args[0].to_radians();
                let (s, c) = rad.sin_cos();
                if args.len() >= 3 {
                    let (cx, cy) = (args[1], args[2]);
                    Some(mat_mul(
                        [1.0, 0.0, 0.0, 1.0, cx, cy],
                        mat_mul([c, s, -s, c, 0.0, 0.0], [1.0, 0.0, 0.0, 1.0, -cx, -cy]),
                    ))
                } else {
                    Some([c, s, -s, c, 0.0, 0.0])
                }
            }
            "skewx" if !args.is_empty() => Some([1.0, 0.0, args[0].to_radians().tan(), 1.0, 0.0, 0.0]),
            "skewy" if !args.is_empty() => Some([1.0, args[0].to_radians().tan(), 0.0, 1.0, 0.0, 0.0]),
            "matrix" if args.len() >= 6 => {
                Some([args[0], args[1], args[2], args[3], args[4], args[5]])
            }
            _ => None,
        };
        if let Some(m) = next {
            mat = mat_mul(mat, m);
        }
        rest = &after[close + 1..];
    }
    mat
}

fn include_cubic_1d(p0: f32, p1: f32, p2: f32, p3: f32, mut record: impl FnMut(f32)) {
    record(p0);
    record(p3);
    let a = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
    let b = 2.0 * (p0 - 2.0 * p1 + p2);
    let c = p1 - p0;
    let mut eval = |t: f32| {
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
    if a.abs() < 1e-6 {
        if b.abs() > 1e-6 {
            eval(-c / b);
        }
    } else {
        let disc = b * b - 4.0 * a * c;
        if disc >= 0.0 {
            let s = disc.sqrt();
            eval((-b + s) / (2.0 * a));
            eval((-b - s) / (2.0 * a));
        }
    }
}

fn include_quad_1d(p0: f32, p1: f32, p2: f32, mut record: impl FnMut(f32)) {
    record(p0);
    record(p2);
    let denom = p0 - 2.0 * p1 + p2;
    if denom.abs() > 1e-6 {
        let t = (p0 - p1) / denom;
        if t > 0.0 && t < 1.0 {
            let mt = 1.0 - t;
            record(mt * mt * p0 + 2.0 * mt * t * p1 + t * t * p2);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn include_arc_bbox(
    b: &mut BBox,
    mat: [f32; 6],
    x1: f32,
    y1: f32,
    rx_in: f32,
    ry_in: f32,
    phi_deg: f32,
    large_arc: bool,
    sweep: bool,
    x2: f32,
    y2: f32,
) {
    let (wx1, wy1) = mat_point(mat, x1, y1);
    let (wx2, wy2) = mat_point(mat, x2, y2);
    b.include_point(wx1, wy1);
    b.include_point(wx2, wy2);
    let mut rx = rx_in.abs();
    let mut ry = ry_in.abs();
    if rx < 1e-6 || ry < 1e-6 || ((x1 - x2).abs() < 1e-6 && (y1 - y2).abs() < 1e-6) {
        return;
    }
    let phi = phi_deg.to_radians();
    let (sin_phi, cos_phi) = phi.sin_cos();
    let dx2 = (x1 - x2) * 0.5;
    let dy2 = (y1 - y2) * 0.5;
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
    if den < 1e-9 {
        return;
    }
    let coef = if large_arc == sweep { -1.0 } else { 1.0 } * (num / den).sqrt();
    let cxp = coef * (rx * y1p / ry);
    let cyp = coef * (-(ry * x1p / rx));
    let cx = cos_phi * cxp - sin_phi * cyp + (x1 + x2) * 0.5;
    let cy = sin_phi * cxp + cos_phi * cyp + (y1 + y2) * 0.5;

    let angle_between = |ux: f32, uy: f32, vx: f32, vy: f32| -> f32 {
        let len = ux.hypot(uy) * vx.hypot(vy);
        if len < 1e-9 {
            return 0.0;
        }
        let cos_a = ((ux * vx + uy * vy) / len).clamp(-1.0, 1.0);
        let sign = if ux * vy - uy * vx < 0.0 { -1.0 } else { 1.0 };
        sign * cos_a.acos()
    };
    let theta1 = angle_between(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry);
    let mut dtheta = angle_between(
        (x1p - cxp) / rx,
        (y1p - cyp) / ry,
        (-x1p - cxp) / rx,
        (-y1p - cyp) / ry,
    );
    if !sweep && dtheta > 0.0 {
        dtheta -= std::f32::consts::TAU;
    }
    if sweep && dtheta < 0.0 {
        dtheta += std::f32::consts::TAU;
    }
    let t_min = theta1.min(theta1 + dtheta);
    let t_max = theta1.max(theta1 + dtheta);
    // Transformed arc: P(t) = c' + u*cos(t) + v*sin(t)
    let (wcx, wcy) = mat_point(mat, cx, cy);
    let (ux, uy) = mat_vec(mat, cos_phi * rx, sin_phi * rx);
    let (vx, vy) = mat_vec(mat, -sin_phi * ry, cos_phi * ry);
    let candidates = [vx.atan2(ux), vy.atan2(uy)];
    for base in candidates {
        for k in -4..=4 {
            let t = base + (k as f32) * std::f32::consts::PI;
            if t >= t_min && t <= t_max {
                let (st, ct) = t.sin_cos();
                b.include_point(wcx + ux * ct + vx * st, wcy + uy * ct + vy * st);
            }
        }
    }
}

fn path_bbox(d: &str, mat: [f32; 6]) -> Option<BBox> {
    let tokens = tokenize_path_d(d);
    if tokens.is_empty() {
        return None;
    }
    let mut b = BBox::empty();
    let mut i = 0;
    let mut cmd = '\0';
    let mut cx = 0.0_f32;
    let mut cy = 0.0_f32;
    let mut sx = 0.0_f32;
    let mut sy = 0.0_f32;
    let mut last_cpx = 0.0_f32;
    let mut last_cpy = 0.0_f32;
    let mut last_cmd = '\0';

    let next_num = |idx: &mut usize| -> Option<f32> {
        match tokens.get(*idx) {
            Some(PathTok::Num(v)) => {
                *idx += 1;
                Some(*v)
            }
            _ => None,
        }
    };

    while i < tokens.len() {
        if let PathTok::Cmd(c) = tokens[i] {
            cmd = c;
            i += 1;
        } else if cmd == '\0' {
            break;
        }
        let rel = cmd.is_ascii_lowercase();
        let u = cmd.to_ascii_uppercase();
        if u == 'Z' {
            cx = sx;
            cy = sy;
            last_cmd = cmd;
            cmd = '\0';
            continue;
        }
        match u {
            'M' => {
                let (Some(x), Some(y)) = (next_num(&mut i), next_num(&mut i)) else {
                    break;
                };
                cx = if rel { cx + x } else { x };
                cy = if rel { cy + y } else { y };
                sx = cx;
                sy = cy;
                let (wx, wy) = mat_point(mat, cx, cy);
                b.include_point(wx, wy);
                last_cmd = cmd;
                cmd = if rel { 'l' } else { 'L' };
            }
            'L' => {
                let (Some(x), Some(y)) = (next_num(&mut i), next_num(&mut i)) else {
                    break;
                };
                let nx = if rel { cx + x } else { x };
                let ny = if rel { cy + y } else { y };
                let (wx0, wy0) = mat_point(mat, cx, cy);
                let (wx1, wy1) = mat_point(mat, nx, ny);
                b.include_point(wx0, wy0);
                b.include_point(wx1, wy1);
                cx = nx;
                cy = ny;
                last_cmd = cmd;
            }
            'H' => {
                let Some(x) = next_num(&mut i) else { break };
                let nx = if rel { cx + x } else { x };
                let (wx0, wy0) = mat_point(mat, cx, cy);
                let (wx1, wy1) = mat_point(mat, nx, cy);
                b.include_point(wx0, wy0);
                b.include_point(wx1, wy1);
                cx = nx;
                last_cmd = cmd;
            }
            'V' => {
                let Some(y) = next_num(&mut i) else { break };
                let ny = if rel { cy + y } else { y };
                let (wx0, wy0) = mat_point(mat, cx, cy);
                let (wx1, wy1) = mat_point(mat, cx, ny);
                b.include_point(wx0, wy0);
                b.include_point(wx1, wy1);
                cy = ny;
                last_cmd = cmd;
            }
            'C' => {
                let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                ) else {
                    break;
                };
                let (ax1, ay1) = if rel { (cx + x1, cy + y1) } else { (x1, y1) };
                let (ax2, ay2) = if rel { (cx + x2, cy + y2) } else { (x2, y2) };
                let (ax, ay) = if rel { (cx + x, cy + y) } else { (x, y) };
                let (wx0, wy0) = mat_point(mat, cx, cy);
                let (wx1, wy1) = mat_point(mat, ax1, ay1);
                let (wx2, wy2) = mat_point(mat, ax2, ay2);
                let (wx3, wy3) = mat_point(mat, ax, ay);
                include_cubic_1d(wx0, wx1, wx2, wx3, |vx| b.include_point(vx, wy0));
                include_cubic_1d(wy0, wy1, wy2, wy3, |vy| b.include_point(wx0, vy));
                b.include_point(wx3, wy3);
                last_cpx = ax2;
                last_cpy = ay2;
                cx = ax;
                cy = ay;
                last_cmd = cmd;
            }
            'S' => {
                let (Some(x2), Some(y2), Some(x), Some(y)) = (
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                ) else {
                    break;
                };
                let (ax1, ay1) = if matches!(last_cmd, 'C' | 'c' | 'S' | 's') {
                    (2.0 * cx - last_cpx, 2.0 * cy - last_cpy)
                } else {
                    (cx, cy)
                };
                let (ax2, ay2) = if rel { (cx + x2, cy + y2) } else { (x2, y2) };
                let (ax, ay) = if rel { (cx + x, cy + y) } else { (x, y) };
                let (wx0, wy0) = mat_point(mat, cx, cy);
                let (wx1, wy1) = mat_point(mat, ax1, ay1);
                let (wx2, wy2) = mat_point(mat, ax2, ay2);
                let (wx3, wy3) = mat_point(mat, ax, ay);
                include_cubic_1d(wx0, wx1, wx2, wx3, |vx| b.include_point(vx, wy0));
                include_cubic_1d(wy0, wy1, wy2, wy3, |vy| b.include_point(wx0, vy));
                b.include_point(wx3, wy3);
                last_cpx = ax2;
                last_cpy = ay2;
                cx = ax;
                cy = ay;
                last_cmd = cmd;
            }
            'Q' => {
                let (Some(x1), Some(y1), Some(x), Some(y)) = (
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                ) else {
                    break;
                };
                let (ax1, ay1) = if rel { (cx + x1, cy + y1) } else { (x1, y1) };
                let (ax, ay) = if rel { (cx + x, cy + y) } else { (x, y) };
                let (wx0, wy0) = mat_point(mat, cx, cy);
                let (wx1, wy1) = mat_point(mat, ax1, ay1);
                let (wx2, wy2) = mat_point(mat, ax, ay);
                include_quad_1d(wx0, wx1, wx2, |vx| b.include_point(vx, wy0));
                include_quad_1d(wy0, wy1, wy2, |vy| b.include_point(wx0, vy));
                b.include_point(wx2, wy2);
                last_cpx = ax1;
                last_cpy = ay1;
                cx = ax;
                cy = ay;
                last_cmd = cmd;
            }
            'T' => {
                let (Some(x), Some(y)) = (next_num(&mut i), next_num(&mut i)) else {
                    break;
                };
                let (ax1, ay1) = if matches!(last_cmd, 'Q' | 'q' | 'T' | 't') {
                    (2.0 * cx - last_cpx, 2.0 * cy - last_cpy)
                } else {
                    (cx, cy)
                };
                let (ax, ay) = if rel { (cx + x, cy + y) } else { (x, y) };
                let (wx0, wy0) = mat_point(mat, cx, cy);
                let (wx1, wy1) = mat_point(mat, ax1, ay1);
                let (wx2, wy2) = mat_point(mat, ax, ay);
                include_quad_1d(wx0, wx1, wx2, |vx| b.include_point(vx, wy0));
                include_quad_1d(wy0, wy1, wy2, |vy| b.include_point(wx0, vy));
                b.include_point(wx2, wy2);
                last_cpx = ax1;
                last_cpy = ay1;
                cx = ax;
                cy = ay;
                last_cmd = cmd;
            }
            'A' => {
                let (Some(rx), Some(ry), Some(rot), Some(large), Some(sweep), Some(x), Some(y)) = (
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                    next_num(&mut i),
                ) else {
                    break;
                };
                let (ax, ay) = if rel { (cx + x, cy + y) } else { (x, y) };
                include_arc_bbox(
                    &mut b,
                    mat,
                    cx,
                    cy,
                    rx,
                    ry,
                    rot,
                    large >= 0.5,
                    sweep >= 0.5,
                    ax,
                    ay,
                );
                cx = ax;
                cy = ay;
                last_cmd = cmd;
            }
            _ => break,
        }
    }
    b.is_valid().then_some(b)
}

fn parse_geom_len(raw: &str, ref_span: f32) -> Option<f32> {
    let s = raw.trim();
    if let Some(pct) = s.strip_suffix('%') {
        let v = pct.trim().parse::<f32>().ok()?;
        return (v.is_finite() && ref_span.is_finite()).then_some(ref_span * (v / 100.0));
    }
    parse_f32_prefix(s)
}

fn shape_world_bbox(node: Node<'_, '_>, mat: [f32; 6], view_box: [f32; 4]) -> Option<BBox> {
    let vw = view_box[2];
    let vh = view_box[3];
    let vdiag = vw.hypot(vh) / std::f32::consts::SQRT_2;
    match node.tag_name().name() {
        "path" => node.attribute("d").and_then(|d| path_bbox(d, mat)),
        "circle" => {
            let cx = node
                .attribute("cx")
                .and_then(|s| parse_geom_len(s, vw))
                .unwrap_or(0.0);
            let cy = node
                .attribute("cy")
                .and_then(|s| parse_geom_len(s, vh))
                .unwrap_or(0.0);
            let r = node
                .attribute("r")
                .and_then(|s| parse_geom_len(s, vdiag))
                .unwrap_or(0.0)
                .abs();
            let (tx, ty) = mat_point(mat, cx, cy);
            let hx = (mat[0] * r).hypot(mat[2] * r);
            let hy = (mat[1] * r).hypot(mat[3] * r);
            Some(BBox {
                min_x: tx - hx,
                min_y: ty - hy,
                max_x: tx + hx,
                max_y: ty + hy,
            })
        }
        "ellipse" => {
            let cx = node
                .attribute("cx")
                .and_then(|s| parse_geom_len(s, vw))
                .unwrap_or(0.0);
            let cy = node
                .attribute("cy")
                .and_then(|s| parse_geom_len(s, vh))
                .unwrap_or(0.0);
            let rx = node
                .attribute("rx")
                .and_then(|s| parse_geom_len(s, vw))
                .unwrap_or(0.0)
                .abs();
            let ry = node
                .attribute("ry")
                .and_then(|s| parse_geom_len(s, vh))
                .unwrap_or(0.0)
                .abs();
            let (tx, ty) = mat_point(mat, cx, cy);
            let hx = (mat[0] * rx).hypot(mat[2] * ry);
            let hy = (mat[1] * rx).hypot(mat[3] * ry);
            Some(BBox {
                min_x: tx - hx,
                min_y: ty - hy,
                max_x: tx + hx,
                max_y: ty + hy,
            })
        }
        "rect" => {
            let x = node
                .attribute("x")
                .and_then(|s| parse_geom_len(s, vw))
                .unwrap_or(0.0);
            let y = node
                .attribute("y")
                .and_then(|s| parse_geom_len(s, vh))
                .unwrap_or(0.0);
            let w = node
                .attribute("width")
                .and_then(|s| parse_geom_len(s, vw))
                .unwrap_or(0.0)
                .abs();
            let h = node
                .attribute("height")
                .and_then(|s| parse_geom_len(s, vh))
                .unwrap_or(0.0)
                .abs();
            let mut b = BBox::empty();
            for px in [x, x + w] {
                for py in [y, y + h] {
                    let (wx, wy) = mat_point(mat, px, py);
                    b.include_point(wx, wy);
                }
            }
            b.is_valid().then_some(b)
        }
        "line" => {
            let x1 = node
                .attribute("x1")
                .and_then(|s| parse_geom_len(s, vw))
                .unwrap_or(0.0);
            let y1 = node
                .attribute("y1")
                .and_then(|s| parse_geom_len(s, vh))
                .unwrap_or(0.0);
            let x2 = node
                .attribute("x2")
                .and_then(|s| parse_geom_len(s, vw))
                .unwrap_or(0.0);
            let y2 = node
                .attribute("y2")
                .and_then(|s| parse_geom_len(s, vh))
                .unwrap_or(0.0);
            let (wx1, wy1) = mat_point(mat, x1, y1);
            let (wx2, wy2) = mat_point(mat, x2, y2);
            let mut b = BBox::empty();
            b.include_point(wx1, wy1);
            b.include_point(wx2, wy2);
            b.is_valid().then_some(b)
        }
        "polyline" | "polygon" => {
            let pts = node.attribute("points").map(parse_number_list).unwrap_or_default();
            let mut b = BBox::empty();
            for pair in pts.chunks_exact(2) {
                let (wx, wy) = mat_point(mat, pair[0], pair[1]);
                b.include_point(wx, wy);
            }
            b.is_valid().then_some(b)
        }
        _ => None,
    }
}

fn node_local_bbox(node: Node<'_, '_>, apply_own_transform: bool, view_box: [f32; 4]) -> Option<BBox> {
    let tag = node.tag_name().name();
    if matches!(
        tag,
        "defs" | "clipPath" | "mask" | "title" | "desc" | "style" | "pattern" | "filter"
    ) || ANIMATION_TAGS.contains(&tag)
    {
        return None;
    }
    let own_mat = if apply_own_transform {
        node.attribute("transform")
            .map(parse_svg_transform_matrix)
            .unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0])
    } else {
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
    };
    if let Some(b) = shape_world_bbox(node, own_mat, view_box) {
        return Some(b);
    }
    let mut union = BBox::empty();
    for child in node.children().filter(|c| c.is_element()) {
        if let Some(cb) = node_local_bbox(child, true, view_box) {
            union.merge(if apply_own_transform && node.attribute("transform").is_some() {
                cb.transform(own_mat)
            } else {
                cb
            });
        }
    }
    union.is_valid().then_some(union)
}

fn infer_element_box(node: Node<'_, '_>, view_box: [f32; 4]) -> (f32, f32, f32, f32) {
    if let Some(b) = node_local_bbox(node, false, view_box) {
        return (b.min_x, b.min_y, b.max_x - b.min_x, b.max_y - b.min_y);
    }
    (view_box[0], view_box[1], view_box[2], view_box[3])
}

#[derive(Clone, Copy)]
struct VisualInherit {
    mat: [f32; 6],
    opacity: f32,
    has_stroke: bool,
    stroke_width: f32,
    clip: Option<BBox>,
}

#[derive(Clone, Copy)]
struct ClipDef {
    bbox: BBox,
    object_bounding_box: bool,
}

fn collect_clip_paths(doc: &Document<'_>, view_box: [f32; 4]) -> HashMap<String, ClipDef> {
    let mut out = HashMap::new();
    for node in doc.descendants().filter(|n| n.is_element()) {
        if node.tag_name().name() != "clipPath" {
            continue;
        }
        let Some(id) = node.attribute("id") else {
            continue;
        };
        let object_bounding_box = node
            .attribute("clipPathUnits")
            .is_some_and(|v| v.trim() == "objectBoundingBox");
        let clip_vb = if object_bounding_box {
            [0.0, 0.0, 1.0, 1.0]
        } else {
            view_box
        };
        let mut union = BBox::empty();
        for child in node.children().filter(|c| c.is_element()) {
            if let Some(cb) = node_local_bbox(child, true, clip_vb) {
                union.merge(cb);
            }
        }
        if union.is_valid() {
            out.insert(
                id.to_owned(),
                ClipDef {
                    bbox: union,
                    object_bounding_box,
                },
            );
        }
    }
    out
}

fn has_percent_geometry(doc: &Document<'_>) -> bool {
    const GEOM_ATTRS: &[&str] = &[
        "x", "y", "cx", "cy", "r", "rx", "ry", "width", "height", "x1", "y1", "x2", "y2",
    ];
    for node in doc.descendants().filter(|n| n.is_element()) {
        let tag = node.tag_name().name();
        if !matches!(tag, "rect" | "circle" | "ellipse" | "line") {
            continue;
        }
        if node
            .ancestors()
            .any(|a| a.is_element() && matches!(a.tag_name().name(), "defs" | "clipPath" | "mask" | "pattern"))
        {
            continue;
        }
        for attr in GEOM_ATTRS {
            if node
                .attribute(*attr)
                .is_some_and(|v| v.trim().ends_with('%'))
            {
                return true;
            }
        }
    }
    false
}

fn parse_url_ref_id(val: &str) -> Option<&str> {
    let s = val.trim();
    let rest = s.strip_prefix("url(")?.strip_suffix(')')?.trim();
    let rest = rest.trim_matches(|c| c == '"' || c == '\'');
    rest.strip_prefix('#')
}

fn measure_node_visual_bounds(
    node: Node<'_, '_>,
    inh: VisualInherit,
    clips: &HashMap<String, ClipDef>,
    view_box: [f32; 4],
    out: &mut BBox,
) {
    let tag = node.tag_name().name();
    if matches!(
        tag,
        "defs" | "clipPath" | "mask" | "title" | "desc" | "style" | "pattern" | "filter"
    ) || ANIMATION_TAGS.contains(&tag)
    {
        return;
    }
    if node.attribute("display").is_some_and(|v| v.trim().eq_ignore_ascii_case("none"))
        || node
            .attribute("visibility")
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("hidden"))
    {
        return;
    }

    let op = node
        .attribute("opacity")
        .and_then(parse_f32_prefix)
        .unwrap_or(1.0)
        .clamp(0.0, 1.0);
    let opacity = inh.opacity * op;
    if opacity <= 0.01 {
        return;
    }

    let mat = match node.attribute("transform") {
        Some(tf) => mat_mul(inh.mat, parse_svg_transform_matrix(tf)),
        None => inh.mat,
    };

    let has_stroke = match node.attribute("stroke").map(str::trim) {
        Some(s) if s.eq_ignore_ascii_case("none") => false,
        Some(_) => true,
        None => inh.has_stroke,
    };
    let stroke_width = node
        .attribute("stroke-width")
        .and_then(parse_f32_prefix)
        .unwrap_or(inh.stroke_width)
        .max(0.0);

    let mut clip = inh.clip;
    if let Some(cp) = node.attribute("clip-path").and_then(parse_url_ref_id) {
        if let Some(&cdef) = clips.get(cp) {
            let resolved_local = if cdef.object_bounding_box {
                node_local_bbox(node, false, view_box).map(|eb| {
                    let ew = eb.max_x - eb.min_x;
                    let eh = eb.max_y - eb.min_y;
                    BBox {
                        min_x: eb.min_x + cdef.bbox.min_x * ew,
                        min_y: eb.min_y + cdef.bbox.min_y * eh,
                        max_x: eb.min_x + cdef.bbox.max_x * ew,
                        max_y: eb.min_y + cdef.bbox.max_y * eh,
                    }
                })
            } else {
                Some(cdef.bbox)
            };
            if let Some(cb) = resolved_local {
                let world_cb = cb.transform(mat);
                clip = match clip {
                    Some(existing) => existing.intersect(world_cb),
                    None => Some(world_cb),
                };
                if clip.is_none() {
                    return;
                }
            }
        }
    }

    if let Some(mut world) = shape_world_bbox(node, mat, view_box) {
        if has_stroke && stroke_width > 0.0 {
            let pad = stroke_width * 0.55 * mat_max_scale(mat);
            world = world.expand(pad);
        }
        if let Some(cb) = clip {
            if let Some(clipped) = world.intersect(cb) {
                out.merge(clipped);
            }
        } else {
            out.merge(world);
        }
        return;
    }

    let next_inh = VisualInherit {
        mat,
        opacity,
        has_stroke,
        stroke_width,
        clip,
    };
    for child in node.children().filter(|c| c.is_element()) {
        measure_node_visual_bounds(child, next_inh, clips, view_box, out);
    }
}

fn compute_frames_bleed(frames: &[String], view_box: [f32; 4]) -> f32 {
    let [vx, vy, vw, vh] = view_box;
    if vw <= 0.0 || vh <= 0.0 {
        return 0.0;
    }
    let mut union = BBox::empty();
    for frame in frames {
        let Ok(doc) = Document::parse(frame) else {
            continue;
        };
        if has_percent_geometry(&doc) {
            return 0.0;
        }
        let clips = collect_clip_paths(&doc, view_box);
        let root = doc.root_element();
        let inh = VisualInherit {
            mat: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            opacity: 1.0,
            has_stroke: false,
            stroke_width: 1.0,
            clip: None,
        };
        measure_node_visual_bounds(root, inh, &clips, view_box, &mut union);
    }
    if !union.is_valid() {
        return 0.0;
    }
    let over_l = (vx - union.min_x).max(0.0);
    let over_r = (union.max_x - (vx + vw)).max(0.0);
    let over_t = (vy - union.min_y).max(0.0);
    let over_b = (union.max_y - (vy + vh)).max(0.0);
    let max_ratio = (over_l.max(over_r) / vw).max(over_t.max(over_b) / vh);
    if max_ratio <= 0.005 {
        return 0.0;
    }
    let bleed = (max_ratio + 0.02).min(0.55);
    (bleed * 1000.0).ceil() / 1000.0
}

fn expand_svg_view_box(markup: &str, view_box: [f32; 4], bleed: f32) -> String {
    if bleed <= 0.0 {
        return markup.to_owned();
    }
    let Some((open_start, open_end)) = find_svg_open_tag_span(markup) else {
        return markup.to_owned();
    };
    let [vx, vy, vw, vh] = view_box;
    let new_vb = format!(
        "{} {} {} {}",
        fmt_num(vx - bleed * vw),
        fmt_num(vy - bleed * vh),
        fmt_num(vw * (1.0 + 2.0 * bleed)),
        fmt_num(vh * (1.0 + 2.0 * bleed)),
    );
    let tag = &markup[open_start..open_end];
    let scale = 1.0 + 2.0 * bleed;
    let updated = replace_or_insert_attr(tag, "viewBox", &new_vb);
    let updated = scale_px_attr_in_tag(&updated, "width", scale);
    let updated = scale_px_attr_in_tag(&updated, "height", scale);
    let mut out = String::with_capacity(markup.len() + 48);
    out.push_str(&markup[..open_start]);
    out.push_str(&updated);
    out.push_str(&markup[open_end..]);
    out
}

fn find_svg_open_tag_span(markup: &str) -> Option<(usize, usize)> {
    let bytes = markup.as_bytes();
    let mut i = 0;
    while i + 4 <= bytes.len() {
        if bytes[i] == b'<'
            && bytes[i + 1].eq_ignore_ascii_case(&b's')
            && bytes[i + 2].eq_ignore_ascii_case(&b'v')
            && bytes[i + 3].eq_ignore_ascii_case(&b'g')
            && (i + 4 == bytes.len()
                || matches!(bytes[i + 4], b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'/'))
        {
            let mut j = i + 4;
            let mut quote: u8 = 0;
            while j < bytes.len() {
                let b = bytes[j];
                if quote != 0 {
                    if b == quote {
                        quote = 0;
                    }
                } else if b == b'"' || b == b'\'' {
                    quote = b;
                } else if b == b'>' {
                    return Some((i, j + 1));
                }
                j += 1;
            }
            return None;
        }
        i += 1;
    }
    None
}

fn find_attr_value_span(tag: &str, attr_name: &str) -> Option<(usize, usize)> {
    let bytes = tag.as_bytes();
    let name_bytes = attr_name.as_bytes();
    let mut i = 4; // skip "<svg"
    while i < bytes.len() {
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\n' | b'\r') {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b'>' || bytes[i] == b'/' {
            break;
        }
        let name_start = i;
        while i < bytes.len()
            && !matches!(bytes[i], b'=' | b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'/')
        {
            i += 1;
        }
        let name_end = i;
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\n' | b'\r') {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\n' | b'\r') {
            i += 1;
        }
        if i >= bytes.len() || !matches!(bytes[i], b'"' | b'\'') {
            break;
        }
        let quote = bytes[i];
        i += 1;
        let val_start = i;
        while i < bytes.len() && bytes[i] != quote {
            i += 1;
        }
        let val_end = i;
        if i < bytes.len() {
            i += 1;
        }
        if &bytes[name_start..name_end] == name_bytes {
            return Some((val_start, val_end));
        }
    }
    None
}

fn replace_or_insert_attr(tag: &str, attr_name: &str, new_val: &str) -> String {
    if let Some((start, end)) = find_attr_value_span(tag, attr_name) {
        let mut out = String::with_capacity(tag.len() + new_val.len());
        out.push_str(&tag[..start]);
        out.push_str(new_val);
        out.push_str(&tag[end..]);
        return out;
    }
    let insert_at = if tag.ends_with("/>") {
        tag.len() - 2
    } else {
        tag.len() - 1
    };
    let mut out = String::with_capacity(tag.len() + attr_name.len() + new_val.len() + 4);
    out.push_str(&tag[..insert_at]);
    out.push(' ');
    out.push_str(attr_name);
    out.push_str("=\"");
    out.push_str(new_val);
    out.push('"');
    out.push_str(&tag[insert_at..]);
    out
}

fn scale_px_attr_in_tag(tag: &str, attr_name: &str, scale: f32) -> String {
    let Some((start, end)) = find_attr_value_span(tag, attr_name) else {
        return tag.to_owned();
    };
    let raw = &tag[start..end];
    let Some(val) = parse_px_attr(raw) else {
        return tag.to_owned();
    };
    let suffix = if raw.trim().to_ascii_lowercase().ends_with("px") {
        "px"
    } else {
        ""
    };
    let replacement = format!("{}{}", fmt_num(val * scale), suffix);
    let mut out = String::with_capacity(tag.len() + 8);
    out.push_str(&tag[..start]);
    out.push_str(&replacement);
    out.push_str(&tag[end..]);
    out
}

// --- Value, path & transform interpolation ----------------------------------

fn interpolate_value(a: &str, b: &str, t: f32) -> String {
    let a = a.trim();
    let b = b.trim();
    if a == b || t <= 0.0 {
        return a.to_owned();
    }
    if t >= 1.0 {
        return b.to_owned();
    }

    // Pure numeric list (covers scalar floats, coordinates, stroke-dasharray, rotate/translate values).
    if let (Some(na), Some(nb)) = (parse_pure_numbers(a), parse_pure_numbers(b)) {
        if na.len() == nb.len() && !na.is_empty() {
            let mut out = String::new();
            for (i, (va, vb)) in na.iter().zip(nb.iter()).enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                let _ = write!(out, "{}", fmt_num(va + (vb - va) * t));
            }
            return out;
        }
    }

    // Single numeric value with optional unit (e.g. `12px`, `180deg`, or `0` paired with `11px`).
    if let (Some((va, ua)), Some((vb, ub))) = (parse_num_opt_unit(a), parse_num_opt_unit(b)) {
        if ua.eq_ignore_ascii_case(ub) {
            return format!("{}{}", fmt_num(va + (vb - va) * t), ua);
        }
        let compat_px = (ua.is_empty() && ub.eq_ignore_ascii_case("px"))
            || (ua.eq_ignore_ascii_case("px") && ub.is_empty());
        if compat_px {
            return fmt_num(va + (vb - va) * t);
        }
        let zero_compat = (ua.is_empty() && va.abs() < 1e-6) || (ub.is_empty() && vb.abs() < 1e-6);
        if zero_compat {
            let unit = if ua.is_empty() { ub } else { ua };
            return format!("{}{}", fmt_num(va + (vb - va) * t), unit);
        }
    }

    // Fallback: discrete step at midpoint.
    if t < 0.5 { a.to_owned() } else { b.to_owned() }
}

/// Smoothly interpolates two SVG path `d` strings when they share identical command structure
/// and compatible discrete arc flags (`large-arc-flag` / `sweep-flag`).
fn interpolate_path_d(a: &str, b: &str, t: f32) -> String {
    let a = a.trim();
    let b = b.trim();
    if a == b || t <= 0.0 {
        return a.to_owned();
    }
    if t >= 1.0 {
        return b.to_owned();
    }
    let ta = tokenize_path_d(a);
    let tb = tokenize_path_d(b);
    if ta.len() != tb.len() || ta.is_empty() {
        return if t < 0.5 { a.to_owned() } else { b.to_owned() };
    }
    let mut out = String::with_capacity(a.len().max(b.len()));
    let mut cur_cmd = '\0';
    let mut arg_idx = 0usize;
    for (idx, (pa, pb)) in ta.iter().zip(tb.iter()).enumerate() {
        match (pa, pb) {
            (PathTok::Cmd(ca), PathTok::Cmd(cb)) if ca == cb => {
                if idx > 0 {
                    out.push(' ');
                }
                out.push(*ca);
                cur_cmd = *ca;
                arg_idx = 0;
            }
            (PathTok::Num(va), PathTok::Num(vb)) => {
                if idx > 0 && matches!(ta[idx - 1], PathTok::Num(_)) {
                    out.push(' ');
                }
                if matches!(cur_cmd, 'A' | 'a') && matches!(arg_idx % 7, 3 | 4) {
                    if (va - vb).abs() > 1e-4 {
                        // Arc flags are discrete 0/1 booleans; fall back to valid endpoint path.
                        return if t < 0.5 { a.to_owned() } else { b.to_owned() };
                    }
                    out.push(if *va >= 0.5 { '1' } else { '0' });
                } else {
                    out.push_str(&fmt_num(va + (vb - va) * t));
                }
                arg_idx += 1;
            }
            _ => return if t < 0.5 { a.to_owned() } else { b.to_owned() },
        }
    }
    out
}

enum PathTok {
    Cmd(char),
    Num(f32),
}

fn tokenize_path_d(d: &str) -> Vec<PathTok> {
    let mut out = Vec::new();
    let bytes = d.as_bytes();
    let mut pos = 0;
    let mut cur_cmd = b'\0';
    let mut arg_idx = 0usize;
    while pos < bytes.len() {
        while pos < bytes.len() && matches!(bytes[pos], b' ' | b'\t' | b'\n' | b'\r' | b',') {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        if bytes[pos].is_ascii_alphabetic() {
            cur_cmd = bytes[pos];
            arg_idx = 0;
            out.push(PathTok::Cmd(cur_cmd as char));
            pos += 1;
            continue;
        }
        // SVG allows compact arc flags with no separator (e.g. `A10 10 0 0120 0`).
        if matches!(cur_cmd, b'A' | b'a') && matches!(arg_idx % 7, 3 | 4) {
            match bytes[pos] {
                b'0' => {
                    out.push(PathTok::Num(0.0));
                    pos += 1;
                    arg_idx += 1;
                    continue;
                }
                b'1' => {
                    out.push(PathTok::Num(1.0));
                    pos += 1;
                    arg_idx += 1;
                    continue;
                }
                _ => return Vec::new(),
            }
        }
        let start = pos;
        if matches!(bytes[pos], b'+' | b'-') {
            pos += 1;
        }
        let mut has_dot = false;
        while pos < bytes.len() {
            match bytes[pos] {
                b'0'..=b'9' => pos += 1,
                b'.' if !has_dot => {
                    has_dot = true;
                    pos += 1;
                }
                b'e' | b'E' => {
                    pos += 1;
                    if pos < bytes.len() && matches!(bytes[pos], b'+' | b'-') {
                        pos += 1;
                    }
                }
                _ => break,
            }
        }
        if pos == start {
            return Vec::new();
        }
        let Ok(v) = d[start..pos].parse::<f32>() else {
            return Vec::new();
        };
        out.push(PathTok::Num(v));
        arg_idx += 1;
    }
    out
}

fn interpolate_css_transform(a: &str, b: &str, t: f32) -> String {
    let mut fa: Vec<(String, Vec<f32>)> = parse_css_transform_functions(a)
        .into_iter()
        .map(canonicalize_transform_func)
        .collect();
    let mut fb: Vec<(String, Vec<f32>)> = parse_css_transform_functions(b)
        .into_iter()
        .map(canonicalize_transform_func)
        .collect();
    if fa.is_empty() && !fb.is_empty() && a.trim().eq_ignore_ascii_case("none") {
        fa = fb
            .iter()
            .map(|(n, args)| {
                (
                    n.clone(),
                    (0..args.len()).map(|i| default_transform_arg(n, i)).collect(),
                )
            })
            .collect();
    } else if fb.is_empty() && !fa.is_empty() && b.trim().eq_ignore_ascii_case("none") {
        fb = fa
            .iter()
            .map(|(n, args)| {
                (
                    n.clone(),
                    (0..args.len()).map(|i| default_transform_arg(n, i)).collect(),
                )
            })
            .collect();
    }
    if fa.len() == fb.len() && !fa.is_empty() && fa.iter().zip(&fb).all(|((na, _), (nb, _))| na == nb) {
        let mut parts = Vec::with_capacity(fa.len());
        for ((name, aa), (_, ab)) in fa.iter().zip(&fb) {
            let len = aa.len().max(ab.len());
            let mut vals = Vec::with_capacity(len);
            for i in 0..len {
                let va = aa.get(i).copied().unwrap_or_else(|| default_transform_arg(name, i));
                let vb = ab.get(i).copied().unwrap_or_else(|| default_transform_arg(name, i));
                vals.push(fmt_num(va + (vb - va) * t));
            }
            let unit = if name == "rotate" || name == "rotatez" || name.starts_with("skew") {
                "deg"
            } else {
                ""
            };
            let formatted: Vec<String> = vals.into_iter().map(|v| format!("{v}{unit}")).collect();
            parts.push(format!("{}({})", name, formatted.join(",")));
        }
        return parts.join(" ");
    }
    if t < 0.5 { a.to_owned() } else { b.to_owned() }
}

fn canonicalize_transform_func((name, args): (String, Vec<f32>)) -> (String, Vec<f32>) {
    match name.as_str() {
        "translatex" => (
            "translate".to_owned(),
            vec![args.first().copied().unwrap_or(0.0), 0.0],
        ),
        "translatey" => (
            "translate".to_owned(),
            vec![0.0, args.first().copied().unwrap_or(0.0)],
        ),
        "translate" => (
            "translate".to_owned(),
            vec![
                args.first().copied().unwrap_or(0.0),
                args.get(1).copied().unwrap_or(0.0),
            ],
        ),
        "scalex" => (
            "scale".to_owned(),
            vec![args.first().copied().unwrap_or(1.0), 1.0],
        ),
        "scaley" => (
            "scale".to_owned(),
            vec![1.0, args.first().copied().unwrap_or(1.0)],
        ),
        "scale" => {
            let sx = args.first().copied().unwrap_or(1.0);
            let sy = args.get(1).copied().unwrap_or(sx);
            ("scale".to_owned(), vec![sx, sy])
        }
        "rotatez" => ("rotate".to_owned(), args),
        _ => (name, args),
    }
}

fn default_transform_arg(name: &str, _idx: usize) -> f32 {
    if name.starts_with("scale") { 1.0 } else { 0.0 }
}

fn parse_css_transform_functions(input: &str) -> Vec<(String, Vec<f32>)> {
    let mut out = Vec::new();
    let mut rest = input.trim();
    while !rest.is_empty() {
        let Some(open) = rest.find('(') else {
            break;
        };
        let Some(close) = rest[open + 1..].find(')') else {
            break;
        };
        let name = rest[..open].trim().to_ascii_lowercase();
        let inner = &rest[open + 1..open + 1 + close];
        let args = parse_number_list(inner);
        if !name.is_empty() {
            out.push((name, args));
        }
        rest = rest[open + 1 + close + 1..].trim();
    }
    out
}

// --- Low-level parsing helpers ----------------------------------------------

fn parse_begin_first(raw: Option<&str>, id_timings: &HashMap<String, (f32, f32)>) -> Option<f32> {
    let first = raw?.trim().split(';').next()?.trim();
    parse_begin_token(first, id_timings)
}

fn parse_begin_all(raw: Option<&str>, id_timings: &HashMap<String, (f32, f32)>) -> Vec<f32> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    let mut out: Vec<f32> = raw
        .split(';')
        .filter_map(|tok| parse_begin_token(tok.trim(), id_timings))
        .collect();
    out.sort_by(f32::total_cmp);
    out
}

fn parse_begin_token(token: &str, id_timings: &HashMap<String, (f32, f32)>) -> Option<f32> {
    let token = token.trim();
    if let Some(secs) = parse_duration(Some(token)) {
        return Some(secs);
    }
    // Resolve `id.end+0.2s`, `id.end-0.1s`, `id.begin+0.1s`.
    if let Some((id, tail)) = token.split_once('.') {
        let &(start, end) = id_timings.get(id.trim())?;
        let (base, rest) = if let Some(r) = tail.strip_prefix("end") {
            (end, r.trim())
        } else if let Some(r) = tail.strip_prefix("begin") {
            (start, r.trim())
        } else {
            return None;
        };
        if rest.is_empty() {
            return Some(base);
        }
        let offset = parse_duration(Some(rest)).unwrap_or(0.0);
        return Some(base + offset);
    }
    None
}

fn parse_duration(raw: Option<&str>) -> Option<f32> {
    let s = raw?.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(ms) = s.strip_suffix("ms") {
        return ms.trim().parse::<f32>().ok().map(|v| v / 1000.0);
    }
    if let Some(sec) = s.strip_suffix('s') {
        return sec.trim().parse::<f32>().ok();
    }
    s.parse::<f32>().ok()
}

fn parse_css_easing(tok: &str) -> Option<CssEasing> {
    let lower = tok.trim().to_ascii_lowercase();
    match lower.as_str() {
        "linear" => Some(CssEasing::CubicBezier(0.0, 0.0, 1.0, 1.0)),
        "ease" => Some(CssEasing::CubicBezier(0.25, 0.1, 0.25, 1.0)),
        "ease-in" => Some(CssEasing::CubicBezier(0.42, 0.0, 1.0, 1.0)),
        "ease-out" => Some(CssEasing::CubicBezier(0.0, 0.0, 0.58, 1.0)),
        "ease-in-out" => Some(CssEasing::CubicBezier(0.42, 0.0, 0.58, 1.0)),
        "step-start" => Some(CssEasing::Steps {
            count: 1,
            jump_start: true,
        }),
        "step-end" => Some(CssEasing::Steps {
            count: 1,
            jump_start: false,
        }),
        _ => {
            if let Some(inner) = lower.strip_prefix("cubic-bezier(").and_then(|s| s.strip_suffix(')')) {
                let nums = parse_number_list(inner);
                if nums.len() == 4 {
                    return Some(CssEasing::CubicBezier(nums[0], nums[1], nums[2], nums[3]));
                }
                return None;
            }
            if let Some(inner) = lower.strip_prefix("steps(").and_then(|s| s.strip_suffix(')')) {
                let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
                let count = parts.first()?.parse::<u32>().ok()?.max(1);
                let jump_start = parts
                    .get(1)
                    .is_some_and(|m| matches!(*m, "start" | "jump-start" | "jump-both"));
                return Some(CssEasing::Steps { count, jump_start });
            }
            None
        }
    }
}

fn parse_pure_numbers(s: &str) -> Option<Vec<f32>> {
    let mut out = Vec::new();
    for tok in s.split(|c: char| c.is_ascii_whitespace() || c == ',') {
        if tok.is_empty() {
            continue;
        }
        let val = tok.parse::<f32>().ok()?;
        out.push(val);
    }
    if out.is_empty() { None } else { Some(out) }
}

fn parse_number_list(s: &str) -> Vec<f32> {
    s.split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|tok| !tok.is_empty())
        .filter_map(parse_f32_prefix)
        .collect()
}

fn parse_px_attr(raw: &str) -> Option<f32> {
    let trimmed = raw.trim();
    let num_str = trimmed
        .strip_suffix("px")
        .or_else(|| trimmed.strip_suffix("PX"))
        .unwrap_or(trimmed)
        .trim();
    let val = num_str.parse::<f32>().ok()?;
    if val.is_finite() && val > 0.0 {
        Some(val)
    } else {
        None
    }
}

fn parse_f32_prefix(s: &str) -> Option<f32> {
    let s = s.trim();
    let end = s
        .find(|c: char| !matches!(c, '0'..='9' | '.' | '+' | '-' | 'e' | 'E'))
        .unwrap_or(s.len());
    if end == 0 {
        return None;
    }
    s[..end].parse::<f32>().ok()
}

fn parse_num_opt_unit(s: &str) -> Option<(f32, &str)> {
    let s = s.trim();
    let end = s
        .find(|c: char| !matches!(c, '0'..='9' | '.' | '+' | '-' | 'e' | 'E'))
        .unwrap_or(s.len());
    if end == 0 {
        return None;
    }
    let val = s[..end].parse::<f32>().ok()?;
    let unit = s[end..].trim();
    if unit.contains(char::is_whitespace) {
        return None;
    }
    Some((val, unit))
}

fn parse_num_with_unit(s: &str) -> Option<(f32, &str)> {
    let (val, unit) = parse_num_opt_unit(s)?;
    if unit.is_empty() {
        return None;
    }
    Some((val, unit))
}

fn fmt_num(v: f32) -> String {
    let rounded = if v.abs() < 1e-4 { 0.0 } else { (v * 1000.0).round() / 1000.0 };
    let mut s = format!("{rounded:.3}");
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    if s == "-0" { "0".to_owned() } else { s }
}

fn parse_declarations(body: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for decl in body.split(';') {
        if let Some((k, v)) = decl.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_owned();
            if !key.is_empty() && !val.is_empty() {
                out.insert(key, val);
            }
        }
    }
    out
}

fn strip_css_comments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start + 2..].find("*/") {
            rest = &rest[start + 2 + end + 2..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn is_css_presentation_prop(prop: &str) -> bool {
    matches!(
        prop.to_ascii_lowercase().as_str(),
        "opacity"
            | "fill"
            | "stroke"
            | "fill-opacity"
            | "stroke-opacity"
            | "stroke-dashoffset"
            | "stroke-dasharray"
            | "stroke-width"
            | "stroke-linecap"
            | "stroke-linejoin"
            | "visibility"
            | "display"
            | "stop-color"
            | "stop-opacity"
            | "color"
    )
}

fn css_binding_active_at(anim: &CssAnimBinding, time: f32) -> bool {
    let timing = Timing {
        begins: vec![anim.delay],
        dur: anim.dur,
        indefinite: anim.indefinite,
        repeat_count: anim.repeat_count,
        fill_forwards: anim.fill_forwards,
        fill_backwards: anim.fill_backwards,
        cycle_period: None,
    };
    timing.local_progress_directed(time, anim.direction).is_some()
}

fn strip_animation_css(input: &str, css: &CssStyleInfo, time: f32) -> String {
    let clean = strip_css_comments(input);
    let mut rules: Vec<(&str, Vec<&str>)> = Vec::new();
    let mut pos = 0;
    while pos < clean.len() {
        skip_ws(&clean, &mut pos);
        if pos >= clean.len() {
            break;
        }
        let start = pos;
        let Some(brace) = clean[pos..].find('{') else {
            break;
        };
        let header = clean[start..pos + brace].trim();
        let block_start = pos + brace + 1;
        let Some(block_end) = find_matching_brace(&clean, block_start) else {
            break;
        };
        let body = &clean[block_start..block_end];
        pos = block_end + 1;
        if parse_keyframes_name(header).is_some() {
            continue;
        }
        let raw_decls: Vec<&str> = body
            .split(';')
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .collect();
        rules.push((header, raw_decls));
    }

    let keyframe_animates_transform = |name: &str| {
        css.keyframes.get(name).is_some_and(|frames| {
            frames
                .iter()
                .any(|kf| kf.props.keys().any(|k| k.eq_ignore_ascii_case("transform")))
        })
    };
    // Cascade animation declarations per selector so split longhand rules and
    // inactive delay/post-end windows are evaluated accurately at `time`.
    let mut cascades_by_sel: HashMap<&str, CssAnimCascade> = HashMap::new();
    for rule in &css.rules {
        for sel in &rule.selectors {
            cascades_by_sel
                .entry(sel.as_str())
                .or_default()
                .apply(&rule.decl);
        }
    }
    let transform_animated_selectors: std::collections::HashSet<&str> = cascades_by_sel
        .into_iter()
        .filter_map(|(sel, cascade)| {
            let (bindings, _, _) = cascade.materialize();
            let active_transform = bindings.iter().any(|b| {
                keyframe_animates_transform(&b.name) && css_binding_active_at(b, time)
            });
            active_transform.then_some(sel)
        })
        .collect();

    let mut filtered_rules: Vec<(String, Vec<&str>, bool)> = Vec::with_capacity(rules.len());
    for (header, raw_decls) in rules {
        let mut animated_sels: Vec<&str> = Vec::new();
        let mut static_sels: Vec<&str> = Vec::new();
        for sel in header.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            if transform_animated_selectors.contains(sel) {
                animated_sels.push(sel);
            } else {
                static_sels.push(sel);
            }
        }
        if animated_sels.is_empty() {
            filtered_rules.push((header.to_owned(), raw_decls, false));
            continue;
        }
        let stripped_decls: Vec<&str> = raw_decls
            .iter()
            .copied()
            .filter(|d| {
                let prop = d.split_once(':').map_or(*d, |(k, _)| k).trim();
                !prop.eq_ignore_ascii_case("transform")
                    && !prop.eq_ignore_ascii_case("-webkit-transform")
            })
            .collect();
        if static_sels.is_empty() {
            filtered_rules.push((header.to_owned(), stripped_decls, true));
        } else {
            filtered_rules.push((static_sels.join(", "), raw_decls, false));
            if !stripped_decls.is_empty() {
                filtered_rules.push((animated_sels.join(", "), stripped_decls, true));
            }
        }
    }

    let sheet_has_static_transform = filtered_rules.iter().any(|(_, decls, _)| {
        decls.iter().any(|d| {
            d.split_once(':').is_some_and(|(prop, _)| {
                let p = prop.trim();
                p.eq_ignore_ascii_case("transform") || p.eq_ignore_ascii_case("-webkit-transform")
            })
        })
    });
    let mut out = String::new();
    for (header, raw_decls, is_transform_animated) in filtered_rules {
        let keep_origin = sheet_has_static_transform && !is_transform_animated;
        let kept: Vec<&str> = raw_decls
            .into_iter()
            .filter(|d| keep_non_animation_decl(d, keep_origin))
            .collect();
        if !kept.is_empty() {
            let _ = write!(out, "{header}{{{}}}", kept.join(";"));
        }
    }
    out
}

fn strip_inline_animation_style(
    input: &str,
    attr_overrides: &HashMap<String, String>,
    transform_overridden: bool,
) -> String {
    let raw_decls: Vec<&str> = input
        .split(';')
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .filter(|d| {
            let prop = d.split_once(':').map_or(*d, |(k, _)| k).trim().to_ascii_lowercase();
            if transform_overridden && (prop == "transform" || prop == "-webkit-transform") {
                return false;
            }
            !attr_overrides.keys().any(|k| k.eq_ignore_ascii_case(&prop))
        })
        .collect();
    let has_static_transform = raw_decls.iter().any(|d| {
        d.split_once(':').is_some_and(|(prop, _)| {
            let p = prop.trim();
            p.eq_ignore_ascii_case("transform") || p.eq_ignore_ascii_case("-webkit-transform")
        })
    });
    raw_decls
        .into_iter()
        .filter(|d| keep_non_animation_decl(d, has_static_transform))
        .collect::<Vec<_>>()
        .join(";")
}

/// Drops CSS animation declarations and—when no static CSS `transform` remains—
/// `transform-origin`/`transform-box` declarations that have already been baked
/// into the SVG `transform` attribute (avoiding double-origin shifts in browsers).
fn keep_non_animation_decl(decl: &str, has_static_transform: bool) -> bool {
    let prop = decl.split_once(':').map_or(decl, |(k, _)| k).trim().to_ascii_lowercase();
    if prop.starts_with("animation")
        || prop.starts_with("-webkit-animation")
        || prop.starts_with("-moz-animation")
    {
        return false;
    }
    if !has_static_transform
        && matches!(
            prop.as_str(),
            "transform-origin" | "-webkit-transform-origin" | "transform-box"
        )
    {
        return false;
    }
    true
}

fn split_top_level_commas(input: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0_usize;
    let mut start = 0_usize;
    for (idx, ch) in input.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(&input[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    out.push(&input[start..]);
    out
}

fn split_css_tokens(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut depth = 0_usize;
    for ch in input.chars() {
        match ch {
            '(' => {
                depth += 1;
                cur.push(ch);
            }
            ')' => {
                depth = depth.saturating_sub(1);
                cur.push(ch);
            }
            c if c.is_ascii_whitespace() && depth == 0 => {
                if !cur.is_empty() {
                    tokens.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

fn skip_ws(s: &str, pos: &mut usize) {
    while *pos < s.len() && s.as_bytes()[*pos].is_ascii_whitespace() {
        *pos += 1;
    }
}

fn find_matching_brace(s: &str, mut pos: usize) -> Option<usize> {
    let mut depth = 1_usize;
    let bytes = s.as_bytes();
    while pos < bytes.len() {
        match bytes[pos] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(pos);
                }
            }
            _ => {}
        }
        pos += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smil_stroke_animation_samples_intermediate_dashoffset() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
            <path d="M4 21v-1" stroke="currentColor" stroke-dasharray="28" stroke-dashoffset="28">
                <animate attributeName="stroke-dashoffset" dur="0.4s" fill="freeze" values="28;0"/>
            </path>
        </svg>"#;
        let spec = inspect_svg_animation(svg).expect("SMIL animation detected");
        assert!(!spec.loops());
        assert!((spec.duration_ms() - 400.0).abs() < 1.0);
        let frames = sample_svg_frames(svg, 5, Some(Rgb::new(0x25, 0x63, 0xeb)));
        assert_eq!(frames.len(), 5);
        assert!(!frames[2].contains("<animate"));
        assert!(frames[2].contains("stroke=\"#2563eb\""));
        assert!(frames[2].contains("stroke-dashoffset=\"14\""));
        assert!(frames[4].contains("stroke-dashoffset=\"0\""));
    }

    #[test]
    fn css_single_stop_rotation_interpolates_from_zero_to_360() {
        let svg = r#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg">
            <style>.spin{transform-origin:center;animation:rot 1s linear infinite}@keyframes rot{100%{transform:rotate(360deg)}}</style>
            <g class="spin"><circle cx="12" cy="4" r="2"/></g>
        </svg>"#;
        let spec = inspect_svg_animation(svg).expect("CSS animation detected");
        assert!(spec.loops());
        let start = sample_svg_at(svg, 0.0, None);
        let mid = sample_svg_at(svg, 0.5, None);
        assert!(!mid.contains("@keyframes"));
        assert!(start.contains("rotate(0)"));
        assert!(mid.contains("rotate(180)"));
        assert_ne!(start, mid);
    }

    #[test]
    fn css_backwards_and_both_fill_modes_apply_start_keyframe_during_delay() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
            <style>@keyframes fade{from{opacity:0}to{opacity:1}}@keyframes stroke{from{stroke-dasharray:1;stroke-dashoffset:1}to{stroke-dasharray:1;stroke-dashoffset:0}}</style>
            <line x1="2" x2="22" y1="12" y2="12" stroke="currentColor" pathLength="1" style="animation:fade 0.12s cubic-bezier(0.65,0,0.35,1) 0.08s both,stroke 0.5s cubic-bezier(0.65,0,0.35,1) 0.08s both"/>
            <circle cx="12" cy="12" r="2" style="animation:fade 0.2s linear 0.08s none"/>
        </svg>"#;
        let spec = inspect_svg_animation(svg).expect("inline animation detected");
        assert!(!spec.loops());
        assert!((spec.duration_ms() - 580.0).abs() < 1.0);
        let t0 = sample_svg_at(svg, 0.0, None);
        assert!(t0.contains("opacity=\"0\""), "delayed `both` line must hide at t=0: {t0}");
        assert!(t0.contains("stroke-dashoffset=\"1\""), "delayed `both` line must hold dashoffset=1 at t=0: {t0}");
        assert!(t0.contains("<circle cx=\"12\" cy=\"12\" r=\"2\"/>"), "delayed `none` circle keeps base attributes at t=0: {t0}");
        let t_end = sample_svg_at(svg, 0.58, None);
        assert!(t_end.contains("stroke-dashoffset=\"0\""));
    }

    #[test]
    fn css_cascade_supports_longhands_before_name_and_animation_none_cancel() {
        let svg = r#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg">
            <style>
                .timing{animation-duration:2s;animation-iteration-count:infinite}
                .named{animation-name:f}
                .off{animation:none}
                @keyframes f{100%{opacity:0.2}}
            </style>
            <circle class="timing named" cx="6" cy="12" r="2"/>
            <circle class="timing named off" cx="18" cy="12" r="2"/>
        </svg>"#;
        let spec = inspect_svg_animation(svg).expect("cascaded animation detected");
        assert!(spec.loops());
        assert!((spec.duration_ms() - 2000.0).abs() < 1.0);
        let mid = sample_svg_at(svg, 1.0, None);
        // First circle animates, second circle cancelled via `animation: none` has no opacity override.
        assert!(mid.contains("cx=\"6\" cy=\"12\" r=\"2\" opacity="), "{mid}");
        assert!(mid.contains("cx=\"18\" cy=\"12\" r=\"2\"/>"), "{mid}");
    }

    #[test]
    fn css_multiple_transforms_replace_rather_than_concatenate() {
        let svg = r#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg">
            <style>
                .x{animation:move 1s linear infinite,grow 1s linear infinite}
                @keyframes move{0%{transform:translateX(0)}100%{transform:translateX(20px)}}
                @keyframes grow{0%{transform:scale(1)}100%{transform:scale(2)}}
            </style>
            <rect class="x" x="2" y="2" width="4" height="4"/>
        </svg>"#;
        let mid = sample_svg_at(svg, 0.5, None);
        assert!(mid.contains("transform=\"scale(1.5)\""), "last CSS transform must win: {mid}");
        assert!(!mid.contains("translate(10"), "earlier CSS transform must be replaced: {mid}");
    }

    #[test]
    fn css_child_combinator_matches_direct_children_only() {
        let svg = r#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg">
            <style>.outer>circle{animation:f 1s linear infinite}@keyframes f{100%{opacity:0}}</style>
            <g class="outer"><circle id="direct" cx="6" cy="12" r="2"/><g><circle id="nested" cx="18" cy="12" r="2"/></g></g>
        </svg>"#;
        let mid = sample_svg_at(svg, 0.5, None);
        assert!(mid.contains("id=\"direct\" cx=\"6\" cy=\"12\" r=\"2\" opacity=\"0.5\""), "{mid}");
        assert!(mid.contains("id=\"nested\" cx=\"18\" cy=\"12\" r=\"2\"/>"), "{mid}");
    }

    #[test]
    fn css_alternate_infinite_samples_full_round_trip() {
        let svg = r#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg">
            <style>.a{animation:f 1s linear infinite alternate}@keyframes f{0%{opacity:0}100%{opacity:1}}</style>
            <circle class="a" cx="12" cy="12" r="4"/>
        </svg>"#;
        let spec = inspect_svg_animation(svg).expect("alternate animation");
        assert!(spec.loops());
        assert!((spec.duration_ms() - 2000.0).abs() < 1.0);
        let frames = sample_svg_frames(svg, 8, None);
        // Index 4 is t=1.0s (peak), index 6 is t=1.5s (halfway back to 0).
        assert!(frames[4].contains("opacity=\"1\""), "{}", frames[4]);
        assert!(frames[6].contains("opacity=\"0.5\""), "{}", frames[6]);
    }

    #[test]
    fn css_transform_overrides_svg_presentation_transform() {
        let svg = r#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg">
            <style>.p{animation:grow 1s linear infinite}@keyframes grow{0%{transform:translate(12px,12px) scale(0)}100%{transform:translate(0,0) scale(1)}}</style>
            <path class="p" d="M12,1A11,11,0,1,0,23,12" transform="translate(12, 12) scale(0)"/>
        </svg>"#;
        let mid = sample_svg_at(svg, 0.5, None);
        assert!(!mid.contains("scale(0)"), "CSS transform must override base scale(0): {mid}");
        assert!(mid.contains("scale(0.5)"), "expected interpolated scale(0.5): {mid}");
    }

    #[test]
    fn smil_cyclic_freeze_tracks_loop_and_respect_sandwich_priority() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
            <rect x="1" y="1" width="10" height="10">
                <animate id="a" begin="0;b.end+0.2s" attributeName="x" dur="0.2s" values="1;13" fill="freeze"/>
                <animate id="b" begin="a.end+0.2s" attributeName="x" dur="0.2s" values="13;1" fill="freeze"/>
            </rect>
        </svg>"#;
        let spec = inspect_svg_animation(svg).expect("cyclic freeze SMIL");
        assert!(spec.loops());
        assert!((spec.duration_ms() - 800.0).abs() < 1.0);
        // At t=0.1s track `a` is active (1->13 => 7); frozen track `b` from previous cycle must NOT overwrite it.
        let t01 = sample_svg_at(svg, 0.1, None);
        assert!(t01.contains("x=\"7\""), "active track a must beat frozen track b: {t01}");
        // At t=0.3s both frozen; `a` started more recently (0.0 > -0.4), holds 13.
        let t03 = sample_svg_at(svg, 0.3, None);
        assert!(t03.contains("x=\"13\""), "recent frozen track a must hold 13: {t03}");
        // At t=0.5s track `b` is active (13->1 => 7).
        let t05 = sample_svg_at(svg, 0.5, None);
        assert!(t05.contains("x=\"7\""), "active track b must beat frozen track a: {t05}");
        // At t=0.7s both frozen; `b` started more recently (0.4 > 0.0), holds 1.
        let t07 = sample_svg_at(svg, 0.7, None);
        assert!(t07.contains("x=\"1\""), "recent frozen track b must hold 1: {t07}");
    }

    #[test]
    fn smil_finite_multi_begin_is_not_misclassified_as_loop() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
            <circle cx="12" cy="12" r="2">
                <animate begin="0s;1s" attributeName="r" dur="0.2s" values="2;6"/>
            </circle>
        </svg>"#;
        let spec = inspect_svg_animation(svg).expect("finite multi-begin");
        assert!(!spec.loops(), "constant multi-begin must stay OneShot");
        assert!((spec.duration_ms() - 1200.0).abs() < 1.0);
    }

    #[test]
    fn smil_animate_motion_handles_arcs_and_terminates_on_malformed_trailing_numbers() {
        // Malformed trailing number after Z must terminate cleanly without hanging.
        let malformed = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
            <circle cx="0" cy="0" r="1.5">
                <animateMotion dur="1s" path="M0 0 L10 0 Z 5"/>
            </circle>
        </svg>"#;
        let _ = sample_svg_at(malformed, 0.5, None);

        // Valid elliptical arc motion path must travel to endpoint (20, 0).
        let arc_svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
            <circle cx="0" cy="0" r="1.5">
                <animateMotion dur="1s" fill="freeze" path="M0 0 A10 10 0 0 1 20 0"/>
            </circle>
        </svg>"#;
        let start = sample_svg_at(arc_svg, 0.0, None);
        let end = sample_svg_at(arc_svg, 1.0, None);
        assert!(start.contains("translate(0 0)"), "{start}");
        assert!(end.contains("translate(20 0)"), "{end}");
    }

    #[test]
    fn path_d_interpolation_preserves_valid_arc_flags() {
        let a = "M0 0 A10 10 0 0 0 20 0";
        let b = "M0 0 A10 10 0 0 1 20 0";
        let mid = interpolate_path_d(a, b, 0.5);
        assert!(!mid.contains("0.5"), "arc flag must never interpolate to 0.5: {mid}");
        assert!(mid == a || mid == b);

        // Same flags with changing endpoint interpolates smoothly.
        let c = "M0 0 A10 10 0 0 1 30 0";
        let mid_ok = interpolate_path_d(b, c, 0.5);
        assert!(mid_ok.contains("25 0"), "{mid_ok}");
    }

    #[test]
    fn svg_transform_origin_defaults_to_view_box_and_honors_fill_box() {
        // Default transform-box on SVG is view-box: dot-revolve & clock hands orbit (12, 12).
        let dot_revolve = r#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg">
            <style>.s{transform-origin:center;animation:rot 1s linear infinite}@keyframes rot{100%{transform:rotate(360deg)}}</style>
            <circle class="s" cx="12" cy="2.5" r="1.5"/>
            <rect class="s" x="11" y="6" width="2" height="7"/>
        </svg>"#;
        let mid = sample_svg_at(dot_revolve, 0.5, None);
        assert_eq!(
            mid.matches("translate(12 12) rotate(180) translate(-12 -12)").count(),
            2,
            "both circle and rect must rotate around viewBox center (12, 12): {mid}"
        );

        // Explicit `transform-box: fill-box` resolves `center` against the element's own box.
        let fill_box = r#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg">
            <style>.s{transform-box:fill-box;transform-origin:center;animation:rot 1s linear infinite}@keyframes rot{100%{transform:rotate(360deg)}}</style>
            <rect class="s" x="11" y="6" width="2" height="7"/>
        </svg>"#;
        let fb_mid = sample_svg_at(fill_box, 0.5, None);
        assert!(
            fb_mid.contains("translate(12 9.5) rotate(180) translate(-12 -9.5)"),
            "fill-box rect must rotate around (12, 9.5): {fb_mid}"
        );
    }

    #[test]
    fn unitless_zero_and_px_geometry_interpolate_smoothly_without_px_leak() {
        let pulse = r#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg">
            <style>.p{animation:g 1s linear infinite}@keyframes g{0%{r:0;opacity:1}100%{r:11px;opacity:0}}</style>
            <circle class="p" cx="12" cy="12" r="0"/>
        </svg>"#;
        let mid = sample_svg_at(pulse, 0.5, None);
        assert!(mid.contains("r=\"5.5\""), "pulse radius must interpolate smoothly: {mid}");
        assert!(!mid.contains("px"), "geometry attribute must not carry px unit: {mid}");
    }

    #[test]
    fn canonical_transform_and_per_keyframe_easing_work_without_attr_leak() {
        let bounce = r#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg">
            <style>.b{animation:up 1s infinite}@keyframes up{0%,60%{animation-timing-function:linear;transform:translate(0)}30%{animation-timing-function:linear;transform:translateY(-6px)}100%{transform:translate(0)}}</style>
            <circle class="b" cx="12" cy="12" r="3"/>
        </svg>"#;
        let quarter = sample_svg_at(bounce, 0.15, None);
        assert!(
            quarter.contains("translate(0 -3)"),
            "translate(0) -> translateY(-6px) must interpolate smoothly to -3: {quarter}"
        );
        assert!(
            !quarter.contains("animation-timing-function"),
            "keyframe timing function must not leak as SVG attribute: {quarter}"
        );
    }

    #[test]
    fn multi_period_looping_spinners_use_lcm_period() {
        let ring_resize = r#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg">
            <style>.g{transform-origin:center;animation:rot 2s linear infinite}.g circle{animation:dash 1.5s ease-in-out infinite}@keyframes rot{100%{transform:rotate(360deg)}}@keyframes dash{0%{stroke-dashoffset:0}100%{stroke-dashoffset:-59}}</style>
            <g class="g"><circle cx="12" cy="12" r="9.5" fill="none" stroke-width="3"/></g>
        </svg>"#;
        let spec = inspect_svg_animation(ring_resize).unwrap();
        assert!(
            (spec.duration_ms() - 6000.0).abs() < 1.0,
            "LCM(2s, 1.5s) should yield 6000ms loop, got {}",
            spec.duration_ms()
        );
    }

    #[test]
    fn non_px_dimensions_stroke_box_and_split_origin_rules_are_preserved() {
        let physical = r#"<svg width="1in" height="1in" xmlns="http://www.w3.org/2000/svg"><circle cx="12" cy="12" r="4"><animate attributeName="opacity" values="0;1" dur="1s"/></circle></svg>"#;
        let sampled = sample_svg_at(physical, 0.5, None);
        assert!(
            !sampled.contains("viewBox=\"0 0 1 1\""),
            "non-px dimensions must not synthesize viewBox: {sampled}"
        );

        let stroke_box = r#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg">
            <style>.s{transform-box:stroke-box;transform-origin:center;animation:rot 1s linear infinite}@keyframes rot{100%{transform:rotate(360deg)}}</style>
            <circle class="s" cx="4" cy="6" r="2"/>
        </svg>"#;
        let sb_mid = sample_svg_at(stroke_box, 0.5, None);
        assert!(
            sb_mid.contains("translate(4 6) rotate(180) translate(-4 -6)"),
            "stroke-box circle must orbit its own box center (4, 6): {sb_mid}"
        );

        let split = r#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg">
            <style>.a{transform-origin:12px 12px}.b{transform:rotate(180deg)}.c{animation:f 1s infinite}@keyframes f{0%{opacity:0}100%{opacity:1}}</style>
            <circle class="a b c" cx="20" cy="12" r="2"/>
        </svg>"#;
        let split_mid = sample_svg_at(split, 0.5, None);
        assert!(
            split_mid.contains("transform-origin:12px 12px"),
            "split static transform-origin rule must be preserved when sheet has static transform: {split_mid}"
        );
    }

    #[test]
    fn sample_svg_frames_with_bleed_expands_overflowing_scale_and_keeps_inbounds_exact() {
        let angry = r#"<svg fill="none" height="24" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24" width="24" xmlns="http://www.w3.org/2000/svg"><g transform="translate(12 12)"><g><animateTransform attributeName="transform" type="scale" values="1 1;1.2 1.2;1 1" dur="0.6s" fill="freeze"/><g transform="translate(-12 -12)"><circle cx="12" cy="12" r="10"/></g></g></g></svg>"#;
        let (frames, bleed) = sample_svg_frames_with_bleed(angry, 9, None);
        assert!(
            bleed > 0.05 && bleed < 0.15,
            "scale(1.2) circle r=10 stroke=2 must expand viewBox bleed, got {bleed}"
        );
        assert!(
            frames[0].contains("viewBox=\"-") && frames[4].contains("viewBox=\"-"),
            "all frames must share the expanded viewBox: {}",
            frames[4]
        );

        let in_bounds = r#"<svg fill="none" height="24" stroke="currentColor" stroke-width="2" viewBox="0 0 24 24" width="24" xmlns="http://www.w3.org/2000/svg"><circle cx="12" cy="12" r="6"><animate attributeName="opacity" values="0.4;1;0.4" dur="1s" repeatCount="indefinite"/></circle></svg>"#;
        let (clean_frames, clean_bleed) = sample_svg_frames_with_bleed(in_bounds, 5, None);
        assert_eq!(clean_bleed, 0.0);
        assert!(clean_frames[0].contains("viewBox=\"0 0 24 24\""));

        let clipped = r#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><defs><clipPath id="c"><rect x="0" y="0" width="24" height="24"/></clipPath></defs><g clip-path="url(#c)"><circle cx="12" cy="12" r="10" fill="currentColor"><animateTransform attributeName="transform" type="translate" values="-20 0;20 0" dur="1s"/></circle></g></svg>"#;
        let (_, clipped_bleed) = sample_svg_frames_with_bleed(clipped, 5, None);
        assert_eq!(
            clipped_bleed, 0.0,
            "clipPath-bounded elements must not trigger spurious viewBox bleed"
        );
    }

    #[test]
    fn css_fill_box_uses_path_and_group_geometry_and_swaps_vertical_first_keywords() {
        let arm = r#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg">
            <style>
                .arm { transform-box: fill-box; transform-origin: top right; animation: swing 1s linear; }
                .wheel { transform-box: fill-box; transform-origin: center; animation: spin 1s linear; }
                @keyframes swing { 0% { transform: rotate(0deg); } 100% { transform: rotate(-60deg); } }
                @keyframes spin { 0% { transform: rotate(0deg); } 100% { transform: rotate(-360deg); } }
            </style>
            <path class="arm" d="M8 5 L5 8"/>
            <g class="wheel">
                <path d="M4.2,14.5c-.8,2.6.7,5.4,3.3,6.2,1.2.4,2.4.3,3.6-.2"/>
                <path d="M13.8,17.5c.8-2.6-.7-5.4-3.3-6.2-1.2-.4-2.4-.3-3.6.2"/>
            </g>
        </svg>"#;
        let mid = sample_svg_at(arm, 0.5, None);
        assert!(
            mid.contains("translate(8 5) rotate(-30) translate(-8 -5)"),
            "top right on M8 5 L5 8 must pivot at (8, 5): {mid}"
        );
        assert!(
            mid.contains("translate(9 16) rotate(-180) translate(-9 -16)"),
            "wheel group center must pivot at (9, 16): {mid}"
        );
    }

    #[test]
    fn sample_static_pose_keeps_solid_hover_dash_and_advances_past_smil_intro_delays() {
        // Hover-only dash overlay on a solid resting stroke (e.g. animateicons/activity) must
        // return None so callers keep the solid resting static_svg instead of a blank dash gap.
        let activity = r#"<svg viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="currentColor" stroke-width="2" xmlns="http://www.w3.org/2000/svg"><path d="M2 12h20"><animate attributeName="stroke-dasharray" calcMode="discrete" values="60 120;none" keyTimes="0;1" dur="1.4s" repeatCount="indefinite"/><animate attributeName="stroke-dashoffset" values="0;-180" dur="1.4s" repeatCount="indefinite"/></path></svg>"#;
        assert!(
            sample_static_pose(activity, None).is_none(),
            "solid resting path with hover dash overlay must not be replaced by a mid-gap pose"
        );

        // Looping SMIL spinner with delayed rings (e.g. svg-loaders/rings) advances steady offset
        // past its begin delays so all expanding rings are visible in the still pose.
        let rings = r#"<svg viewBox="0 0 45 45" width="45" height="45" xmlns="http://www.w3.org/2000/svg"><circle cx="22" cy="22" r="6" stroke-opacity="0"><animate attributeName="r" begin="3s" dur="3s" values="6;22" repeatCount="indefinite"/><animate attributeName="stroke-opacity" begin="3s" dur="3s" values="1;0" repeatCount="indefinite"/></circle></svg>"#;
        let pose = sample_static_pose(rings, None).expect("delayed ring spinner still pose");
        assert!(
            !pose.contains("stroke-opacity=\"0\""),
            "delayed ring spinner still pose must sample in steady state, not before begin=3s: {pose}"
        );

        // Inherited stroke-dasharray on ancestor <g> (e.g. line-md/moon-rising-alt-twotone-loop)
        // must still produce a mid-cycle still pose instead of returning None.
        let inherited_dash = r#"<svg viewBox="0 0 24 24" width="24" height="24" xmlns="http://www.w3.org/2000/svg"><g stroke="currentColor" stroke-dasharray="4"><path d="M12 5h1.5" stroke-dashoffset="4"><animate attributeName="stroke-dashoffset" begin="0.4s" dur="6s" repeatCount="indefinite" keyTimes="0;0.1;0.5;1" values="4;0;0;4"/></path></g></svg>"#;
        assert!(
            sample_static_pose(inherited_dash, None).is_some(),
            "looping dashoffset with inherited ancestor stroke-dasharray must sample a still pose"
        );

        // Purely animated stroke-dasharray without static parent attribute (e.g. ring-resize-smil)
        // must also sample a mid-cycle still pose.
        let anim_only_dash = r#"<svg viewBox="0 0 24 24" width="24" height="24" xmlns="http://www.w3.org/2000/svg"><path d="M2 12h8" stroke="currentColor" stroke-dashoffset="1"><animate attributeName="stroke-dasharray" values="1 99;10 0" dur="1s" repeatCount="indefinite"/></path></svg>"#;
        assert!(
            sample_static_pose(anim_only_dash, None).is_some(),
            "looping stroke-dasharray animation without static parent attribute must sample a still pose"
        );
    }

    #[test]
    fn bleed_handles_rotated_arcs_physical_units_percent_geometry_and_obb_clips() {
        // Real svg-loaders/oval quarter-circle arc rotating around (18,18) fits inside 38×38:
        // transforming curve control points directly must produce zero spurious bleed.
        let oval = r##"<svg width="38" height="38" viewBox="0 0 38 38" xmlns="http://www.w3.org/2000/svg" stroke="#fff"><g fill="none"><g transform="translate(1 1)" stroke-width="2"><circle stroke-opacity=".5" cx="18" cy="18" r="18"/><path d="M36 18c0-9.94-8.06-18-18-18"><animateTransform attributeName="transform" type="rotate" from="0 18 18" to="360 18 18" dur="1s" repeatCount="indefinite"/></path></g></g></svg>"##;
        let (_, oval_bleed) = sample_svg_frames_with_bleed(oval, 8, None);
        assert_eq!(
            oval_bleed, 0.0,
            "rotated quarter-circle inside 38x38 must not trigger spurious bleed, got {oval_bleed}"
        );

        // Physical units without viewBox must never inject a bogus viewBox or bleed.
        let physical = r#"<svg width="1in" height="1in" xmlns="http://www.w3.org/2000/svg"><circle cx="12" cy="12" r="4"><animate attributeName="opacity" values="0;1" dur="1s"/></circle></svg>"#;
        let (phys_frames, phys_bleed) = sample_svg_frames_with_bleed(physical, 4, None);
        assert_eq!(phys_bleed, 0.0);
        assert!(
            !phys_frames[0].contains("viewBox="),
            "physical unit svg without viewBox must not synthesize viewBox: {}",
            phys_frames[0]
        );

        // Percentage geometry must not trigger spurious bleed or distort on viewBox expansion.
        let pct_rect = r#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><rect width="50%" height="4" fill="currentColor"><animate attributeName="opacity" values="0.3;1" dur="1s"/></rect></svg>"#;
        let (pct_frames, pct_bleed) = sample_svg_frames_with_bleed(pct_rect, 4, None);
        assert_eq!(pct_bleed, 0.0);
        assert!(pct_frames[0].contains("viewBox=\"0 0 24 24\""));

        // objectBoundingBox clipPath covering [0,1]^2 preserves the entire translated rect,
        // so overflowing motion past x=24 must still expand viewBox bleed.
        let obb_clip = r#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><defs><clipPath id="obb" clipPathUnits="objectBoundingBox"><rect width="1" height="1"/></clipPath></defs><rect x="20" y="8" width="6" height="6" fill="currentColor" clip-path="url(#obb)"><animateTransform attributeName="transform" type="translate" values="0 0;2 0" dur="1s"/></rect></svg>"#;
        let (_, obb_bleed) = sample_svg_frames_with_bleed(obb_clip, 5, None);
        assert!(
            obb_bleed > 0.1,
            "objectBoundingBox unit clip must not discard overflowing geometry, got {obb_bleed}"
        );

        // FillBox fallback on unparseable transform-origin token (e.g. calc(50%)) must not double-add min.
        let unparseable_origin = r#"<svg width="40" height="40" viewBox="0 0 40 40" xmlns="http://www.w3.org/2000/svg"><style>.r{transform-box:fill-box;transform-origin:calc(50%) center;animation:spin 1s linear}@keyframes spin{0%{transform:rotate(0deg)}100%{transform:rotate(90deg)}}</style><rect class="r" x="10" y="10" width="20" height="20"/></svg>"#;
        let mid = sample_svg_at(unparseable_origin, 0.5, None);
        assert!(
            mid.contains("translate(20 20) rotate(45) translate(-20 -20)"),
            "FillBox unparseable origin must fall back to center (20,20), not min+center (30,20): {mid}"
        );
    }

    #[test]
    fn large_diagonal_motion_expands_bleed_beyond_quarter_and_honors_spline_easing() {
        let bishop = r#"<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" xmlns="http://www.w3.org/2000/svg"><g><animateTransform attributeName="transform" type="translate" additive="sum" values="0 0;-6 -6;6 6;0 0" dur="1.4s" keyTimes="0;0.3;0.7;1" calcMode="spline" keySplines="0.42 0 0.58 1;0.42 0 0.58 1;0.42 0 0.58 1" fill="freeze"/><animateTransform attributeName="transform" type="rotate" additive="sum" values="0 12 12;-16 12 12;16 12 12;0 12 12" dur="1.4s" keyTimes="0;0.3;0.7;1" calcMode="spline" keySplines="0.42 0 0.58 1;0.42 0 0.58 1;0.42 0 0.58 1" fill="freeze"/><path d="M5 20a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v1a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1z"/></g></svg>"#;
        let (_, bleed) = sample_svg_frames_with_bleed(bishop, 48, None);
        assert!(
            bleed > 0.25 && bleed <= 0.55,
            "chess-bishop diagonal + rotation must expand bleed above 0.25 to avoid base clipping, got {bleed}"
        );
        // At t = 0.14s (1/3 of first 0.42s segment), easeInOut progresses less than linear 1/3 (-2.0).
        let early = sample_svg_at(bishop, 0.14, None);
        let tx = early
            .split("translate(")
            .nth(1)
            .and_then(|s| s.split_whitespace().next())
            .and_then(|n| n.parse::<f32>().ok())
            .expect("translate x");
        assert!(
            tx > -1.8 && tx < -0.5,
            "easeInOut at 1/3 segment must lag behind linear -2.0: tx={tx} ({early})"
        );
    }

    #[test]
    fn intro_loop_samples_finite_intro_before_steady_loop_and_allows_12s_loops() {
        // GitHub-style intro (0.5s tail draw) followed by indefinite wag loop (2.5s begin=0.5s).
        let gh = r#"<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" xmlns="http://www.w3.org/2000/svg"><path d="M9 18c-4 2-5-2-7-2" pathLength="1" stroke-dasharray="1"><animate attributeName="stroke-dashoffset" values="1;0" dur="0.5s" fill="freeze"/><animateTransform attributeName="transform" type="rotate" additive="sum" values="0 5 17;-15 5 17;15 5 17;0 5 17" dur="2.5s" begin="0.5s" repeatCount="indefinite"/></path></svg>"#;
        let spec = inspect_svg_animation(gh).expect("github spec");
        assert!(spec.loops(), "IntroLoop must still report loops() == true");
        let intro_frames = match spec.mode {
            PlaybackMode::IntroLoop {
                intro_ms,
                loop_ms,
                intro_frames,
            } => {
                assert!((intro_ms - 500.0).abs() < 1.0, "intro_ms={intro_ms}");
                assert!((loop_ms - 2500.0).abs() < 1.0, "loop_ms={loop_ms}");
                assert!(intro_frames >= 6 && intro_frames < spec.frame_count);
                intro_frames
            }
            other => panic!("expected IntroLoop for finite draw + indefinite wag, got {other:?}"),
        };
        let frames = sample_svg_frames(gh, spec.frame_count, None);
        assert!(
            frames[0].contains("stroke-dashoffset=\"1\""),
            "first intro frame must show start of tail draw (dashoffset=1): {}",
            frames[0]
        );
        assert!(
            frames[intro_frames].contains("stroke-dashoffset=\"0\""),
            "steady loop start frame must have completed tail draw (dashoffset=0): {}",
            frames[intro_frames]
        );
        assert!(
            frames[intro_frames + 1..].iter().all(|f| f.contains("stroke-dashoffset=\"0\"")),
            "steady loop frames must never replay the intro tail draw"
        );

        // 12s rocket reverse round-trip loop must not be truncated to 9s.
        let rocket = r#"<svg width="24" height="24" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><g><animateTransform attributeName="transform" type="translate" additive="sum" values="0 0;3 -2;0 0;-2 1;0 0" dur="12s" repeatCount="indefinite"/><path d="M4 4h4"/></g></svg>"#;
        let r_spec = inspect_svg_animation(rocket).expect("rocket spec");
        assert!(
            (r_spec.duration_ms() - 12000.0).abs() < 1.0,
            "12s loop must preserve full 12000ms period, got {}",
            r_spec.duration_ms()
        );
    }

    #[test]
    fn css_static_inline_and_stylesheet_rules_do_not_override_sampled_animation() {
        let inline_svg = r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><style>@keyframes fade { from { opacity: 0; } to { opacity: 1; } }</style><circle cx="12" cy="12" r="6" style="opacity:0; fill:#111; animation: fade 1s linear both"/></svg>"#;
        let mid = sample_svg_at(inline_svg, 0.5, None);
        assert!(
            mid.contains("opacity=\"0.5\""),
            "expected sampled opacity=0.5, got: {mid}"
        );
        assert!(
            !mid.contains("opacity:0"),
            "static inline opacity:0 must be stripped when animated: {mid}"
        );
        assert!(
            mid.contains("fill:#111"),
            "non-animated inline declaration must be preserved: {mid}"
        );

        let sheet_svg = r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><style>.pulse { opacity: 0; transform: rotate(0deg); animation: pulse 1s linear both; } @keyframes pulse { from { opacity: 0; transform: rotate(0deg); } to { opacity: 1; transform: rotate(90deg); } }</style><rect class="pulse" x="4" y="4" width="16" height="16"/></svg>"#;
        let sheet_mid = sample_svg_at(sheet_svg, 0.5, None);
        assert!(
            sheet_mid.contains("style=\"opacity:0.5\""),
            "sampled opacity must beat stylesheet rule via inline style: {sheet_mid}"
        );
        assert!(
            !sheet_mid.contains("transform: rotate(0deg)"),
            "animated transform must be stripped from stylesheet rule: {sheet_mid}"
        );
    }

    #[test]
    fn discrete_smil_uses_smil_default_key_times_and_left_closed_segments() {
        let loop_discrete = r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><rect width="10" height="10"><animate attributeName="opacity" values="0;0.5;1" calcMode="discrete" dur="3s" repeatCount="indefinite"/></rect></svg>"#;
        let f0 = sample_svg_at(loop_discrete, 0.0, None);
        let f1 = sample_svg_at(loop_discrete, 1.0, None);
        let f2 = sample_svg_at(loop_discrete, 2.0, None);
        let f29 = sample_svg_at(loop_discrete, 2.9, None);
        assert!(f0.contains("opacity=\"0\""), "t=0.0s: {f0}");
        assert!(f1.contains("opacity=\"0.5\""), "t=1.0s (1/3): {f1}");
        assert!(f2.contains("opacity=\"1\""), "t=2.0s (2/3): {f2}");
        assert!(f29.contains("opacity=\"1\""), "t=2.9s: {f29}");

        let explicit_kt = r#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><rect width="10" height="10"><animate attributeName="visibility" values="visible;hidden" keyTimes="0;0.5" calcMode="discrete" dur="2s" repeatCount="indefinite"/></rect></svg>"#;
        assert!(sample_svg_at(explicit_kt, 0.99, None).contains("visibility=\"visible\""));
        assert!(sample_svg_at(explicit_kt, 1.0, None).contains("visibility=\"hidden\""));
    }

    #[test]
    fn shared_selector_and_static_inline_transform_are_preserved_when_not_transform_animated() {
        let shared = r#"<svg viewBox="0 0 32 32" xmlns="http://www.w3.org/2000/svg"><style>.a, .b { transform: translateX(8px); fill: #222; } .a { animation: move 1s linear both; } @keyframes move { from { transform: translateX(0px); } to { transform: translateX(16px); } }</style><rect class="a" width="4" height="4"/><rect class="b" width="4" height="4"/></svg>"#;
        let mid = sample_svg_at(shared, 0.5, None);
        assert!(
            mid.contains(".b{transform: translateX(8px);fill: #222}"),
            "static sibling .b must keep its transform: {mid}"
        );
        assert!(
            mid.contains(".a{fill: #222}"),
            "animated .a must retain non-transform props while dropping static transform: {mid}"
        );

        let static_inline = r#"<svg viewBox="0 0 32 32" xmlns="http://www.w3.org/2000/svg"><g transform="translate(2 0)" style="transform:translateX(10px)"><rect width="4" height="4"><animate attributeName="opacity" values="0;1" dur="1s"/></rect></g></svg>"#;
        let opacity_mid = sample_svg_at(static_inline, 0.5, None);
        assert!(
            opacity_mid.contains("style=\"transform:translateX(10px)\""),
            "static inline CSS transform must not be stripped when no transform animation ran: {opacity_mid}"
        );

        // Inactive delay/post-end windows keep static CSS transform; active window replaces it.
        let delayed = r#"<svg viewBox="0 0 32 32" xmlns="http://www.w3.org/2000/svg"><style>.a { transform: translateX(8px); animation: move 1s linear 1s; } @keyframes move { from { transform: translateX(0px); } to { transform: translateX(16px); } }</style><rect class="a" width="4" height="4"/></svg>"#;
        assert!(sample_svg_at(delayed, 0.5, None).contains("transform: translateX(8px)"));
        assert!(!sample_svg_at(delayed, 1.5, None).contains("transform: translateX(8px)"));
        assert!(sample_svg_at(delayed, 2.5, None).contains("transform: translateX(8px)"));

        // Split rule with transform-origin keeps origin on static sibling .b and drops it on animated .a.
        let shared_origin = r#"<svg viewBox="0 0 32 32" xmlns="http://www.w3.org/2000/svg"><style>.a, .b { transform: rotate(15deg); transform-origin: 12px 12px; } .a { animation: spin 1s linear both; } @keyframes spin { from { transform: rotate(0deg); } to { transform: rotate(90deg); } }</style><rect class="a" width="4" height="4"/><rect class="b" width="4" height="4"/></svg>"#;
        let origin_mid = sample_svg_at(shared_origin, 0.5, None);
        assert!(origin_mid.contains(".b{transform: rotate(15deg);transform-origin: 12px 12px}"));
        assert!(!origin_mid.contains(".a{transform-origin"));

        // Root <svg transform="..."> wraps children in <g transform="..."> without duplicating transform on <svg>.
        let root_t = r#"<svg viewBox="0 0 32 32" transform="translate(5 0)" xmlns="http://www.w3.org/2000/svg"><rect width="4" height="4"><animate attributeName="opacity" values="0;1" dur="1s"/></rect></svg>"#;
        let root_mid = sample_svg_at(root_t, 0.5, None);
        assert!(root_mid.contains("<g transform=\"translate(5 0)\">"));
        assert!(!root_mid.starts_with("<svg viewBox=\"0 0 32 32\" transform="), "root transform must not duplicate: {root_mid}");
    }
}
