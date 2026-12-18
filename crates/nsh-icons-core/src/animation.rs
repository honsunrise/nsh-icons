//! Shared animation primitives and native frame playback for all icon sets.
//!
//! Any icon library — whether backed by SVG SMIL/CSS animations, sampled
//! vector keyframes, or physics-driven spring paths — can play frames smoothly
//! on every Native Shell platform using [`animated_frames`] and [`hover_frames`].

#[cfg(feature = "nsh")]
use nsh_core::{
    element::{ImageSrc, IntoReactive},
    prelude::*,
};

#[cfg(feature = "nsh")]
use crate::{Icon, Rgb, svg_anim};

/// Time-easing curve applied to a transition progress value in `0.0..=1.0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Easing {
    /// Constant rate (`f(x) = x`).
    Linear,
    /// Cubic ease-out (`1 - (1 - x)^3`).
    EaseOutCubic,
    /// CSS-compatible cubic Bézier curve `(x1, y1, x2, y2)` solved monotonically in `x`.
    CubicBezier(f32, f32, f32, f32),
}

impl Easing {
    /// Evaluates the easing curve at normalized progress `x` (clamped to `0.0..=1.0`).
    pub fn evaluate(self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        match self {
            Self::Linear => x,
            Self::EaseOutCubic => {
                let inv = 1.0 - x;
                1.0 - inv * inv * inv
            }
            Self::CubicBezier(x1, y1, x2, y2) => solve_cubic_bezier(x, x1, y1, x2, y2),
        }
    }
}

/// Solves a CSS `cubic-bezier(x1, y1, x2, y2)` curve monotonically for input `x`.
pub(crate) fn solve_cubic_bezier(x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    if x <= 0.0 || x >= 1.0 {
        return x.clamp(0.0, 1.0);
    }
    if (x1 - y1).abs() < 1e-6 && (x2 - y2).abs() < 1e-6 {
        return x;
    }
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    for _ in 0..16 {
        let t = (lo + hi) * 0.5;
        let s = 1.0 - t;
        let bx = 3.0 * s * s * t * x1 + 3.0 * s * t * t * x2 + t * t * t;
        if (bx - x).abs() < 1e-6 {
            lo = t;
            hi = t;
            break;
        }
        if bx < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    let t = (lo + hi) * 0.5;
    let s = 1.0 - t;
    3.0 * s * s * t * y1 + 3.0 * s * t * t * y2 + t * t * t
}

/// How an animated icon progresses when its active signal toggles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlaybackMode {
    /// Advances toward the final frame while `active` is true, and reverses smoothly back
    /// to frame 0 from the current pose when `active` becomes false.
    Reversible {
        /// Forward transition duration in milliseconds.
        forward_ms: f32,
        /// Return transition duration in milliseconds.
        reverse_ms: f32,
        /// Easing applied while advancing forward.
        forward_easing: Easing,
        /// Easing applied while reversing back to rest.
        reverse_easing: Easing,
    },
    /// Plays dedicated forward (`0..forward_count`) and return (`forward_count..frame_count`)
    /// sequences for phase-dependent animations whose return path differs from playing forward in reverse.
    Phased {
        /// Forward transition duration in milliseconds.
        forward_ms: f32,
        /// Return transition duration in milliseconds.
        reverse_ms: f32,
        /// Number of frames belonging to the forward sequence.
        forward_count: usize,
    },
    /// Plays one complete cycle whenever `active` becomes true, then settles at frame 0.
    OneShot {
        /// Cycle duration in milliseconds.
        duration_ms: f32,
        /// Whether to snap back to frame 0 after finishing (`false` holds the last frame while active).
        reset_on_end: bool,
    },
    /// Repeats continuously while `active` stays true and returns to rest when false.
    Loop {
        /// Single-cycle duration in milliseconds.
        duration_ms: f32,
    },
    /// Plays a one-time intro sequence (`0..intro_frames`) and then repeats the steady-state
    /// loop sequence (`intro_frames..frame_count`) continuously without replaying the intro.
    IntroLoop {
        /// One-time intro duration in milliseconds.
        intro_ms: f32,
        /// Steady-state loop cycle duration in milliseconds.
        loop_ms: f32,
        /// Number of frames belonging to the one-time intro sequence.
        intro_frames: usize,
    },
}

/// Timing and sampling specification for a frame-sequenced icon animation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimationSpec {
    /// Scheduling strategy when `active` changes.
    pub mode: PlaybackMode,
    /// Number of sampled frames in the sequence (at least 2).
    pub frame_count: usize,
}

impl AnimationSpec {
    /// Creates a new specification, clamping `frame_count` to at least 2.
    pub const fn new(mode: PlaybackMode, frame_count: usize) -> Self {
        Self {
            mode,
            frame_count: if frame_count < 2 { 2 } else { frame_count },
        }
    }

    /// Cycle duration in milliseconds for one forward pass (or intro + one loop cycle for `IntroLoop`).
    pub const fn duration_ms(self) -> f32 {
        match self.mode {
            PlaybackMode::Reversible { forward_ms, .. }
            | PlaybackMode::Phased { forward_ms, .. } => forward_ms,
            PlaybackMode::OneShot { duration_ms, .. } | PlaybackMode::Loop { duration_ms } => {
                duration_ms
            }
            PlaybackMode::IntroLoop {
                intro_ms, loop_ms, ..
            } => intro_ms + loop_ms,
        }
    }

    /// Whether the animation repeats continuously while active.
    pub const fn loops(self) -> bool {
        matches!(
            self.mode,
            PlaybackMode::Loop { .. } | PlaybackMode::IntroLoop { .. }
        )
    }
}

/// Loop vs single-trigger playback mode override.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RepeatMode {
    /// Uses the animation's native default (`Loop` for spinners, `Once` for gesture icons).
    #[default]
    Auto,
    /// Plays one cycle when triggered (or forward + return for reversible icons).
    Once,
    /// Repeats continuously while active.
    Loop,
}

impl RepeatMode {
    /// Parses `"auto"`, `"once"`/`"trigger"`, or `"loop"`.
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "once" | "trigger" => Self::Once,
            "loop" | "infinite" => Self::Loop,
            _ => Self::Auto,
        }
    }

    /// Returns the canonical TSX string representation.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Once => "once",
            Self::Loop => "loop",
        }
    }
}

/// User-configurable playback parameters for frame-sequenced icon animations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaybackOptions {
    /// Loop vs single-trigger override.
    pub repeat: RepeatMode,
    /// Playback speed multiplier (clamped to `0.1..=4.0`, default `1.0`).
    pub speed: f32,
    /// Normalized start frame in `0.0..=1.0` (default `0.0`).
    pub start_frame: f32,
    /// Normalized end frame in `0.0..=1.0` (default `1.0`).
    pub end_frame: f32,
}

impl Default for PlaybackOptions {
    fn default() -> Self {
        Self {
            repeat: RepeatMode::Auto,
            speed: 1.0,
            start_frame: 0.0,
            end_frame: 1.0,
        }
    }
}

impl PlaybackOptions {
    /// Returns true when all options match the default uncustomized playback.
    pub fn is_default(self) -> bool {
        self.repeat == RepeatMode::Auto
            && (self.speed - 1.0).abs() < 0.01
            && self.start_frame <= 0.001
            && self.end_frame >= 0.999
    }

    /// Clamped speed multiplier in `0.1..=4.0`.
    pub fn clamped_speed(self) -> f32 {
        if self.speed.is_finite() {
            self.speed.clamp(0.1, 4.0)
        } else {
            1.0
        }
    }

    /// Resolves whether playback loops continuously given the animation's native `spec`.
    pub fn effective_loops(self, spec: AnimationSpec) -> bool {
        match self.repeat {
            RepeatMode::Auto => spec.loops(),
            RepeatMode::Once => false,
            RepeatMode::Loop => true,
        }
    }

    /// Resolves clamped inclusive `(start_idx, end_idx)` bounds within `0..frame_count`.
    pub fn frame_bounds(self, frame_count: usize) -> (usize, usize) {
        let last = frame_count.saturating_sub(1);
        if last == 0 {
            return (0, 0);
        }
        let s = if self.start_frame.is_finite() {
            self.start_frame.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let e = if self.end_frame.is_finite() {
            self.end_frame.clamp(s, 1.0)
        } else {
            1.0
        };
        let lo = (s * last as f32).round() as usize;
        let hi = (e * last as f32).round() as usize;
        (lo.min(last), hi.max(lo).min(last))
    }

    /// Computes effective pass duration in seconds scaled by clipped frame span and speed.
    pub fn effective_duration_secs(self, spec: AnimationSpec) -> f32 {
        let base_secs = (spec.duration_ms() / 1000.0).max(0.05);
        let last = spec.frame_count.saturating_sub(1).max(1);
        let (lo, hi) = self.frame_bounds(spec.frame_count);
        let span_ratio = ((hi.saturating_sub(lo)).max(1) as f32 / last as f32).clamp(0.05, 1.0);
        (base_secs * span_ratio / self.clamped_speed()).max(0.05)
    }
}

/// Computes a proportional reverse-playback duration when deactivating an icon mid-cycle.
///
/// Rewinds at natural 1× speed for short progressions and caps long cycles at `max_secs`
/// so leaving a long looping icon settles promptly without snapping.
#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
fn reverse_duration_secs(from_pos: f32, full_span_secs: f32, max_secs: f32) -> f32 {
    let cap = max_secs.max(0.06);
    (from_pos.clamp(0.0, 1.0) * full_span_secs.max(0.05)).clamp(0.06, cap)
}

/// Maps normalized reverse progress (`0.0..=1.0`) from `from_pos` back toward rest (`None`).
#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
fn reverse_frame_index(from_pos: f32, progress: f32, max_index: usize) -> Option<usize> {
    let t = progress.clamp(0.0, 1.0);
    if t >= 1.0 {
        return None;
    }
    let pos = (from_pos.clamp(0.0, 1.0) * (1.0 - t)).clamp(0.0, 1.0);
    Some(((pos * max_index as f32).round() as usize).min(max_index))
}

/// Supersampling multiplier applied on Web (`wasm32`) to `<img>`-backed SVGs
/// containing `<mask>` or `<filter>` so WebKit allocates offscreen compositing buffers
/// at 4× CSS size (sharp on 2×–3× Retina). Native targets draw pure vector `svg(...)` directly.
#[cfg(all(feature = "nsh", target_arch = "wasm32"))]
const RASTER_SUPERSAMPLE: f32 = 4.0;

/// Pure-vector 2× supersampling multiplier applied on Web (`wasm32`) to ordinary `<img>`-backed
/// SVGs paired with GPU layer promotion (`[data-testid="nsh-aa-svg"] { will-change: transform }`)
/// so Chrome Skia Graphite downsamples curved `<path>` edges smoothly instead of 4× MSAA.
#[cfg(all(feature = "nsh", target_arch = "wasm32"))]
const VECTOR_AA_SUPERSAMPLE: f32 = 2.0;

/// Shared DOM `data-testid` hook used by Web stylesheets to promote supersampled SVG layers.
#[cfg(all(feature = "nsh", target_arch = "wasm32"))]
pub const WEB_AA_SVG_TEST_ID: &str = "nsh-aa-svg";

#[cfg(feature = "nsh")]
struct FrameBank {
    frames: Vec<ImageSrc>,
    bleed: f32,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    supersample: bool,
}

#[cfg(feature = "nsh")]
fn static_svg_fallback_view(initial: ImageSrc, supersample: bool) -> View {
    #[cfg(target_arch = "wasm32")]
    {
        let factor = if supersample {
            RASTER_SUPERSAMPLE
        } else {
            VECTOR_AA_SUPERSAMPLE
        };
        let off = 0.5 - factor * 0.5;
        let icon = svg(initial)
            .absolute()
            .accessible(false)
            .test_id(WEB_AA_SVG_TEST_ID)
            .top(relative(off))
            .left(relative(off))
            .size(relative(factor))
            .scale(1.0 / factor);
        view().size(px(24.0)).relative().accessible(false).child(icon)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if supersample {
            view().size(px(24.0)).relative().accessible(false).child(
                image(initial)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(nsh_core::ResizeMode::Contain)
                    .fade_duration(0.0)
                    .accessible(false),
            )
        } else {
            view()
                .size(px(24.0))
                .relative()
                .accessible(false)
                .child(svg(initial).absolute().inset_0().size_full().accessible(false))
        }
    }
}

#[cfg(all(feature = "nsh", not(target_arch = "wasm32")))]
fn double_buffered_view(
    initial: ImageSrc,
    initial_supersample: bool,
    frames: std::rc::Rc<std::cell::OnceCell<FrameBank>>,
    frame_index: Signal<Option<usize>>,
) -> View {
    if initial_supersample {
        return double_buffered_native_image_view(initial, frames, frame_index);
    }
    // On native targets without `<filter>`/`<mask>`, `nsh_core::svg` parses inline vector markup
    // synchronously on frame 1 and draws pure vector commands directly at device pixels.
    let initial_for_src = initial.clone();
    let frames_for_src = frames.clone();
    let frames_for_style = frames;
    view()
        .size(px(24.0))
        .relative()
        .accessible(false)
        .child(
            svg(move || match frame_index.get() {
                None => initial_for_src.clone(),
                Some(index) => match frames_for_src.get() {
                    Some(bank) if !bank.frames.is_empty() => {
                        bank.frames[index.min(bank.frames.len() - 1)].clone()
                    }
                    _ => initial_for_src.clone(),
                },
            })
            .absolute()
            .accessible(false)
            .style_with(move |s| {
                let b = match frame_index.get() {
                    None => 0.0_f32,
                    Some(_) => frames_for_style.get().map_or(0.0_f32, |bank| bank.bleed),
                };
                if b > 0.0 {
                    s.top(relative(-b))
                        .left(relative(-b))
                        .size(relative(1.0 + 2.0 * b))
                } else {
                    s.top(px(0.0)).left(px(0.0)).size(relative(1.0))
                }
            }),
        )
}

/// Flicker-free double-buffered `image(...)` player for native targets when an SVG
/// uses `<filter>` or `<mask>` (which `nsh_core::svg::drawing` skips, whereas
/// `nsh_core::image` rasterizes through `resvg` with full SVG filter/mask fidelity).
#[cfg(all(feature = "nsh", not(target_arch = "wasm32")))]
fn double_buffered_native_image_view(
    initial: ImageSrc,
    frames: std::rc::Rc<std::cell::OnceCell<FrameBank>>,
    frame_index: Signal<Option<usize>>,
) -> View {
    use std::{cell::Cell, rc::Rc};

    let sources = [signal(initial.clone()), signal(initial.clone())];
    let slot_bleed = [signal(0.0_f32), signal(0.0_f32)];
    let front = signal(0_usize);
    let pending = signal(None::<usize>);
    let shown = Rc::new(Cell::new(None::<usize>));
    let requested = Rc::new(Cell::new(None::<usize>));
    let ready = Rc::new([Cell::new(false), Cell::new(false)]);
    let ready_for_draw = ready.clone();
    let shown_for_draw = shown.clone();
    let requested_for_draw = requested.clone();

    effect(move || {
        let frame = frame_index.get();
        if pending.get().is_some() || frame == shown_for_draw.get() {
            return;
        }
        let (target_slot, source, target_bleed) = match frame {
            None => (None, initial.clone(), 0.0_f32),
            Some(index) => {
                let Some(bank) = frames.get() else {
                    return;
                };
                if bank.frames.is_empty() {
                    return;
                }
                let clamped = index.min(bank.frames.len() - 1);
                if shown_for_draw.get() == Some(clamped) {
                    return;
                }
                (Some(clamped), bank.frames[clamped].clone(), bank.bleed)
            }
        };
        let cur_front = front.get();
        let back = 1 - cur_front;
        if untracked(|| {
            sources[cur_front].get() == source
                && (slot_bleed[cur_front].get() - target_bleed).abs() < 1e-4
        }) {
            shown_for_draw.set(target_slot);
            return;
        }
        let same = untracked(|| {
            sources[back].get() == source && (slot_bleed[back].get() - target_bleed).abs() < 1e-4
        });
        if same && ready_for_draw[back].get() {
            shown_for_draw.set(target_slot);
            front.set(back);
            return;
        }
        if !same {
            ready_for_draw[back].set(false);
        }
        requested_for_draw.set(target_slot);
        batch(|| {
            pending.set(Some(back));
            slot_bleed[back].set(target_bleed);
            sources[back].set(source);
        });
    });

    let mut container = view().size(px(24.0)).relative().accessible(false);
    for (slot, source) in sources.into_iter().enumerate() {
        let shown = shown.clone();
        let requested = requested.clone();
        let ready = ready.clone();
        container = container.child(
            image(source)
                .absolute()
                .object_fit(nsh_core::ResizeMode::Contain)
                .accessible(false)
                .fade_duration(0.0)
                .style_with(move |s| {
                    let b = slot_bleed[slot].get();
                    let s = s.opacity(if front.get() == slot { 1.0 } else { 0.0 });
                    if b > 0.0 {
                        s.top(relative(-b))
                            .left(relative(-b))
                            .size(relative(1.0 + 2.0 * b))
                    } else {
                        s.top(px(0.0)).left(px(0.0)).size(relative(1.0))
                    }
                })
                .on_load(move |_: &Size<DevicePixels>| {
                    ready[slot].set(true);
                    if pending.get() == Some(slot) {
                        shown.set(requested.get());
                        batch(|| {
                            front.set(slot);
                            pending.set(None);
                        });
                    }
                }),
        );
    }
    container
}

#[cfg(all(feature = "nsh", target_arch = "wasm32"))]
fn double_buffered_view(
    initial: ImageSrc,
    initial_supersample: bool,
    frames: std::rc::Rc<std::cell::OnceCell<FrameBank>>,
    frame_index: Signal<Option<usize>>,
) -> View {
    use std::{cell::Cell, rc::Rc};

    let sources = [signal(initial.clone()), signal(initial.clone())];
    let slot_bleed = [signal(0.0_f32), signal(0.0_f32)];
    let slot_supersample = [signal(initial_supersample), signal(initial_supersample)];
    let front = signal(0_usize);
    let pending = signal(None::<usize>);
    let shown = Rc::new(Cell::new(None::<usize>));
    let requested = Rc::new(Cell::new(None::<usize>));
    let ready = Rc::new([Cell::new(false), Cell::new(false)]);
    let ready_for_draw = ready.clone();
    let shown_for_draw = shown.clone();
    let requested_for_draw = requested.clone();

    effect(move || {
        let frame = frame_index.get();
        if pending.get().is_some() || frame == shown_for_draw.get() {
            return;
        }
        let (target_slot, source, target_bleed, target_supersample) = match frame {
            None => (None, initial.clone(), 0.0_f32, initial_supersample),
            Some(index) => {
                let Some(bank) = frames.get() else {
                    return;
                };
                if bank.frames.is_empty() {
                    return;
                }
                let clamped = index.min(bank.frames.len() - 1);
                if shown_for_draw.get() == Some(clamped) {
                    return;
                }
                (Some(clamped), bank.frames[clamped].clone(), bank.bleed, bank.supersample)
            }
        };
        let cur_front = front.get();
        let back = 1 - cur_front;
        if untracked(|| {
            sources[cur_front].get() == source
                && (slot_bleed[cur_front].get() - target_bleed).abs() < 1e-4
                && slot_supersample[cur_front].get() == target_supersample
        }) {
            shown_for_draw.set(target_slot);
            return;
        }
        let same = untracked(|| {
            sources[back].get() == source
                && (slot_bleed[back].get() - target_bleed).abs() < 1e-4
                && slot_supersample[back].get() == target_supersample
        });
        if same && ready_for_draw[back].get() {
            shown_for_draw.set(target_slot);
            front.set(back);
            return;
        }
        if !same {
            ready_for_draw[back].set(false);
        }
        requested_for_draw.set(target_slot);
        batch(|| {
            pending.set(Some(back));
            slot_bleed[back].set(target_bleed);
            slot_supersample[back].set(target_supersample);
            sources[back].set(source);
        });
    });

    let mut container = view().size(px(24.0)).relative().accessible(false);
    for (slot, source) in sources.into_iter().enumerate() {
        let shown = shown.clone();
        let requested = requested.clone();
        let ready = ready.clone();
        container = container.child(
            image(source)
                .test_id(WEB_AA_SVG_TEST_ID)
                .absolute()
                .object_fit(nsh_core::ResizeMode::Contain)
                .accessible(false)
                .fade_duration(0.0)
                .style_with(move |s| {
                    let b = slot_bleed[slot].get();
                    let ss = slot_supersample[slot].get();
                    let s = s.opacity(if front.get() == slot { 1.0 } else { 0.0 });
                    let factor = if ss {
                        RASTER_SUPERSAMPLE
                    } else {
                        VECTOR_AA_SUPERSAMPLE
                    };
                    let box_rel = (1.0 + 2.0 * b) * factor;
                    let off_rel = 0.5 - box_rel * 0.5;
                    s.top(relative(off_rel))
                        .left(relative(off_rel))
                        .size(relative(box_rel))
                        .scale(1.0 / factor)
                })
                .on_load(move |_: &Size<DevicePixels>| {
                    ready[slot].set(true);
                    if pending.get() == Some(slot) {
                        shown.set(requested.get());
                        batch(|| {
                            front.set(slot);
                            pending.set(None);
                        });
                    }
                }),
        );
    }
    container
}

#[cfg(feature = "nsh")]
fn attach_hover_triggers(
    hovered: Signal<bool>,
    focused: Signal<bool>,
    pressed: Signal<bool>,
    target: View,
) -> View {
    target
        .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
        .on_mouse_leave(move |_: &MouseEvent| hovered.set(false))
        .on_focus(move || focused.set(true))
        .on_blur(move || focused.set(false))
        .on_press_down(move || pressed.set(true))
        .on_press_up(move || pressed.set(false))
}

/// Applies optional standalone image accessibility metadata to an animated view container.
#[cfg(feature = "nsh")]
pub fn apply_view_accessibility(el: View, label: Option<SharedString>) -> View {
    if let Some(text) = label {
        el.accessible(true)
            .role(AccessibilityRole::Image)
            .label(text)
    } else {
        el.accessibility_elements_hidden(true)
    }
}

/// Plays a lazily-generated frame sequence inside a flicker-free double-buffered view.
///
/// Respects the system's `reduce_motion()` setting: reversible icons jump cleanly to
/// their end pose, while one-shot and looping icons remain at rest.
#[cfg(feature = "nsh")]
pub fn animated_frames(
    initial: ImageSrc,
    spec: AnimationSpec,
    build_frames: impl Fn() -> Vec<ImageSrc> + 'static,
    active: impl IntoReactive<bool>,
) -> View {
    animated_frames_with_raster(initial, false, spec, build_frames, active)
}

/// Like [`animated_frames`], but explicitly marks whether the SVG frames require
/// raster rendering (`<filter>` / `<mask>`) via `resvg` on native and 4× supersampling on Web.
#[cfg(feature = "nsh")]
pub fn animated_frames_with_raster(
    initial: ImageSrc,
    raster: bool,
    spec: AnimationSpec,
    build_frames: impl Fn() -> Vec<ImageSrc> + 'static,
    active: impl IntoReactive<bool>,
) -> View {
    animated_frame_bank(
        initial,
        raster,
        spec,
        move || FrameBank {
            frames: build_frames(),
            bleed: 0.0,
            supersample: raster,
        },
        active,
    )
}

#[cfg(feature = "nsh")]
fn animated_frame_bank(
    initial: ImageSrc,
    initial_supersample: bool,
    spec: AnimationSpec,
    build_frames: impl Fn() -> FrameBank + 'static,
    active: impl IntoReactive<bool>,
) -> View {
    use std::{
        cell::{Cell, OnceCell},
        rc::Rc,
    };

    let active = active.into_reactive();
    let position = signal(0.0_f32);
    let frame_index = signal(None::<usize>);
    let task = stored(None::<Spawned<()>>);
    let generation = Rc::new(Cell::new(0_u64));
    let frames = Rc::new(OnceCell::<FrameBank>::new());
    let prepare = frames.clone();
    let max_index = spec.frame_count.saturating_sub(1).max(1);
    let max_f32 = max_index as f32;

    effect(move || {
        let on = active.get();
        let reduced = reduce_motion();
        if let Some(prev) = task.replace(None) {
            prev.cancel();
        }
        let gen_id = generation.get().wrapping_add(1);
        generation.set(gen_id);
        let gen_check = generation.clone();

        match spec.mode {
            PlaybackMode::Reversible {
                forward_ms,
                reverse_ms,
                forward_easing,
                reverse_easing,
            } => {
                let target = if on { 1.0 } else { 0.0 };
                let from = untracked(|| position.get());
                if from == target {
                    if target == 0.0 {
                        frame_index.set(None);
                    }
                    return;
                }
                prepare.get_or_init(&build_frames);
                if reduced {
                    position.set(target);
                    frame_index.set(if target <= 0.0 {
                        None
                    } else {
                        Some((target.clamp(0.0, 1.0) * max_f32).round() as usize)
                    });
                    return;
                }
                let duration_secs = ((if on { forward_ms } else { reverse_ms }) / 1000.0).max(0.05);
                let easing = if on { forward_easing } else { reverse_easing };
                let handle = spawn(async move {
                    let start = nsh_core::time::now();
                    loop {
                        let now = next_frame().await;
                        if gen_check.get() != gen_id {
                            break;
                        }
                        let elapsed = now.saturating_duration_since(start).as_secs_f32();
                        let time = (elapsed / duration_secs).min(1.0);
                        let pos = from + (target - from) * easing.evaluate(time);
                        position.set(pos);
                        if time >= 1.0 && target <= 0.0 {
                            frame_index.set(None);
                            break;
                        }
                        frame_index.set(Some((pos.clamp(0.0, 1.0) * max_f32).round() as usize));
                        if time >= 1.0 {
                            break;
                        }
                    }
                });
                task.replace(Some(handle));
            }
            PlaybackMode::Phased {
                forward_ms,
                reverse_ms,
                forward_count,
            } => {
                let fwd_last = forward_count.saturating_sub(1).max(1);
                let has_return = spec.frame_count > forward_count;
                if on {
                    prepare.get_or_init(&build_frames);
                    position.set(1.0);
                    if reduced {
                        frame_index.set(Some(fwd_last));
                        return;
                    }
                    let span_secs = (forward_ms / 1000.0).max(0.05);
                    let fwd_f32 = fwd_last as f32;
                    let handle = spawn(async move {
                        let start = nsh_core::time::now();
                        loop {
                            let now = next_frame().await;
                            if gen_check.get() != gen_id {
                                break;
                            }
                            let elapsed = now.saturating_duration_since(start).as_secs_f32();
                            let phase = (elapsed / span_secs).min(1.0);
                            frame_index
                                .set(Some(((phase * fwd_f32).round() as usize).min(fwd_last)));
                            if phase >= 1.0 {
                                break;
                            }
                        }
                    });
                    task.replace(Some(handle));
                } else {
                    if untracked(|| position.get()) <= 0.0 {
                        frame_index.set(None);
                        return;
                    }
                    position.set(0.0);
                    if reduced || !has_return {
                        frame_index.set(None);
                        return;
                    }
                    prepare.get_or_init(&build_frames);
                    let ret_start = forward_count;
                    let ret_span = spec.frame_count.saturating_sub(forward_count).saturating_sub(1);
                    let ret_f32 = ret_span as f32;
                    let span_secs = (reverse_ms / 1000.0).max(0.05);
                    let handle = spawn(async move {
                        let start = nsh_core::time::now();
                        loop {
                            let now = next_frame().await;
                            if gen_check.get() != gen_id {
                                break;
                            }
                            let elapsed = now.saturating_duration_since(start).as_secs_f32();
                            let phase = (elapsed / span_secs).min(1.0);
                            if phase >= 1.0 {
                                frame_index.set(None);
                                break;
                            }
                            let idx = ret_start + ((phase * ret_f32).round() as usize).min(ret_span);
                            frame_index.set(Some(idx));
                        }
                    });
                    task.replace(Some(handle));
                }
            }
            PlaybackMode::OneShot {
                duration_ms,
                reset_on_end,
            } => {
                let from = untracked(|| position.get()).clamp(0.0, 1.0);
                let span_secs = (duration_ms / 1000.0).max(0.05);
                if reduced {
                    position.set(0.0);
                    frame_index.set(None);
                    return;
                }
                if on {
                    if from >= 1.0 && !reset_on_end {
                        frame_index.set(Some(max_index));
                        return;
                    }
                    prepare.get_or_init(&build_frames);
                    let start_pos = if from >= 1.0 { 0.0 } else { from };
                    let rem_secs = ((1.0 - start_pos) * span_secs).max(0.05);
                    let handle = spawn(async move {
                        let start = nsh_core::time::now();
                        loop {
                            let now = next_frame().await;
                            if gen_check.get() != gen_id {
                                break;
                            }
                            let elapsed = now.saturating_duration_since(start).as_secs_f32();
                            let t = (elapsed / rem_secs).min(1.0);
                            let pos = start_pos + (1.0 - start_pos) * t;
                            position.set(pos);
                            frame_index
                                .set(Some(((pos * max_f32).round() as usize).min(max_index)));
                            if t >= 1.0 {
                                if reset_on_end {
                                    position.set(0.0);
                                    frame_index.set(None);
                                }
                                break;
                            }
                        }
                    });
                    task.replace(Some(handle));
                } else {
                    if from <= 0.001 {
                        position.set(0.0);
                        frame_index.set(None);
                        return;
                    }
                    prepare.get_or_init(&build_frames);
                    let rev_secs = reverse_duration_secs(from, span_secs, span_secs.min(1.2));
                    let handle = spawn(async move {
                        let start = nsh_core::time::now();
                        loop {
                            let now = next_frame().await;
                            if gen_check.get() != gen_id {
                                break;
                            }
                            let elapsed = now.saturating_duration_since(start).as_secs_f32();
                            let t = (elapsed / rev_secs).min(1.0);
                            let pos = (from * (1.0 - t)).clamp(0.0, 1.0);
                            position.set(pos);
                            let next = reverse_frame_index(from, t, max_index);
                            frame_index.set(next);
                            if next.is_none() {
                                position.set(0.0);
                                break;
                            }
                        }
                    });
                    task.replace(Some(handle));
                }
            }
            PlaybackMode::Loop { duration_ms } => {
                let from = untracked(|| position.get()).clamp(0.0, 1.0);
                let span_secs = (duration_ms / 1000.0).max(0.05);
                if reduced {
                    position.set(0.0);
                    frame_index.set(None);
                    return;
                }
                if on {
                    prepare.get_or_init(&build_frames);
                    let handle = spawn(async move {
                        let start = nsh_core::time::now();
                        loop {
                            let now = next_frame().await;
                            if gen_check.get() != gen_id {
                                break;
                            }
                            let elapsed = now.saturating_duration_since(start).as_secs_f32();
                            let phase = (from + elapsed / span_secs) % 1.0;
                            position.set(phase);
                            frame_index
                                .set(Some(((phase * max_f32).round() as usize).min(max_index)));
                        }
                    });
                    task.replace(Some(handle));
                } else {
                    if from <= 0.001 {
                        position.set(0.0);
                        frame_index.set(None);
                        return;
                    }
                    prepare.get_or_init(&build_frames);
                    let rev_secs = reverse_duration_secs(from, span_secs, 0.6);
                    let handle = spawn(async move {
                        let start = nsh_core::time::now();
                        loop {
                            let now = next_frame().await;
                            if gen_check.get() != gen_id {
                                break;
                            }
                            let elapsed = now.saturating_duration_since(start).as_secs_f32();
                            let t = (elapsed / rev_secs).min(1.0);
                            let pos = (from * (1.0 - t)).clamp(0.0, 1.0);
                            position.set(pos);
                            let next = reverse_frame_index(from, t, max_index);
                            frame_index.set(next);
                            if next.is_none() {
                                position.set(0.0);
                                break;
                            }
                        }
                    });
                    task.replace(Some(handle));
                }
            }
            PlaybackMode::IntroLoop {
                intro_ms,
                loop_ms,
                intro_frames,
            } => {
                let from = untracked(|| position.get()).clamp(0.0, 1.0);
                if reduced {
                    position.set(0.0);
                    frame_index.set(None);
                    return;
                }
                let intro_secs = (intro_ms / 1000.0).max(0.05);
                let loop_secs = (loop_ms / 1000.0).max(0.05);
                if on {
                    prepare.get_or_init(&build_frames);
                    let intro_end = intro_frames.min(max_index);
                    let loop_start = intro_end;
                    let loop_count = (max_index + 1).saturating_sub(loop_start).max(1);
                    let start_frame = (from * max_f32).round() as usize;
                    let elapsed_offset = if start_frame < intro_end && intro_end > 0 {
                        (start_frame as f32 / intro_end as f32) * intro_secs
                    } else {
                        intro_secs
                            + (start_frame.saturating_sub(loop_start) as f32 / loop_count as f32)
                                * loop_secs
                    };
                    let handle = spawn(async move {
                        let start = nsh_core::time::now();
                        loop {
                            let now = next_frame().await;
                            if gen_check.get() != gen_id {
                                break;
                            }
                            let elapsed =
                                elapsed_offset + now.saturating_duration_since(start).as_secs_f32();
                            let idx = if elapsed < intro_secs && intro_end > 0 {
                                let phase = (elapsed / intro_secs).clamp(0.0, 1.0);
                                ((phase * intro_end as f32).floor() as usize).min(intro_end - 1)
                            } else {
                                let loop_elapsed = (elapsed - intro_secs).max(0.0);
                                let phase = (loop_elapsed % loop_secs) / loop_secs;
                                loop_start
                                    + ((phase * loop_count as f32).floor() as usize)
                                        .min(loop_count - 1)
                            };
                            let clamped = idx.min(max_index);
                            position.set(clamped as f32 / max_f32);
                            frame_index.set(Some(clamped));
                        }
                    });
                    task.replace(Some(handle));
                } else {
                    if from <= 0.001 {
                        position.set(0.0);
                        frame_index.set(None);
                        return;
                    }
                    prepare.get_or_init(&build_frames);
                    let rev_secs = reverse_duration_secs(from, intro_secs + loop_secs, 0.6);
                    let handle = spawn(async move {
                        let start = nsh_core::time::now();
                        loop {
                            let now = next_frame().await;
                            if gen_check.get() != gen_id {
                                break;
                            }
                            let elapsed = now.saturating_duration_since(start).as_secs_f32();
                            let t = (elapsed / rev_secs).min(1.0);
                            let pos = (from * (1.0 - t)).clamp(0.0, 1.0);
                            position.set(pos);
                            let next = reverse_frame_index(from, t, max_index);
                            frame_index.set(next);
                            if next.is_none() {
                                position.set(0.0);
                                break;
                            }
                        }
                    });
                    task.replace(Some(handle));
                }
            }
        }
    });

    double_buffered_view(initial, initial_supersample, frames, frame_index)
}

/// Plays a lazily-generated frame sequence driven by a monotonic replay counter.
///
/// - `play_seq == 0`: stops playback and displays `initial`.
/// - `play_seq > 0`: cancels any prior run and plays one complete cycle cleanly
///   (`OneShot` plays once, `Reversible` plays forward → brief dwell → reverse
///   in one coroutine, `Loop` repeats continuously until `play_seq` becomes `0`).
#[cfg(feature = "nsh")]
pub fn replay_frames(
    initial: ImageSrc,
    spec: AnimationSpec,
    build_frames: impl Fn() -> Vec<ImageSrc> + 'static,
    play_seq: impl IntoReactive<u64>,
) -> View {
    replay_frame_bank(
        initial,
        false,
        spec,
        move || FrameBank {
            frames: build_frames(),
            bleed: 0.0,
            supersample: false,
        },
        play_seq,
    )
}

#[cfg(feature = "nsh")]
fn replay_frame_bank(
    initial: ImageSrc,
    initial_supersample: bool,
    spec: AnimationSpec,
    build_frames: impl Fn() -> FrameBank + 'static,
    play_seq: impl IntoReactive<u64>,
) -> View {
    use std::{
        cell::{Cell, OnceCell},
        rc::Rc,
    };

    let play_seq = play_seq.into_reactive();
    let frame_index = signal(None::<usize>);
    let task = stored(None::<Spawned<()>>);
    let generation = Rc::new(Cell::new(0_u64));
    let frames = Rc::new(OnceCell::<FrameBank>::new());
    let prepare = frames.clone();
    let max_index = spec.frame_count.saturating_sub(1).max(1);
    let max_f32 = max_index as f32;

    effect(move || {
        let seq = play_seq.get();
        let reduced = reduce_motion();
        if let Some(prev) = task.replace(None) {
            prev.cancel();
        }
        let gen_id = generation.get().wrapping_add(1);
        generation.set(gen_id);
        let gen_check = generation.clone();

        if seq == 0 || reduced {
            frame_index.set(None);
            return;
        }

        prepare.get_or_init(&build_frames);

        match spec.mode {
            PlaybackMode::Reversible {
                forward_ms,
                reverse_ms,
                forward_easing,
                reverse_easing,
            } => {
                let fwd_secs = (forward_ms / 1000.0).max(0.05);
                let rev_secs = (reverse_ms / 1000.0).max(0.05);
                let dwell_secs = 0.14_f32;
                let total_secs = fwd_secs + dwell_secs + rev_secs;
                let handle = spawn(async move {
                    let start = nsh_core::time::now();
                    loop {
                        let now = next_frame().await;
                        if gen_check.get() != gen_id {
                            break;
                        }
                        let elapsed = now.saturating_duration_since(start).as_secs_f32();
                        if elapsed >= total_secs {
                            frame_index.set(None);
                            break;
                        }
                        let pos = if elapsed < fwd_secs {
                            forward_easing.evaluate(elapsed / fwd_secs)
                        } else if elapsed < fwd_secs + dwell_secs {
                            1.0
                        } else {
                            1.0 - reverse_easing
                                .evaluate((elapsed - fwd_secs - dwell_secs) / rev_secs)
                        };
                        frame_index
                            .set(Some(((pos.clamp(0.0, 1.0) * max_f32).round() as usize).min(max_index)));
                    }
                });
                task.replace(Some(handle));
            }
            PlaybackMode::Phased {
                forward_ms,
                reverse_ms,
                forward_count,
            } => {
                let fwd_last = forward_count.saturating_sub(1).max(1);
                let fwd_f32 = fwd_last as f32;
                let fwd_secs = (forward_ms / 1000.0).max(0.05);
                let has_return = spec.frame_count > forward_count;
                let dwell_secs = if has_return { 0.18_f32 } else { 0.0 };
                let rev_secs = if has_return {
                    (reverse_ms / 1000.0).max(0.05)
                } else {
                    0.0
                };
                let ret_start = forward_count;
                let ret_span = spec.frame_count.saturating_sub(forward_count).saturating_sub(1);
                let ret_f32 = ret_span as f32;
                let total_secs = fwd_secs + dwell_secs + rev_secs;
                let handle = spawn(async move {
                    let start = nsh_core::time::now();
                    loop {
                        let now = next_frame().await;
                        if gen_check.get() != gen_id {
                            break;
                        }
                        let elapsed = now.saturating_duration_since(start).as_secs_f32();
                        if elapsed >= total_secs {
                            frame_index.set(None);
                            break;
                        }
                        let idx = if elapsed < fwd_secs {
                            let phase = (elapsed / fwd_secs).clamp(0.0, 1.0);
                            ((phase * fwd_f32).round() as usize).min(fwd_last)
                        } else if elapsed < fwd_secs + dwell_secs {
                            fwd_last
                        } else {
                            let phase = ((elapsed - fwd_secs - dwell_secs) / rev_secs).clamp(0.0, 1.0);
                            ret_start + ((phase * ret_f32).round() as usize).min(ret_span)
                        };
                        frame_index.set(Some(idx));
                    }
                });
                task.replace(Some(handle));
            }
            PlaybackMode::OneShot {
                duration_ms,
                reset_on_end,
            } => {
                let span_secs = (duration_ms / 1000.0).max(0.05);
                let handle = spawn(async move {
                    let start = nsh_core::time::now();
                    loop {
                        let now = next_frame().await;
                        if gen_check.get() != gen_id {
                            break;
                        }
                        let elapsed = now.saturating_duration_since(start).as_secs_f32();
                        let phase = (elapsed / span_secs).min(1.0);
                        frame_index.set(Some(((phase * max_f32).round() as usize).min(max_index)));
                        if phase >= 1.0 {
                            if reset_on_end {
                                frame_index.set(None);
                            }
                            break;
                        }
                    }
                });
                task.replace(Some(handle));
            }
            PlaybackMode::Loop { duration_ms } => {
                let span_secs = (duration_ms / 1000.0).max(0.05);
                let handle = spawn(async move {
                    let start = nsh_core::time::now();
                    loop {
                        let now = next_frame().await;
                        if gen_check.get() != gen_id {
                            break;
                        }
                        let elapsed = now.saturating_duration_since(start).as_secs_f32();
                        let phase = (elapsed % span_secs) / span_secs;
                        frame_index.set(Some(((phase * max_f32).round() as usize).min(max_index)));
                    }
                });
                task.replace(Some(handle));
            }
            PlaybackMode::IntroLoop {
                intro_ms,
                loop_ms,
                intro_frames,
            } => {
                let intro_secs = (intro_ms / 1000.0).max(0.05);
                let loop_secs = (loop_ms / 1000.0).max(0.05);
                let intro_end = intro_frames.min(max_index);
                let loop_start = intro_end;
                let loop_count = (max_index + 1).saturating_sub(loop_start).max(1);
                let handle = spawn(async move {
                    let start = nsh_core::time::now();
                    loop {
                        let now = next_frame().await;
                        if gen_check.get() != gen_id {
                            break;
                        }
                        let elapsed = now.saturating_duration_since(start).as_secs_f32();
                        let idx = if elapsed < intro_secs && intro_end > 0 {
                            let phase = (elapsed / intro_secs).clamp(0.0, 1.0);
                            ((phase * intro_end as f32).floor() as usize).min(intro_end - 1)
                        } else {
                            let loop_elapsed = (elapsed - intro_secs).max(0.0);
                            let phase = (loop_elapsed % loop_secs) / loop_secs;
                            loop_start
                                + ((phase * loop_count as f32).floor() as usize)
                                    .min(loop_count - 1)
                        };
                        frame_index.set(Some(idx.min(max_index)));
                    }
                });
                task.replace(Some(handle));
            }
        }
    });

    double_buffered_view(initial, initial_supersample, frames, frame_index)
}

/// Interactive timeline player with live scrubber binding, play/pause, speed,
/// loop/trigger mode switching, and start/end frame range clipping.
#[cfg(feature = "nsh")]
pub fn scrub_frames(
    initial: ImageSrc,
    spec: AnimationSpec,
    build_frames: impl Fn() -> Vec<ImageSrc> + 'static,
    playing: Signal<bool>,
    current_frame: Signal<usize>,
    options: impl IntoReactive<PlaybackOptions>,
    play_trigger: impl IntoReactive<u64>,
) -> View {
    scrub_frames_with_raster(
        initial,
        false,
        spec,
        build_frames,
        playing,
        current_frame,
        options,
        play_trigger,
    )
}

/// Like [`scrub_frames`], explicitly specifying whether frames contain `<filter>` / `<mask>`.
#[cfg(feature = "nsh")]
#[allow(clippy::too_many_arguments)]
pub fn scrub_frames_with_raster(
    initial: ImageSrc,
    raster: bool,
    spec: AnimationSpec,
    build_frames: impl Fn() -> Vec<ImageSrc> + 'static,
    playing: Signal<bool>,
    current_frame: Signal<usize>,
    options: impl IntoReactive<PlaybackOptions>,
    play_trigger: impl IntoReactive<u64>,
) -> View {
    scrub_frame_bank(
        initial,
        raster,
        spec,
        move || FrameBank {
            frames: build_frames(),
            bleed: 0.0,
            supersample: raster,
        },
        playing,
        current_frame,
        options,
        play_trigger,
    )
}

#[cfg(feature = "nsh")]
fn scrub_frame_bank(
    initial: ImageSrc,
    initial_supersample: bool,
    spec: AnimationSpec,
    build_frames: impl Fn() -> FrameBank + 'static,
    playing: Signal<bool>,
    current_frame: Signal<usize>,
    options: impl IntoReactive<PlaybackOptions>,
    play_trigger: impl IntoReactive<u64>,
) -> View {
    use std::{
        cell::{Cell, OnceCell},
        rc::Rc,
    };

    let options = options.into_reactive();
    let play_trigger = play_trigger.into_reactive();
    let frame_index = signal(None::<usize>);
    let task = stored(None::<Spawned<()>>);
    let generation = Rc::new(Cell::new(0_u64));
    let direction = Rc::new(Cell::new(1.0_f32));
    let last_trigger = Rc::new(Cell::new(0_u64));
    let frames = Rc::new(OnceCell::<FrameBank>::new());
    let prepare = frames.clone();
    let last_idx = spec.frame_count.saturating_sub(1).max(1);

    // Sync rendered view whenever `current_frame` updates (from playback OR user scrubbing).
    let prepare_for_sync = frames.clone();
    let sync_build = Rc::new(build_frames);
    let sync_build_play = sync_build.clone();
    effect(move || {
        let idx = current_frame.get().min(last_idx);
        let reduced = reduce_motion();
        if idx == 0 && (!playing.get_untracked() || reduced) && prepare_for_sync.get().is_none() {
            frame_index.set(None);
            return;
        }
        prepare_for_sync.get_or_init(|| (sync_build)());
        frame_index.set(Some(idx));
    });

    // Advance timeline while `playing` is true, dynamically honoring speed, repeat mode, and frame bounds.
    effect(move || {
        let is_playing = playing.get();
        let trigger = play_trigger.get();
        let reduced = reduce_motion();
        if let Some(prev) = task.replace(None) {
            prev.cancel();
        }
        let gen_id = generation.get().wrapping_add(1);
        generation.set(gen_id);
        let gen_check = generation.clone();

        if reduced {
            if is_playing {
                playing.set(false);
            }
            return;
        }
        if !is_playing {
            return;
        }

        let trigger_changed = trigger != last_trigger.get();
        last_trigger.set(trigger);
        prepare.get_or_init(|| (sync_build_play)());
        let initial_opts = untracked(|| options.get());
        let (init_lo, init_hi) = initial_opts.frame_bounds(spec.frame_count);
        let mut start_pos = untracked(|| current_frame.get()).min(last_idx);
        let loops_initially = initial_opts.effective_loops(spec);
        let is_reversible = matches!(spec.mode, PlaybackMode::Reversible { .. });
        let out_of_range = start_pos < init_lo || start_pos > init_hi;
        let at_terminal_end = !loops_initially
            && ((is_reversible && start_pos <= init_lo && direction.get() < 0.0)
                || (!is_reversible && start_pos >= init_hi));
        if out_of_range || at_terminal_end {
            start_pos = init_lo;
            direction.set(1.0);
            current_frame.set(start_pos);
        } else if start_pos <= init_lo || (trigger_changed && start_pos >= init_hi && !is_reversible) {
            direction.set(1.0);
        }

        let dir_cell = direction.clone();
        let options_for_task = options.clone();
        let handle = spawn(async move {
            let mut prev_time = nsh_core::time::now();
            let mut pos = start_pos as f32;
            let mut dir = dir_cell.get();
            let mut dwell_remaining = 0.0_f32;
            let mut rev_phase = if let PlaybackMode::Reversible { .. } = spec.mode {
                let span = (init_hi.saturating_sub(init_lo)).max(1) as f32;
                ((pos - init_lo as f32) / span).clamp(0.0, 1.0)
            } else {
                0.0
            };

            loop {
                let now = next_frame().await;
                if gen_check.get() != gen_id {
                    break;
                }
                let dt = now.saturating_duration_since(prev_time).as_secs_f32().min(0.1);
                prev_time = now;

                let opts = untracked(|| options_for_task.get());
                let (lo, hi) = opts.frame_bounds(spec.frame_count);
                let lo_f = lo as f32;
                let hi_f = hi as f32;
                let loops = opts.effective_loops(spec);
                let speed = opts.clamped_speed();

                if lo >= hi {
                    current_frame.set(lo);
                    if !loops {
                        playing.set(false);
                        break;
                    }
                    continue;
                }

                if dwell_remaining > 0.0 {
                    dwell_remaining = (dwell_remaining - dt).max(0.0);
                    continue;
                }

                match spec.mode {
                    PlaybackMode::Reversible {
                        forward_ms,
                        reverse_ms,
                        forward_easing,
                        reverse_easing,
                    } => {
                        let span_ratio = ((hi - lo) as f32 / last_idx as f32).clamp(0.05, 1.0);
                        let fwd_secs = ((forward_ms / 1000.0).max(0.05) * span_ratio / speed).max(0.03);
                        let rev_secs = ((reverse_ms / 1000.0).max(0.05) * span_ratio / speed).max(0.03);
                        if dir > 0.0 {
                            rev_phase = (rev_phase + dt / fwd_secs).min(1.0);
                            let eased = forward_easing.evaluate(rev_phase);
                            pos = lo_f + eased * (hi_f - lo_f);
                            if rev_phase >= 1.0 {
                                pos = hi_f;
                                current_frame.set(hi);
                                dir = -1.0;
                                dir_cell.set(dir);
                                dwell_remaining = (0.14 / speed).clamp(0.03, 0.25);
                                continue;
                            }
                        } else {
                            rev_phase = (rev_phase - dt / rev_secs).max(0.0);
                            let eased = 1.0 - reverse_easing.evaluate(1.0 - rev_phase);
                            pos = lo_f + eased * (hi_f - lo_f);
                            if rev_phase <= 0.0 {
                                pos = lo_f;
                                current_frame.set(lo);
                                dir = 1.0;
                                dir_cell.set(dir);
                                if loops {
                                    dwell_remaining = (0.12 / speed).clamp(0.03, 0.25);
                                    continue;
                                } else {
                                    playing.set(false);
                                    break;
                                }
                            }
                        }
                    }
                    PlaybackMode::Phased {
                        forward_ms,
                        reverse_ms,
                        forward_count,
                    } => {
                        let fwd_last = forward_count.saturating_sub(1).max(1) as f32;
                        let rev_frames = spec.frame_count.saturating_sub(forward_count).max(1) as f32;
                        let fps = if pos < fwd_last {
                            (fwd_last / (forward_ms / 1000.0).max(0.05)) * speed
                        } else {
                            (rev_frames / (reverse_ms / 1000.0).max(0.05)) * speed
                        };
                        pos += dt * fps;
                        if pos >= hi_f {
                            if loops {
                                let span = (hi_f - lo_f).max(1.0);
                                pos = lo_f + ((pos - lo_f) % span);
                            } else {
                                current_frame.set(hi);
                                playing.set(false);
                                break;
                            }
                        }
                    }
                    PlaybackMode::IntroLoop {
                        intro_ms,
                        loop_ms,
                        intro_frames,
                    } => {
                        let intro_end_f = intro_frames.min(spec.frame_count.saturating_sub(1)) as f32;
                        let loop_frames = spec.frame_count.saturating_sub(intro_frames).max(1) as f32;
                        let fps = if pos < intro_end_f && intro_frames > 0 {
                            (intro_frames as f32 / (intro_ms / 1000.0).max(0.05)) * speed
                        } else {
                            (loop_frames / (loop_ms / 1000.0).max(0.05)) * speed
                        };
                        pos += dt * fps;
                        if pos >= hi_f {
                            if loops {
                                let loop_lo = lo.max(intro_frames);
                                let wrap_lo = if loop_lo < hi { loop_lo as f32 } else { lo_f };
                                let span = (hi_f - wrap_lo).max(1.0);
                                pos = wrap_lo + ((pos - wrap_lo) % span);
                            } else {
                                current_frame.set(hi);
                                playing.set(false);
                                break;
                            }
                        }
                    }
                    PlaybackMode::OneShot { .. } | PlaybackMode::Loop { .. } => {
                        let base_secs = (spec.duration_ms() / 1000.0).max(0.05);
                        let frames_per_sec = (last_idx as f32 / base_secs) * speed;
                        pos += dt * frames_per_sec;
                        if pos >= hi_f {
                            if loops {
                                let span = (hi_f - lo_f).max(1.0);
                                pos = lo_f + ((pos - lo_f) % span);
                            } else {
                                current_frame.set(hi);
                                playing.set(false);
                                break;
                            }
                        }
                    }
                }

                let idx = (pos.clamp(lo_f, hi_f).round() as usize).clamp(lo, hi);
                if untracked(|| current_frame.get()) != idx {
                    current_frame.set(idx);
                }
            }
        });
        task.replace(Some(handle));
    });

    double_buffered_view(initial, initial_supersample, frames, frame_index)
}

/// Animates an SVG document with custom [`PlaybackOptions`] (repeat mode, speed, frame range).
#[cfg(feature = "nsh")]
pub fn animated_svg_with(
    raw_svg: String,
    static_svg: String,
    color: Option<Rgb>,
    playback: PlaybackOptions,
    active: impl IntoReactive<bool>,
) -> View {
    let initial_markup = match color {
        Some(rgb) => crate::svg::recolor_adaptive(&static_svg, rgb),
        None => static_svg,
    };
    let initial_supersample = crate::svg::needs_raster_supersample(&initial_markup);
    let anim_supersample = crate::svg::needs_raster_supersample(&raw_svg);
    let initial = crate::nsh::svg_image_src(&initial_markup);
    let Some(mut spec) = svg_anim::inspect_svg_animation(&raw_svg) else {
        return static_svg_fallback_view(initial, initial_supersample);
    };
    let total_frames = spec.frame_count;
    let (lo, hi) = playback.frame_bounds(total_frames);
    let dur_ms = playback.effective_duration_secs(spec) * 1000.0;
    let clipped_count = hi.saturating_sub(lo) + 1;
    let loops = playback.effective_loops(spec);
    let speed = playback.clamped_speed();
    spec = AnimationSpec::new(
        if loops {
            match spec.mode {
                PlaybackMode::IntroLoop {
                    intro_ms,
                    loop_ms,
                    intro_frames,
                } if lo < intro_frames && hi >= intro_frames => {
                    let rem_intro = intro_frames - lo;
                    let rem_loop = (hi - intro_frames) + 1;
                    let orig_loop = total_frames.saturating_sub(intro_frames).max(1);
                    let scaled_intro = (intro_ms * (rem_intro as f32 / intro_frames.max(1) as f32) / speed).max(50.0);
                    let scaled_loop = (loop_ms * (rem_loop as f32 / orig_loop as f32) / speed).max(50.0);
                    PlaybackMode::IntroLoop {
                        intro_ms: scaled_intro,
                        loop_ms: scaled_loop,
                        intro_frames: rem_intro,
                    }
                }
                _ => PlaybackMode::Loop { duration_ms: dur_ms },
            }
        } else {
            PlaybackMode::OneShot {
                duration_ms: dur_ms,
                reset_on_end: false,
            }
        },
        clipped_count.max(2),
    );
    #[cfg(not(target_arch = "wasm32"))]
    let initial_supersample = initial_supersample || anim_supersample;
    animated_frame_bank(
        initial,
        initial_supersample,
        spec,
        move || {
            let (raw_frames, bleed) =
                svg_anim::sample_svg_frames_with_bleed(&raw_svg, total_frames, color);
            let all: Vec<ImageSrc> = raw_frames
                .into_iter()
                .map(|markup| crate::nsh::svg_image_src(&markup))
                .collect();
            let frames = if lo == 0 && hi + 1 >= all.len() {
                all
            } else {
                let end = (hi + 1).min(all.len());
                let start = lo.min(end.saturating_sub(1));
                let mut slice = all[start..end].to_vec();
                if slice.len() == 1 {
                    slice.push(slice[0].clone());
                }
                slice
            };
            FrameBank {
                frames,
                bleed,
                supersample: anim_supersample,
            }
        },
        active,
    )
}

/// Self-triggered hover/focus/press animation for any SVG document with [`PlaybackOptions`].
#[cfg(feature = "nsh")]
pub fn hover_svg_with(
    raw_svg: String,
    static_svg: String,
    color: Option<Rgb>,
    playback: PlaybackOptions,
) -> View {
    let hovered = signal(false);
    let focused = signal(false);
    let pressed = signal(false);
    attach_hover_triggers(
        hovered,
        focused,
        pressed,
        animated_svg_with(raw_svg, static_svg, color, playback, move || {
            hovered.get() || focused.get() || pressed.get()
        }),
    )
}

#[cfg(feature = "nsh")]
fn effective_icon_color(icon: Icon, color: Option<Rgb>) -> Option<Rgb> {
    if icon.is_no_derivatives() { None } else { color }
}

/// Animates a collection [`Icon`] natively with custom [`PlaybackOptions`].
#[cfg(feature = "nsh")]
pub fn animated_icon_with(
    icon: Icon,
    color: Option<Rgb>,
    playback: PlaybackOptions,
    active: impl IntoReactive<bool>,
) -> View {
    animated_svg_with(
        icon.svg(),
        icon.static_svg(),
        effective_icon_color(icon, color),
        playback,
        active,
    )
}

/// Self-triggered hover/focus/press animation for a collection [`Icon`] with [`PlaybackOptions`].
#[cfg(feature = "nsh")]
pub fn hover_icon_with(icon: Icon, color: Option<Rgb>, playback: PlaybackOptions) -> View {
    hover_svg_with(
        icon.svg(),
        icon.static_svg(),
        effective_icon_color(icon, color),
        playback,
    )
}

/// Self-triggered hover, keyboard focus, and press animation for any frame sequence.
#[cfg(feature = "nsh")]
pub fn hover_frames(
    initial: ImageSrc,
    spec: AnimationSpec,
    build_frames: impl Fn() -> Vec<ImageSrc> + 'static,
) -> View {
    hover_frames_with_raster(initial, false, spec, build_frames)
}

/// Like [`hover_frames`], explicitly specifying whether frames contain `<filter>` / `<mask>`.
#[cfg(feature = "nsh")]
pub fn hover_frames_with_raster(
    initial: ImageSrc,
    raster: bool,
    spec: AnimationSpec,
    build_frames: impl Fn() -> Vec<ImageSrc> + 'static,
) -> View {
    let hovered = signal(false);
    let focused = signal(false);
    let pressed = signal(false);
    attach_hover_triggers(
        hovered,
        focused,
        pressed,
        animated_frames_with_raster(initial, raster, spec, build_frames, move || {
            hovered.get() || focused.get() || pressed.get()
        }),
    )
}

/// Animates an SVG document containing SMIL (`<animate>` / `<animateTransform>`)
/// or CSS `@keyframes` while `active` is true, falling back to `static_svg` when static.
#[cfg(feature = "nsh")]
pub fn animated_svg(
    raw_svg: String,
    static_svg: String,
    color: Option<Rgb>,
    active: impl IntoReactive<bool>,
) -> View {
    let initial_markup = match color {
        Some(rgb) => crate::svg::recolor_adaptive(&static_svg, rgb),
        None => static_svg,
    };
    let initial_supersample = crate::svg::needs_raster_supersample(&initial_markup);
    let anim_supersample = crate::svg::needs_raster_supersample(&raw_svg);
    let initial = crate::nsh::svg_image_src(&initial_markup);
    let Some(spec) = svg_anim::inspect_svg_animation(&raw_svg) else {
        return static_svg_fallback_view(initial, initial_supersample);
    };
    #[cfg(not(target_arch = "wasm32"))]
    let initial_supersample = initial_supersample || anim_supersample;
    animated_frame_bank(
        initial,
        initial_supersample,
        spec,
        move || {
            let (raw_frames, bleed) =
                svg_anim::sample_svg_frames_with_bleed(&raw_svg, spec.frame_count, color);
            FrameBank {
                frames: raw_frames
                    .into_iter()
                    .map(|markup| crate::nsh::svg_image_src(&markup))
                    .collect(),
                bleed,
                supersample: anim_supersample,
            }
        },
        active,
    )
}

/// Plays an SMIL or CSS animated SVG document driven by a monotonic replay counter.
#[cfg(feature = "nsh")]
pub fn replay_svg(
    raw_svg: String,
    static_svg: String,
    color: Option<Rgb>,
    play_seq: impl IntoReactive<u64>,
) -> View {
    let initial_markup = match color {
        Some(rgb) => crate::svg::recolor_adaptive(&static_svg, rgb),
        None => static_svg,
    };
    let initial_supersample = crate::svg::needs_raster_supersample(&initial_markup);
    let anim_supersample = crate::svg::needs_raster_supersample(&raw_svg);
    let initial = crate::nsh::svg_image_src(&initial_markup);
    let Some(spec) = svg_anim::inspect_svg_animation(&raw_svg) else {
        return static_svg_fallback_view(initial, initial_supersample);
    };
    #[cfg(not(target_arch = "wasm32"))]
    let initial_supersample = initial_supersample || anim_supersample;
    replay_frame_bank(
        initial,
        initial_supersample,
        spec,
        move || {
            let (raw_frames, bleed) =
                svg_anim::sample_svg_frames_with_bleed(&raw_svg, spec.frame_count, color);
            FrameBank {
                frames: raw_frames
                    .into_iter()
                    .map(|markup| crate::nsh::svg_image_src(&markup))
                    .collect(),
                bleed,
                supersample: anim_supersample,
            }
        },
        play_seq,
    )
}

/// Interactive timeline player for any SMIL or CSS animated SVG document, with automatic
/// overflow-bleed alignment when animated transforms extend past the authored `viewBox`.
#[cfg(feature = "nsh")]
pub fn scrub_svg(
    raw_svg: String,
    static_svg: String,
    color: Option<Rgb>,
    playing: Signal<bool>,
    current_frame: Signal<usize>,
    options: impl IntoReactive<PlaybackOptions>,
    play_trigger: impl IntoReactive<u64>,
) -> View {
    let initial_markup = match color {
        Some(rgb) => crate::svg::recolor_adaptive(&static_svg, rgb),
        None => static_svg,
    };
    let initial_supersample = crate::svg::needs_raster_supersample(&initial_markup);
    let anim_supersample = crate::svg::needs_raster_supersample(&raw_svg);
    let initial = crate::nsh::svg_image_src(&initial_markup);
    let Some(spec) = svg_anim::inspect_svg_animation(&raw_svg) else {
        return static_svg_fallback_view(initial, initial_supersample);
    };
    #[cfg(not(target_arch = "wasm32"))]
    let initial_supersample = initial_supersample || anim_supersample;
    scrub_frame_bank(
        initial,
        initial_supersample,
        spec,
        move || {
            let (raw_frames, bleed) =
                svg_anim::sample_svg_frames_with_bleed(&raw_svg, spec.frame_count, color);
            FrameBank {
                frames: raw_frames
                    .into_iter()
                    .map(|markup| crate::nsh::svg_image_src(&markup))
                    .collect(),
                bleed,
                supersample: anim_supersample,
            }
        },
        playing,
        current_frame,
        options,
        play_trigger,
    )
}

/// Self-triggered hover/focus/press animation for any SMIL or CSS animated SVG document.
#[cfg(feature = "nsh")]
pub fn hover_svg(raw_svg: String, static_svg: String, color: Option<Rgb>) -> View {
    let hovered = signal(false);
    let focused = signal(false);
    let pressed = signal(false);
    attach_hover_triggers(
        hovered,
        focused,
        pressed,
        animated_svg(raw_svg, static_svg, color, move || {
            hovered.get() || focused.get() || pressed.get()
        }),
    )
}

/// Animates a collection [`Icon`] natively while `active` is true.
///
/// Static icons render cleanly without spawning frame timers.
#[cfg(feature = "nsh")]
pub fn animated_icon(
    icon: Icon,
    color: Option<Rgb>,
    active: impl IntoReactive<bool>,
) -> View {
    animated_svg(
        icon.svg(),
        icon.static_svg(),
        effective_icon_color(icon, color),
        active,
    )
}

/// Self-triggered hover/focus/press animation for a collection [`Icon`].
#[cfg(feature = "nsh")]
pub fn hover_icon(icon: Icon, color: Option<Rgb>) -> View {
    hover_svg(icon.svg(), icon.static_svg(), effective_icon_color(icon, color))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kubai_cubic_bezier_is_monotonic_and_bounded() {
        let curve = Easing::CubicBezier(0.22, 1.0, 0.36, 1.0);
        assert_eq!(curve.evaluate(0.0), 0.0);
        assert_eq!(curve.evaluate(1.0), 1.0);
        let mid = curve.evaluate(0.5);
        assert!(mid > 0.7 && mid < 1.0, "expected fast ease-out, got {mid}");
    }

    #[test]
    fn playback_options_clamp_bounds_speed_and_repeat_mode() {
        let loop_spec = AnimationSpec::new(PlaybackMode::Loop { duration_ms: 1000.0 }, 48);
        let once_spec = AnimationSpec::new(
            PlaybackMode::OneShot {
                duration_ms: 1000.0,
                reset_on_end: false,
            },
            48,
        );
        let def = PlaybackOptions::default();
        assert!(def.is_default());
        assert!(def.effective_loops(loop_spec));
        assert!(!def.effective_loops(once_spec));
        assert_eq!(def.frame_bounds(48), (0, 47));
        assert!((def.effective_duration_secs(loop_spec) - 1.0).abs() < 1e-4);

        let custom = PlaybackOptions {
            repeat: RepeatMode::Once,
            speed: 2.0,
            start_frame: 0.25,
            end_frame: 0.75,
        };
        assert!(!custom.is_default());
        assert!(!custom.effective_loops(loop_spec));
        assert_eq!(custom.frame_bounds(49), (12, 36));
        // Half the frames at 2x speed => 0.25s
        assert!((custom.effective_duration_secs(loop_spec) - 0.25).abs() < 0.02);

        let forced_loop = PlaybackOptions {
            repeat: RepeatMode::Loop,
            speed: 0.5,
            start_frame: 0.0,
            end_frame: 1.0,
        };
        assert!(forced_loop.effective_loops(once_spec));
        assert!((forced_loop.effective_duration_secs(once_spec) - 2.0).abs() < 1e-4);

        let non_finite = PlaybackOptions {
            repeat: RepeatMode::Auto,
            speed: f32::NAN,
            start_frame: f32::NAN,
            end_frame: f32::INFINITY,
        };
        assert_eq!(non_finite.clamped_speed(), 1.0);
        assert_eq!(non_finite.frame_bounds(36), (0, 35));
    }

    #[test]
    fn hover_leave_reverse_rewinds_monotonically_and_caps_long_cycles() {
        // Full 0.5s one-shot rewinds in 0.5s; leaving halfway rewinds in 0.25s.
        assert!((reverse_duration_secs(1.0, 0.5, 1.2) - 0.5).abs() < 1e-4);
        assert!((reverse_duration_secs(0.5, 0.5, 1.2) - 0.25).abs() < 1e-4);
        // Long 12s loop capped at 0.6s so mouse-leave unwinds crisply.
        assert!((reverse_duration_secs(0.8, 12.0, 0.6) - 0.6).abs() < 1e-4);
        // Tiny partial progression still uses a smooth minimum floor (60ms).
        assert!((reverse_duration_secs(0.01, 0.5, 0.6) - 0.06).abs() < 1e-4);

        // Frame index walks monotonically down from current frame (e.g. 24 of 48) to 0, then settles on None.
        let max_idx = 47;
        assert_eq!(reverse_frame_index(0.5, 0.0, max_idx), Some(24));
        assert_eq!(reverse_frame_index(0.5, 0.5, max_idx), Some(12));
        assert_eq!(reverse_frame_index(0.5, 0.9, max_idx), Some(2));
        assert_eq!(reverse_frame_index(0.5, 1.0, max_idx), None);
    }

    #[cfg(feature = "nsh")]
    #[test]
    fn animation_icon_color_masks_nd_icons_and_keeps_normal_icons() {
        let markup = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M2 12h20"/></svg>"#;
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut enc, markup.as_bytes()).unwrap();
        let payload: &'static [u8] = Box::leak(enc.finish().unwrap().into_boxed_slice());
        let names: &'static [u8] = b"cc0iconjpeg";
        let mut idx = Vec::with_capacity(48);
        for (off, len) in [(0u32, 7u16), (7u32, 4u16)] {
            idx.extend_from_slice(&off.to_le_bytes());
            idx.extend_from_slice(&len.to_le_bytes());
            idx.extend_from_slice(&0u16.to_le_bytes());
            idx.extend_from_slice(&0u32.to_le_bytes());
            idx.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            idx.extend_from_slice(&0u32.to_le_bytes());
            idx.extend_from_slice(&0u32.to_le_bytes());
        }
        let index: &'static [u8] = Box::leak(idx.into_boxed_slice());
        let col: &'static crate::Collection = Box::leak(Box::new(
            crate::Collection::new(
                crate::CollectionMeta {
                    prefix: "simple-icons",
                    name: "Simple Icons",
                    author: "Simple Icons",
                    license: "CC0-1.0 AND CC-BY-ND-4.0",
                    license_url: "",
                    source: "",
                    license_file: "",
                    palette: false,
                    category: "",
                    tags: &[],
                    version: "",
                },
                &[&[]],
                index,
                names,
                payload,
            )
            .with_no_derivatives(&["jpeg"]),
        ));
        let red = Some(Rgb::new(255, 0, 0));
        assert_eq!(effective_icon_color(col.icon("cc0icon").unwrap(), red), red);
        assert_eq!(effective_icon_color(col.icon("jpeg").unwrap(), red), None);
    }
}
