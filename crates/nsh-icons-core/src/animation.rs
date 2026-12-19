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
use crate::{Icon, Rgb};
#[cfg(any(feature = "nsh", test))]
use crate::svg_anim::{self, RestAnchor};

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

/// Computes a proportional duration to finish a remaining forward segment back to rest.
///
/// Plays at natural 1× speed for normal cycles and caps long ambient loops at `max_secs`
/// so leaving a slow loop completes cleanly without dragging on.
#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
fn forward_settle_duration_secs(rem_frac: f32, full_span_secs: f32, max_secs: f32) -> f32 {
    let cap = max_secs.max(0.06);
    (rem_frac.clamp(0.0, 1.0) * full_span_secs.max(0.05)).clamp(0.06, cap)
}

/// Scales a transition duration proportionally to the remaining travel distance.
#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
fn reversible_duration_secs(from: f32, target: f32, full_ms: f32) -> f32 {
    let full_secs = (full_ms / 1000.0).max(0.05);
    let distance = (target - from).abs().clamp(0.0, 1.0);
    (full_secs * distance).max(0.05)
}

#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq)]
enum PhasedLeavePlan {
    ImmediateRest,
    FinishForwardThenReturn {
        from: f32,
        forward_secs: f32,
        return_secs: f32,
        authored_return: bool,
    },
    ContinueReturn {
        from_ret_phase: f32,
        return_secs: f32,
    },
}

#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
fn plan_phased_leave(
    from: f32,
    triggered: bool,
    returning: bool,
    ret_phase: f32,
    has_return: bool,
    forward_ms: f32,
    reverse_ms: f32,
) -> PhasedLeavePlan {
    if !triggered {
        return PhasedLeavePlan::ImmediateRest;
    }
    let rev_secs = (reverse_ms / 1000.0).max(0.05);
    if returning && has_return {
        let p = ret_phase.clamp(0.0, 1.0);
        if p >= 0.999 {
            return PhasedLeavePlan::ImmediateRest;
        }
        return PhasedLeavePlan::ContinueReturn {
            from_ret_phase: p,
            return_secs: forward_settle_duration_secs(1.0 - p, rev_secs, rev_secs),
        };
    }
    let from = from.clamp(0.0, 1.0);
    let forward_secs = if from >= 0.999 {
        0.0
    } else {
        reversible_duration_secs(from, 1.0, forward_ms)
    };
    PhasedLeavePlan::FinishForwardThenReturn {
        from,
        forward_secs,
        return_secs: rev_secs,
        authored_return: has_return,
    }
}

#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq)]
enum OneShotLeavePlan {
    ImmediateRest,
    CompleteForward { from: f32, duration_secs: f32 },
}

#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
fn plan_oneshot_leave(from: f32, triggered: bool, span_secs: f32) -> OneShotLeavePlan {
    let from = from.clamp(0.0, 1.0);
    if !triggered || from >= 0.999 {
        return OneShotLeavePlan::ImmediateRest;
    }
    let rem = 1.0 - from;
    OneShotLeavePlan::CompleteForward {
        from,
        duration_secs: forward_settle_duration_secs(rem, span_secs, span_secs.max(0.06)),
    }
}

#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq)]
enum LoopLeavePlan {
    ImmediateRest,
    CompleteForward {
        from: f32,
        rem: f32,
        duration_secs: f32,
    },
}

#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
fn plan_loop_leave(
    from: f32,
    rest_phase: f32,
    triggered: bool,
    started: bool,
    span_secs: f32,
) -> LoopLeavePlan {
    if !triggered {
        return LoopLeavePlan::ImmediateRest;
    }
    let from = from.rem_euclid(1.0);
    let rest = rest_phase.rem_euclid(1.0);
    let rem = if !started {
        1.0
    } else {
        let forward_arc = (rest - from).rem_euclid(1.0);
        if forward_arc <= 0.005 || forward_arc >= 0.995 {
            return LoopLeavePlan::ImmediateRest;
        }
        forward_arc
    };
    LoopLeavePlan::CompleteForward {
        from,
        rem,
        duration_secs: forward_settle_duration_secs(rem, span_secs, 1.2),
    }
}

/// Optional lifecycle hooks allowing a host container (such as a virtualized icon grid)
/// to keep a pre-rendered static thumbnail visible until the animation player commits its
/// first decoded frame, and to unmount the player cleanly once playback settles back to rest.
#[cfg(feature = "nsh")]
#[derive(Clone, Copy)]
pub struct PlaybackHooks {
    /// Set to `true` atomically once an animated frame is decoded and visible, and back to
    /// `false` the instant playback settles to rest.
    pub visible: Signal<bool>,
    /// Incremented whenever deactivation finishes settling to rest.
    pub settled: Signal<u64>,
}

#[cfg(feature = "nsh")]
fn notify_settled(hooks: Option<PlaybackHooks>) {
    if let Some(h) = hooks {
        let _ = h.visible.try_set(false);
        if let Some(cur) = h.settled.try_get() {
            let _ = h.settled.try_set(cur.wrapping_add(1).max(1));
        }
    }
}

#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PendingLoad {
    slot: usize,
    target: Option<usize>,
    playback_gen: u64,
    req_id: u64,
}

#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BufferAction {
    Noop,
    HandOffToExternalRest,
    SyncFrontInPlace { front: usize, target: Option<usize> },
    SwapToReadyBack { back: usize, target: Option<usize> },
    AwaitInFlightBack { pending: PendingLoad },
    LoadIntoBack { pending: PendingLoad },
}

#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoadOutcome {
    Commit { slot: usize, target: Option<usize> },
    DiscardStale,
    ReadyOnly,
}

/// Platform-independent double-buffer state machine guarding against stale
/// out-of-direction commits, same-URI reload deadlocks, and failed/dropped decode callbacks.
#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
#[derive(Clone, Debug)]
struct DoubleBufferState {
    front: usize,
    shown: Option<usize>,
    pending: Option<PendingLoad>,
    ready: [bool; 2],
    failed_target: Option<Option<usize>>,
    next_req_id: u64,
}

#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
impl DoubleBufferState {
    fn new() -> Self {
        Self {
            front: 0,
            shown: None,
            pending: None,
            ready: [false, false],
            failed_target: None,
            next_req_id: 1,
        }
    }

    fn plan_update(
        &mut self,
        target: Option<usize>,
        playback_gen: u64,
        has_external_rest: bool,
        front_same_uri: bool,
        back_same_uri: bool,
    ) -> BufferAction {
        if self.failed_target.is_some() && self.failed_target != Some(target) {
            self.failed_target = None;
        }
        if has_external_rest && target.is_none() {
            self.pending = None;
            self.shown = None;
            self.failed_target = None;
            return BufferAction::HandOffToExternalRest;
        }
        if self.pending.is_some() || target == self.shown {
            return BufferAction::Noop;
        }
        if self.failed_target == Some(target) {
            return BufferAction::Noop;
        }
        let cur_front = self.front;
        let back = 1 - cur_front;
        if front_same_uri {
            self.shown = target;
            return BufferAction::SyncFrontInPlace {
                front: cur_front,
                target,
            };
        }
        if back_same_uri && self.ready[back] {
            self.front = back;
            self.shown = target;
            return BufferAction::SwapToReadyBack { back, target };
        }
        let req_id = self.next_req_id;
        self.next_req_id = self.next_req_id.wrapping_add(1).max(1);
        let pending = PendingLoad {
            slot: back,
            target,
            playback_gen,
            req_id,
        };
        self.pending = Some(pending);
        if back_same_uri {
            BufferAction::AwaitInFlightBack { pending }
        } else {
            self.ready[back] = false;
            BufferAction::LoadIntoBack { pending }
        }
    }

    fn on_load(
        &mut self,
        slot: usize,
        current_playback_gen: u64,
        current_target: Option<usize>,
    ) -> LoadOutcome {
        self.ready[slot] = true;
        let Some(p) = self.pending else {
            return LoadOutcome::ReadyOnly;
        };
        if p.slot != slot {
            return LoadOutcome::ReadyOnly;
        }
        self.pending = None;
        let still_valid = p.playback_gen == current_playback_gen || p.target == current_target;
        if still_valid {
            self.front = slot;
            self.shown = p.target;
            self.failed_target = None;
            LoadOutcome::Commit {
                slot,
                target: p.target,
            }
        } else {
            LoadOutcome::DiscardStale
        }
    }

    fn on_error(&mut self, slot: usize) -> Option<PendingLoad> {
        self.ready[slot] = false;
        let p = self.pending?;
        if p.slot != slot {
            return None;
        }
        self.pending = None;
        self.failed_target = Some(p.target);
        Some(p)
    }

    fn on_timeout(&mut self, req_id: u64) -> Option<PendingLoad> {
        let p = self.pending?;
        if p.req_id != req_id {
            return None;
        }
        self.pending = None;
        self.failed_target = Some(p.target);
        Some(p)
    }
}

/// Unified pure-vector 4× supersampling multiplier applied on Web (`wasm32`) to
/// `<img>`-backed SVGs paired with GPU layer promotion
/// (`[data-testid="nsh-aa-svg"] { will-change: transform }`) and a DPR-matched
/// Nyquist prefilter (`[data-testid="nsh-aa-svg"] > img { filter: blur(1px / dpr) }`).
/// Eliminates Chrome Skia Graphite 4× MSAA quantization and unprefiltered `scale(0.25)`
/// decimation aliasing while keeping WebKit `<mask>`/`<filter>` offscreen buffers Retina-crisp.
#[cfg(all(feature = "nsh", target_arch = "wasm32"))]
pub const WEB_AA_SUPERSAMPLE: f32 = 4.0;

/// Shared DOM `data-testid` hook used by Web stylesheets to promote supersampled SVG layers.
#[cfg(all(feature = "nsh", target_arch = "wasm32"))]
pub const WEB_AA_SVG_TEST_ID: &str = "nsh-aa-svg";

#[cfg(feature = "nsh")]
const DOUBLE_BUFFER_LOAD_TIMEOUT_MS: u64 = 450;

#[cfg(feature = "nsh")]
struct FrameBank {
    frames: Vec<ImageSrc>,
    bleed: f32,
    #[allow(dead_code)]
    supersample: bool,
}

#[cfg(feature = "nsh")]
fn static_svg_fallback_view(initial: ImageSrc, supersample: bool) -> View {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = supersample;
        let factor = WEB_AA_SUPERSAMPLE;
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
    playback_gen: std::rc::Rc<std::cell::Cell<u64>>,
    hooks: Option<PlaybackHooks>,
) -> View {
    if initial_supersample {
        return double_buffered_image_view(initial, frames, frame_index, playback_gen, hooks, false);
    }
    // On native targets without `<filter>`/`<mask>`, `nsh_core::svg` parses inline vector markup
    // synchronously on frame 1 and draws pure vector commands directly at device pixels.
    if let Some(h) = hooks {
        effect(move || {
            let show = frame_index.get().is_some();
            if h.visible.get_untracked() != show {
                h.visible.set(show);
            }
        });
    }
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

#[cfg(all(feature = "nsh", target_arch = "wasm32"))]
fn double_buffered_view(
    initial: ImageSrc,
    _initial_supersample: bool,
    frames: std::rc::Rc<std::cell::OnceCell<FrameBank>>,
    frame_index: Signal<Option<usize>>,
    playback_gen: std::rc::Rc<std::cell::Cell<u64>>,
    hooks: Option<PlaybackHooks>,
) -> View {
    double_buffered_image_view(initial, frames, frame_index, playback_gen, hooks, true)
}

/// Shared flicker-free double-buffered `image(...)` player for Web (`wasm32`) and native
/// `<filter>`/`<mask>` (`resvg`) frames.
#[cfg(feature = "nsh")]
fn double_buffered_image_view(
    initial: ImageSrc,
    frames: std::rc::Rc<std::cell::OnceCell<FrameBank>>,
    frame_index: Signal<Option<usize>>,
    playback_gen: std::rc::Rc<std::cell::Cell<u64>>,
    hooks: Option<PlaybackHooks>,
    web_supersample: bool,
) -> View {
    use std::{cell::RefCell, rc::Rc, time::Duration};

    let has_external_rest = hooks.is_some();
    // On Web, back slot (and both slots when backed by an external static thumbnail) starts
    // empty so mounting avoids redundant `initial` decodes and the first frame always triggers
    // a genuine `src` transition.
    let (init_slot0, init_slot1) = if web_supersample {
        if has_external_rest {
            (ImageSrc::from(""), ImageSrc::from(""))
        } else {
            (initial.clone(), ImageSrc::from(""))
        }
    } else {
        (initial.clone(), initial.clone())
    };
    let sources = [signal(init_slot0), signal(init_slot1)];
    let slot_bleed = [signal(0.0_f32), signal(0.0_f32)];
    let front = signal(0_usize);
    let draw_tick = signal(0_u64);
    let state = Rc::new(RefCell::new(DoubleBufferState::new()));

    let state_for_draw = state.clone();
    let gen_for_draw = playback_gen.clone();
    effect(move || {
        let _tick = draw_tick.get();
        let frame = frame_index.get();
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
                (Some(clamped), bank.frames[clamped].clone(), bank.bleed)
            }
        };

        let (front_same_uri, back_same_uri) = {
            let st = state_for_draw.borrow();
            let cur_front = st.front;
            let back = 1 - cur_front;
            untracked(|| {
                (
                    sources[cur_front].get() == source,
                    sources[back].get() == source,
                )
            })
        };

        let action = state_for_draw.borrow_mut().plan_update(
            target_slot,
            gen_for_draw.get(),
            has_external_rest,
            front_same_uri,
            back_same_uri,
        );

        match action {
            BufferAction::Noop => {}
            BufferAction::HandOffToExternalRest => {
                if let Some(h) = hooks {
                    let _ = h.visible.try_set(false);
                }
            }
            BufferAction::SyncFrontInPlace {
                front: f,
                target,
            } => {
                let front_ready = state_for_draw.borrow().ready[f];
                batch(|| {
                    slot_bleed[f].set(target_bleed);
                    if let Some(h) = hooks {
                        if target.is_some() && front_ready {
                            let _ = h.visible.try_set(true);
                        } else if target.is_none() {
                            let _ = h.visible.try_set(false);
                        }
                    }
                });
            }
            BufferAction::SwapToReadyBack { back, target } => {
                batch(|| {
                    slot_bleed[back].set(target_bleed);
                    front.set(back);
                    if let Some(h) = hooks {
                        let _ = h.visible.try_set(target.is_some());
                    }
                });
            }
            BufferAction::AwaitInFlightBack { pending } => {
                slot_bleed[pending.slot].set(target_bleed);
                let state_for_timeout = state_for_draw.clone();
                set_timeout(
                    Duration::from_millis(DOUBLE_BUFFER_LOAD_TIMEOUT_MS),
                    move || {
                        let timed_out = state_for_timeout.borrow_mut().on_timeout(pending.req_id);
                        if let Some(p) = timed_out {
                            if p.target.is_none() {
                                if let Some(h) = hooks {
                                    let _ = h.visible.try_set(false);
                                }
                            }
                            if let Some(cur) = draw_tick.try_get() {
                                let _ = draw_tick.try_set(cur.wrapping_add(1));
                            }
                        }
                    },
                );
            }
            BufferAction::LoadIntoBack { pending } => {
                batch(|| {
                    slot_bleed[pending.slot].set(target_bleed);
                    sources[pending.slot].set(source);
                });
                let state_for_timeout = state_for_draw.clone();
                set_timeout(
                    Duration::from_millis(DOUBLE_BUFFER_LOAD_TIMEOUT_MS),
                    move || {
                        let timed_out = state_for_timeout.borrow_mut().on_timeout(pending.req_id);
                        if let Some(p) = timed_out {
                            if p.target.is_none() {
                                if let Some(h) = hooks {
                                    let _ = h.visible.try_set(false);
                                }
                            }
                            if let Some(cur) = draw_tick.try_get() {
                                let _ = draw_tick.try_set(cur.wrapping_add(1));
                            }
                        }
                    },
                );
            }
        }
    });

    let mut container = view().size(px(24.0)).relative().accessible(false);
    for (slot, source) in sources.into_iter().enumerate() {
        let state_load = state.clone();
        let gen_load = playback_gen.clone();
        let state_err = state.clone();

        let img = image(source)
            .absolute()
            .object_fit(nsh_core::ResizeMode::Contain)
            .accessible(false)
            .fade_duration(0.0);

        #[cfg(target_arch = "wasm32")]
        let img = if web_supersample {
            img.test_id(WEB_AA_SVG_TEST_ID)
        } else {
            img
        };

        let img = img
            .style_with(move |s| {
                let b = slot_bleed[slot].get();
                let s = s.opacity(if front.get() == slot { 1.0 } else { 0.0 });
                #[cfg(target_arch = "wasm32")]
                if web_supersample {
                    let factor = WEB_AA_SUPERSAMPLE;
                    let box_rel = (1.0 + 2.0 * b) * factor;
                    let off_rel = 0.5 - box_rel * 0.5;
                    return s
                        .top(relative(off_rel))
                        .left(relative(off_rel))
                        .size(relative(box_rel))
                        .scale(1.0 / factor);
                }
                let _ = web_supersample;
                if b > 0.0 {
                    s.top(relative(-b))
                        .left(relative(-b))
                        .size(relative(1.0 + 2.0 * b))
                } else {
                    s.top(px(0.0)).left(px(0.0)).size(relative(1.0))
                }
            })
            .on_load(move |_: &Size<DevicePixels>| {
                let current_target = frame_index.get_untracked();
                let outcome =
                    state_load
                        .borrow_mut()
                        .on_load(slot, gen_load.get(), current_target);
                match outcome {
                    LoadOutcome::Commit { slot, target } => {
                        batch(|| {
                            front.set(slot);
                            if let Some(h) = hooks {
                                let _ = h.visible.try_set(target.is_some());
                            }
                            draw_tick.update(|v| *v = v.wrapping_add(1));
                        });
                    }
                    LoadOutcome::DiscardStale => {
                        // Do not flip `front` to the stale frame; immediately schedule latest target.
                        draw_tick.update(|v| *v = v.wrapping_add(1));
                    }
                    LoadOutcome::ReadyOnly => {
                        if let Some(h) = hooks {
                            let st = state_load.borrow();
                            if st.front == slot && st.shown.is_some() {
                                let _ = h.visible.try_set(true);
                            }
                        }
                    }
                }
            })
            .on_error(move |_: &str| {
                let failed = state_err.borrow_mut().on_error(slot);
                if let Some(p) = failed {
                    batch(|| {
                        if p.target.is_none() {
                            if let Some(h) = hooks {
                                let _ = h.visible.try_set(false);
                            }
                        }
                        draw_tick.update(|v| *v = v.wrapping_add(1));
                    });
                }
            });
        container = container.child(img);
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
    animated_frames_with_hooks(initial, raster, spec, build_frames, active, None)
}

/// Like [`animated_frames_with_raster`], attaching optional [`PlaybackHooks`] for atomic
/// handoff with an external static thumbnail and automatic unmount on rest.
#[cfg(feature = "nsh")]
pub fn animated_frames_with_hooks(
    initial: ImageSrc,
    raster: bool,
    spec: AnimationSpec,
    build_frames: impl Fn() -> Vec<ImageSrc> + 'static,
    active: impl IntoReactive<bool>,
    hooks: Option<PlaybackHooks>,
) -> View {
    animated_frame_bank(
        initial,
        raster,
        spec,
        RestAnchor::Start,
        move || FrameBank {
            frames: build_frames(),
            bleed: 0.0,
            supersample: raster,
        },
        active,
        hooks,
    )
}

#[cfg(feature = "nsh")]
fn animated_frame_bank(
    initial: ImageSrc,
    initial_supersample: bool,
    spec: AnimationSpec,
    rest_anchor: RestAnchor,
    build_frames: impl Fn() -> FrameBank + 'static,
    active: impl IntoReactive<bool>,
    hooks: Option<PlaybackHooks>,
) -> View {
    use std::{
        cell::{Cell, OnceCell},
        rc::Rc,
    };

    let max_index = spec.frame_count.saturating_sub(1).max(1);
    let max_f32 = max_index as f32;
    let initial_pos = match (spec.mode, rest_anchor) {
        (PlaybackMode::Loop { .. }, RestAnchor::LoopPhase(p)) => p.clamp(0.0, 1.0),
        (PlaybackMode::IntroLoop { intro_frames, .. }, RestAnchor::LoopPhase(p)) => {
            let intro_end = intro_frames.min(max_index);
            let loop_count = (max_index + 1).saturating_sub(intro_end).max(1);
            let idx = intro_end
                + ((p.clamp(0.0, 1.0) * loop_count as f32).floor() as usize).min(loop_count - 1);
            (idx.min(max_index) as f32) / max_f32
        }
        _ => 0.0_f32,
    };

    let active = active.into_reactive();
    let position = signal(initial_pos);
    let triggered = Rc::new(Cell::new(false));
    let returning = Rc::new(Cell::new(false));
    let phased_ret_phase = Rc::new(Cell::new(0.0_f32));
    let frame_index = signal(None::<usize>);
    let task = stored(None::<Spawned<()>>);
    let generation = Rc::new(Cell::new(0_u64));
    let frames = Rc::new(OnceCell::<FrameBank>::new());
    let build_rc: Rc<dyn Fn() -> FrameBank> = Rc::new(build_frames);
    let prepare_root = frames.clone();
    let gen_for_view = generation.clone();

    effect(move || {
        let on = active.get();
        let reduced = reduce_motion();
        if let Some(prev) = task.replace(None) {
            prev.cancel();
        }
        let gen_id = generation.get().wrapping_add(1);
        generation.set(gen_id);
        let gen_check = generation.clone();
        let prepare = prepare_root.clone();
        let builder = build_rc.clone();
        let triggered_cell = triggered.clone();
        let returning_cell = returning.clone();
        let ret_phase_cell = phased_ret_phase.clone();

        if on {
            triggered_cell.set(true);
        }

        match spec.mode {
            PlaybackMode::Reversible {
                forward_ms,
                reverse_ms,
                forward_easing,
                reverse_easing,
            } => {
                let from = untracked(|| position.get()).clamp(0.0, 1.0);
                if reduced {
                    let target = if on { 1.0 } else { 0.0 };
                    if target > 0.0 {
                        prepare.get_or_init(|| (builder)());
                    }
                    returning_cell.set(false);
                    position.set(target);
                    frame_index.set(if target <= 0.0 {
                        None
                    } else {
                        Some((target * max_f32).round() as usize)
                    });
                    if target <= 0.0 {
                        triggered_cell.set(false);
                        notify_settled(hooks);
                    }
                    return;
                }
                if on {
                    returning_cell.set(false);
                    if from >= 0.999 && prepare.get().is_some() {
                        frame_index.set(Some(max_index));
                        return;
                    }
                    let duration_secs = reversible_duration_secs(from, 1.0, forward_ms);
                    let handle = spawn(async move {
                        let first_now = next_frame().await;
                        if gen_check.get() != gen_id {
                            return;
                        }
                        prepare.get_or_init(|| (builder)());
                        if gen_check.get() != gen_id {
                            return;
                        }
                        let start = nsh_core::time::now().max(first_now);
                        let mut now = start;
                        loop {
                            let elapsed = now.saturating_duration_since(start).as_secs_f32();
                            let time = (elapsed / duration_secs).min(1.0);
                            let pos = from + (1.0 - from) * forward_easing.evaluate(time);
                            position.set(pos);
                            frame_index
                                .set(Some((pos.clamp(0.0, 1.0) * max_f32).round() as usize));
                            if time >= 1.0 {
                                position.set(1.0);
                                break;
                            }
                            now = next_frame().await;
                            if gen_check.get() != gen_id {
                                break;
                            }
                        }
                    });
                    task.replace(Some(handle));
                } else {
                    if !triggered_cell.get() {
                        returning_cell.set(false);
                        position.set(0.0);
                        frame_index.set(None);
                        notify_settled(hooks);
                        return;
                    }
                    let already_returning = returning_cell.get();
                    let fwd_secs = if already_returning || from >= 0.999 {
                        0.0
                    } else {
                        reversible_duration_secs(from, 1.0, forward_ms)
                    };
                    let ret_from = if already_returning { from } else { 1.0 };
                    let rev_secs = reversible_duration_secs(ret_from, 0.0, reverse_ms);
                    let handle = spawn(async move {
                        let first_now = next_frame().await;
                        if gen_check.get() != gen_id {
                            return;
                        }
                        prepare.get_or_init(|| (builder)());
                        if gen_check.get() != gen_id {
                            return;
                        }
                        if fwd_secs > 0.0 {
                            let start = nsh_core::time::now().max(first_now);
                            let mut now = start;
                            loop {
                                let elapsed = now.saturating_duration_since(start).as_secs_f32();
                                let time = (elapsed / fwd_secs).min(1.0);
                                let pos = from + (1.0 - from) * forward_easing.evaluate(time);
                                position.set(pos);
                                frame_index
                                    .set(Some((pos.clamp(0.0, 1.0) * max_f32).round() as usize));
                                if time >= 1.0 {
                                    position.set(1.0);
                                    break;
                                }
                                now = next_frame().await;
                                if gen_check.get() != gen_id {
                                    return;
                                }
                            }
                        }
                        returning_cell.set(true);
                        let start = nsh_core::time::now();
                        let mut now = start;
                        loop {
                            let elapsed = now.saturating_duration_since(start).as_secs_f32();
                            let time = (elapsed / rev_secs).min(1.0);
                            let pos = ret_from * (1.0 - reverse_easing.evaluate(time));
                            position.set(pos);
                            if time >= 1.0 {
                                position.set(0.0);
                                returning_cell.set(false);
                                triggered_cell.set(false);
                                frame_index.set(None);
                                notify_settled(hooks);
                                break;
                            }
                            frame_index
                                .set(Some((pos.clamp(0.0, 1.0) * max_f32).round() as usize));
                            now = next_frame().await;
                            if gen_check.get() != gen_id {
                                break;
                            }
                        }
                    });
                    task.replace(Some(handle));
                }
            }
            PlaybackMode::Phased {
                forward_ms,
                reverse_ms,
                forward_count,
            } => {
                let fwd_last = forward_count.saturating_sub(1).max(1);
                let fwd_f32 = fwd_last as f32;
                let has_return = spec.frame_count > forward_count;
                let ret_start = forward_count;
                let ret_span = spec.frame_count.saturating_sub(forward_count).saturating_sub(1);
                let ret_f32 = ret_span as f32;
                if on {
                    let from = if returning_cell.replace(false) {
                        (1.0 - ret_phase_cell.replace(0.0)).clamp(0.0, 1.0)
                    } else {
                        untracked(|| position.get()).clamp(0.0, 1.0)
                    };
                    if from >= 0.999 && prepare.get().is_some() {
                        frame_index.set(Some(fwd_last));
                        return;
                    }
                    if reduced {
                        prepare.get_or_init(|| (builder)());
                        position.set(1.0);
                        frame_index.set(Some(fwd_last));
                        return;
                    }
                    let span_secs = reversible_duration_secs(from, 1.0, forward_ms);
                    let handle = spawn(async move {
                        let first_now = next_frame().await;
                        if gen_check.get() != gen_id {
                            return;
                        }
                        prepare.get_or_init(|| (builder)());
                        if gen_check.get() != gen_id {
                            return;
                        }
                        let start = nsh_core::time::now().max(first_now);
                        let mut now = start;
                        loop {
                            let elapsed = now.saturating_duration_since(start).as_secs_f32();
                            let phase = (elapsed / span_secs).min(1.0);
                            let pos = (from + (1.0 - from) * phase).clamp(0.0, 1.0);
                            position.set(pos);
                            frame_index
                                .set(Some(((pos * fwd_f32).round() as usize).min(fwd_last)));
                            if phase >= 1.0 {
                                position.set(1.0);
                                break;
                            }
                            now = next_frame().await;
                            if gen_check.get() != gen_id {
                                break;
                            }
                        }
                    });
                    task.replace(Some(handle));
                } else {
                    if reduced {
                        position.set(0.0);
                        returning_cell.set(false);
                        ret_phase_cell.set(0.0);
                        triggered_cell.set(false);
                        frame_index.set(None);
                        notify_settled(hooks);
                        return;
                    }
                    let from = untracked(|| position.get()).clamp(0.0, 1.0);
                    match plan_phased_leave(
                        from,
                        triggered_cell.get(),
                        returning_cell.get(),
                        ret_phase_cell.get(),
                        has_return,
                        forward_ms,
                        reverse_ms,
                    ) {
                        PhasedLeavePlan::ImmediateRest => {
                            position.set(0.0);
                            returning_cell.set(false);
                            ret_phase_cell.set(0.0);
                            triggered_cell.set(false);
                            frame_index.set(None);
                            notify_settled(hooks);
                        }
                        PhasedLeavePlan::ContinueReturn {
                            from_ret_phase,
                            return_secs,
                        } => {
                            let handle = spawn(async move {
                                let start = nsh_core::time::now();
                                loop {
                                    let now = next_frame().await;
                                    if gen_check.get() != gen_id {
                                        break;
                                    }
                                    let elapsed = now.saturating_duration_since(start).as_secs_f32();
                                    let t = (elapsed / return_secs).min(1.0);
                                    let phase =
                                        (from_ret_phase + (1.0 - from_ret_phase) * t).clamp(0.0, 1.0);
                                    ret_phase_cell.set(phase);
                                    position.set((1.0 - phase).clamp(0.0, 1.0));
                                    if t >= 1.0 {
                                        position.set(0.0);
                                        returning_cell.set(false);
                                        ret_phase_cell.set(0.0);
                                        triggered_cell.set(false);
                                        frame_index.set(None);
                                        notify_settled(hooks);
                                        break;
                                    }
                                    let idx = ret_start
                                        + ((phase * ret_f32).round() as usize).min(ret_span);
                                    frame_index.set(Some(idx));
                                }
                            });
                            task.replace(Some(handle));
                        }
                        PhasedLeavePlan::FinishForwardThenReturn {
                            from,
                            forward_secs,
                            return_secs,
                            authored_return,
                        } => {
                            let handle = spawn(async move {
                                let first_now = next_frame().await;
                                if gen_check.get() != gen_id {
                                    return;
                                }
                                prepare.get_or_init(|| (builder)());
                                if gen_check.get() != gen_id {
                                    return;
                                }
                                if forward_secs > 0.0 {
                                    let start = nsh_core::time::now().max(first_now);
                                    let mut now = start;
                                    loop {
                                        let elapsed =
                                            now.saturating_duration_since(start).as_secs_f32();
                                        let phase = (elapsed / forward_secs).min(1.0);
                                        let pos = (from + (1.0 - from) * phase).clamp(0.0, 1.0);
                                        position.set(pos);
                                        frame_index.set(Some(
                                            ((pos * fwd_f32).round() as usize).min(fwd_last),
                                        ));
                                        if phase >= 1.0 {
                                            position.set(1.0);
                                            break;
                                        }
                                        now = next_frame().await;
                                        if gen_check.get() != gen_id {
                                            return;
                                        }
                                    }
                                }
                                returning_cell.set(true);
                                ret_phase_cell.set(0.0);
                                let start = nsh_core::time::now();
                                let mut now = start;
                                loop {
                                    let elapsed = now.saturating_duration_since(start).as_secs_f32();
                                    let phase = (elapsed / return_secs).min(1.0);
                                    ret_phase_cell.set(phase);
                                    position.set((1.0 - phase).clamp(0.0, 1.0));
                                    if phase >= 1.0 {
                                        position.set(0.0);
                                        returning_cell.set(false);
                                        ret_phase_cell.set(0.0);
                                        triggered_cell.set(false);
                                        frame_index.set(None);
                                        notify_settled(hooks);
                                        break;
                                    }
                                    let idx = if authored_return {
                                        ret_start
                                            + ((phase * ret_f32).round() as usize).min(ret_span)
                                    } else {
                                        (((1.0 - phase) * fwd_f32).round() as usize).min(fwd_last)
                                    };
                                    frame_index.set(Some(idx));
                                    now = next_frame().await;
                                    if gen_check.get() != gen_id {
                                        break;
                                    }
                                }
                            });
                            task.replace(Some(handle));
                        }
                    }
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
                    triggered_cell.set(false);
                    frame_index.set(None);
                    if !on {
                        notify_settled(hooks);
                    }
                    return;
                }
                if on {
                    if from >= 0.999 && !reset_on_end && prepare.get().is_some() {
                        frame_index.set(Some(max_index));
                        return;
                    }
                    let start_pos = if from >= 0.999 { 0.0 } else { from };
                    let rem_secs = ((1.0 - start_pos) * span_secs).max(0.05);
                    let handle = spawn(async move {
                        let first_now = next_frame().await;
                        if gen_check.get() != gen_id {
                            return;
                        }
                        prepare.get_or_init(|| (builder)());
                        if gen_check.get() != gen_id {
                            return;
                        }
                        let start = nsh_core::time::now().max(first_now);
                        let mut now = start;
                        loop {
                            let elapsed = now.saturating_duration_since(start).as_secs_f32();
                            let t = (elapsed / rem_secs).min(1.0);
                            let pos = start_pos + (1.0 - start_pos) * t;
                            position.set(pos);
                            frame_index
                                .set(Some(((pos * max_f32).round() as usize).min(max_index)));
                            if t >= 1.0 {
                                if reset_on_end {
                                    position.set(0.0);
                                    triggered_cell.set(false);
                                    frame_index.set(None);
                                }
                                break;
                            }
                            now = next_frame().await;
                            if gen_check.get() != gen_id {
                                break;
                            }
                        }
                    });
                    task.replace(Some(handle));
                } else {
                    match plan_oneshot_leave(from, triggered_cell.get(), span_secs) {
                        OneShotLeavePlan::ImmediateRest => {
                            position.set(0.0);
                            triggered_cell.set(false);
                            frame_index.set(None);
                            notify_settled(hooks);
                        }
                        OneShotLeavePlan::CompleteForward {
                            from,
                            duration_secs,
                        } => {
                            let handle = spawn(async move {
                                let first_now = next_frame().await;
                                if gen_check.get() != gen_id {
                                    return;
                                }
                                prepare.get_or_init(|| (builder)());
                                if gen_check.get() != gen_id {
                                    return;
                                }
                                let start = nsh_core::time::now().max(first_now);
                                let mut now = start;
                                loop {
                                    let elapsed = now.saturating_duration_since(start).as_secs_f32();
                                    let t = (elapsed / duration_secs).min(1.0);
                                    let pos = (from + (1.0 - from) * t).clamp(0.0, 1.0);
                                    position.set(pos);
                                    if t >= 1.0 {
                                        position.set(0.0);
                                        triggered_cell.set(false);
                                        frame_index.set(None);
                                        notify_settled(hooks);
                                        break;
                                    }
                                    frame_index.set(Some(
                                        ((pos * max_f32).round() as usize).min(max_index),
                                    ));
                                    now = next_frame().await;
                                    if gen_check.get() != gen_id {
                                        break;
                                    }
                                }
                            });
                            task.replace(Some(handle));
                        }
                    }
                }
            }
            PlaybackMode::Loop { duration_ms } => {
                let rest_phase = match rest_anchor {
                    RestAnchor::LoopPhase(p) => p.clamp(0.0, 1.0),
                    _ => 0.0,
                };
                let from = untracked(|| position.get()).clamp(0.0, 1.0);
                let span_secs = (duration_ms / 1000.0).max(0.05);
                if reduced {
                    position.set(rest_phase);
                    triggered_cell.set(false);
                    frame_index.set(None);
                    if !on {
                        notify_settled(hooks);
                    }
                    return;
                }
                if on {
                    let handle = spawn(async move {
                        let first_now = next_frame().await;
                        if gen_check.get() != gen_id {
                            return;
                        }
                        prepare.get_or_init(|| (builder)());
                        if gen_check.get() != gen_id {
                            return;
                        }
                        let start = nsh_core::time::now().max(first_now);
                        let mut now = start;
                        loop {
                            let elapsed = now.saturating_duration_since(start).as_secs_f32();
                            let phase = (from + elapsed / span_secs).rem_euclid(1.0);
                            position.set(phase);
                            frame_index
                                .set(Some(((phase * max_f32).round() as usize).min(max_index)));
                            now = next_frame().await;
                            if gen_check.get() != gen_id {
                                break;
                            }
                        }
                    });
                    task.replace(Some(handle));
                } else {
                    match plan_loop_leave(
                        from,
                        rest_phase,
                        triggered_cell.get(),
                        prepare.get().is_some(),
                        span_secs,
                    ) {
                        LoopLeavePlan::ImmediateRest => {
                            position.set(rest_phase);
                            triggered_cell.set(false);
                            frame_index.set(None);
                            notify_settled(hooks);
                        }
                        LoopLeavePlan::CompleteForward {
                            from,
                            rem,
                            duration_secs,
                        } => {
                            let handle = spawn(async move {
                                let first_now = next_frame().await;
                                if gen_check.get() != gen_id {
                                    return;
                                }
                                prepare.get_or_init(|| (builder)());
                                if gen_check.get() != gen_id {
                                    return;
                                }
                                let start = nsh_core::time::now().max(first_now);
                                let mut now = start;
                                loop {
                                    let elapsed = now.saturating_duration_since(start).as_secs_f32();
                                    let t = (elapsed / duration_secs).min(1.0);
                                    let pos = (from + rem * t).rem_euclid(1.0);
                                    position.set(pos);
                                    if t >= 1.0 {
                                        position.set(rest_phase);
                                        triggered_cell.set(false);
                                        frame_index.set(None);
                                        notify_settled(hooks);
                                        break;
                                    }
                                    frame_index.set(Some(
                                        ((pos * max_f32).round() as usize).min(max_index),
                                    ));
                                    now = next_frame().await;
                                    if gen_check.get() != gen_id {
                                        break;
                                    }
                                }
                            });
                            task.replace(Some(handle));
                        }
                    }
                }
            }
            PlaybackMode::IntroLoop {
                intro_ms,
                loop_ms,
                intro_frames,
            } => {
                let intro_end = intro_frames.min(max_index);
                let loop_start = intro_end;
                let loop_count = (max_index + 1).saturating_sub(loop_start).max(1);
                let rest_pos = initial_pos;
                let from = untracked(|| position.get()).clamp(0.0, 1.0);
                if reduced {
                    position.set(rest_pos);
                    triggered_cell.set(false);
                    frame_index.set(None);
                    if !on {
                        notify_settled(hooks);
                    }
                    return;
                }
                let intro_secs = (intro_ms / 1000.0).max(0.05);
                let loop_secs = (loop_ms / 1000.0).max(0.05);
                let start_frame = (from * max_f32).round() as usize;
                let elapsed_offset = if start_frame < intro_end && intro_end > 0 {
                    (start_frame as f32 / intro_end as f32) * intro_secs
                } else {
                    intro_secs
                        + (start_frame.saturating_sub(loop_start) as f32 / loop_count as f32)
                            * loop_secs
                };
                if on {
                    let handle = spawn(async move {
                        let first_now = next_frame().await;
                        if gen_check.get() != gen_id {
                            return;
                        }
                        prepare.get_or_init(|| (builder)());
                        if gen_check.get() != gen_id {
                            return;
                        }
                        let start = nsh_core::time::now().max(first_now);
                        let mut now = start;
                        loop {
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
                            now = next_frame().await;
                            if gen_check.get() != gen_id {
                                break;
                            }
                        }
                    });
                    task.replace(Some(handle));
                } else {
                    if !triggered_cell.get() {
                        position.set(rest_pos);
                        frame_index.set(None);
                        notify_settled(hooks);
                        return;
                    }
                    let rest_loop_phase = match rest_anchor {
                        RestAnchor::LoopPhase(p) => p.clamp(0.0, 1.0),
                        _ => 0.0,
                    };
                    // Advance strictly forward until reaching the static rest phase in the loop.
                    let target_elapsed = if elapsed_offset < intro_secs {
                        intro_secs
                            + if rest_loop_phase > 0.005 {
                                rest_loop_phase * loop_secs
                            } else {
                                loop_secs
                            }
                    } else {
                        let cur_loop_phase =
                            ((elapsed_offset - intro_secs) % loop_secs) / loop_secs;
                        let rem_phase = if prepare.get().is_none() {
                            1.0
                        } else {
                            let arc = (rest_loop_phase - cur_loop_phase).rem_euclid(1.0);
                            if arc <= 0.005 || arc >= 0.995 {
                                0.0
                            } else {
                                arc
                            }
                        };
                        elapsed_offset + rem_phase * loop_secs
                    };
                    let rem_timeline_secs = (target_elapsed - elapsed_offset).max(0.0);
                    if rem_timeline_secs <= 0.005 {
                        position.set(rest_pos);
                        triggered_cell.set(false);
                        frame_index.set(None);
                        notify_settled(hooks);
                        return;
                    }
                    let settle_secs = rem_timeline_secs.clamp(0.06, 1.2);
                    let handle = spawn(async move {
                        let first_now = next_frame().await;
                        if gen_check.get() != gen_id {
                            return;
                        }
                        prepare.get_or_init(|| (builder)());
                        if gen_check.get() != gen_id {
                            return;
                        }
                        let start = nsh_core::time::now().max(first_now);
                        let mut now = start;
                        loop {
                            let elapsed_wall = now.saturating_duration_since(start).as_secs_f32();
                            let t = (elapsed_wall / settle_secs).min(1.0);
                            if t >= 1.0 {
                                position.set(rest_pos);
                                triggered_cell.set(false);
                                frame_index.set(None);
                                notify_settled(hooks);
                                break;
                            }
                            let cur_elapsed = elapsed_offset + rem_timeline_secs * t;
                            let idx = if cur_elapsed < intro_secs && intro_end > 0 {
                                let phase = (cur_elapsed / intro_secs).clamp(0.0, 1.0);
                                ((phase * intro_end as f32).floor() as usize).min(intro_end - 1)
                            } else {
                                let loop_elapsed = (cur_elapsed - intro_secs).max(0.0);
                                let phase = (loop_elapsed % loop_secs) / loop_secs;
                                loop_start
                                    + ((phase * loop_count as f32).floor() as usize)
                                        .min(loop_count - 1)
                            };
                            let clamped = idx.min(max_index);
                            position.set(clamped as f32 / max_f32);
                            frame_index.set(Some(clamped));
                            now = next_frame().await;
                            if gen_check.get() != gen_id {
                                break;
                            }
                        }
                    });
                    task.replace(Some(handle));
                }
            }
        }
    });

    double_buffered_view(
        initial,
        initial_supersample,
        frames,
        frame_index,
        gen_for_view,
        hooks,
    )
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
    let gen_for_view = generation.clone();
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

    double_buffered_view(
        initial,
        initial_supersample,
        frames,
        frame_index,
        gen_for_view,
        None,
    )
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
    let gen_for_view = generation.clone();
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

    double_buffered_view(
        initial,
        initial_supersample,
        frames,
        frame_index,
        gen_for_view,
        None,
    )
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
    let rest_anchor = if lo == 0 && hi + 1 >= total_frames {
        svg_anim::inspect_svg_rest_anchor(&raw_svg)
    } else {
        RestAnchor::Start
    };
    animated_frame_bank(
        initial,
        initial_supersample,
        spec,
        rest_anchor,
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
        None,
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
    animated_svg_with_hooks(raw_svg, static_svg, color, active, None)
}

/// Like [`animated_svg`], attaching optional [`PlaybackHooks`] for atomic handoff with
/// an external static thumbnail and automatic unmount on rest.
#[cfg(feature = "nsh")]
pub fn animated_svg_with_hooks(
    raw_svg: String,
    static_svg: String,
    color: Option<Rgb>,
    active: impl IntoReactive<bool>,
    hooks: Option<PlaybackHooks>,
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
    let rest_anchor = svg_anim::inspect_svg_rest_anchor(&raw_svg);
    #[cfg(not(target_arch = "wasm32"))]
    let initial_supersample = initial_supersample || anim_supersample;
    animated_frame_bank(
        initial,
        initial_supersample,
        spec,
        rest_anchor,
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
        hooks,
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
    fn hover_leave_completes_forward_to_static_without_reversing() {
        // Forward settle scales proportionally and caps long ambient loops.
        assert!((forward_settle_duration_secs(1.0, 0.5, 1.2) - 0.5).abs() < 1e-4);
        assert!((forward_settle_duration_secs(0.6, 0.5, 1.2) - 0.3).abs() < 1e-4);
        assert!((forward_settle_duration_secs(0.8, 12.0, 1.2) - 1.2).abs() < 1e-4);
        assert!((forward_settle_duration_secs(0.01, 0.5, 1.2) - 0.06).abs() < 1e-4);

        // OneShot: untrigged or already finished settles immediately; mid-cycle completes forward.
        assert_eq!(plan_oneshot_leave(0.0, false, 0.5), OneShotLeavePlan::ImmediateRest);
        assert_eq!(plan_oneshot_leave(1.0, true, 0.5), OneShotLeavePlan::ImmediateRest);
        match plan_oneshot_leave(0.3, true, 0.5) {
            OneShotLeavePlan::CompleteForward { from, duration_secs } => {
                assert!((from - 0.3).abs() < 1e-4);
                assert!((duration_secs - 0.35).abs() < 1e-3);
            }
            other => panic!("expected CompleteForward, got {other:?}"),
        }

        // Loop: leaving mid-cycle advances strictly forward to rest_phase (never spinning backward).
        match plan_loop_leave(0.25, 0.0, true, true, 1.0) {
            LoopLeavePlan::CompleteForward { from, rem, duration_secs } => {
                assert!((from - 0.25).abs() < 1e-4);
                assert!((rem - 0.75).abs() < 1e-4);
                assert!((duration_secs - 0.75).abs() < 1e-3);
            }
            other => panic!("expected CompleteForward, got {other:?}"),
        }
        // Mid-cycle static pose (0.35): leaving at 0.50 continues forward 0.85 around the loop back to 0.35.
        match plan_loop_leave(0.50, 0.35, true, true, 1.0) {
            LoopLeavePlan::CompleteForward { from, rem, .. } => {
                assert!((from - 0.50).abs() < 1e-4);
                assert!((rem - 0.85).abs() < 1e-4);
            }
            other => panic!("expected CompleteForward, got {other:?}"),
        }
        // Triggered before first frame decoded still completes one full forward cycle.
        match plan_loop_leave(0.35, 0.35, true, false, 0.8) {
            LoopLeavePlan::CompleteForward { rem, duration_secs, .. } => {
                assert!((rem - 1.0).abs() < 1e-4);
                assert!((duration_secs - 0.8).abs() < 1e-3);
            }
            other => panic!("expected CompleteForward, got {other:?}"),
        }
    }

    #[test]
    fn double_buffer_discards_stale_direction_and_recovers_from_errors_and_timeouts() {
        let mut buf = DoubleBufferState::new();
        // Forward gen=1: request frame 6 into back slot 1.
        let p6 = match buf.plan_update(Some(6), 1, false, false, false) {
            BufferAction::LoadIntoBack { pending } => pending,
            other => panic!("expected LoadIntoBack, got {other:?}"),
        };
        assert_eq!(p6.slot, 1);
        assert_eq!(
            buf.on_load(1, 1, Some(6)),
            LoadOutcome::Commit {
                slot: 1,
                target: Some(6)
            }
        );
        assert_eq!(buf.front, 1);
        assert_eq!(buf.shown, Some(6));

        // Forward gen=1: request frame 10 into back slot 0.
        let p10 = match buf.plan_update(Some(10), 1, false, false, false) {
            BufferAction::LoadIntoBack { pending } => pending,
            other => panic!("expected LoadIntoBack, got {other:?}"),
        };
        assert_eq!(p10.slot, 0);

        // Mouse leaves before frame 10 finishes: playback gen advances to 2 and target moves to frame 3.
        assert_eq!(
            buf.on_load(0, 2, Some(3)),
            LoadOutcome::DiscardStale
        );
        // Front MUST stay on frame 6 (slot 1), never jumping forward to stale frame 10.
        assert_eq!(buf.front, 1);
        assert_eq!(buf.shown, Some(6));
        assert_eq!(buf.pending, None);

        // Next update requests frame 3 into slot 0; simulate decode error.
        let p3 = match buf.plan_update(Some(3), 2, false, false, false) {
            BufferAction::LoadIntoBack { pending } => pending,
            other => panic!("expected LoadIntoBack, got {other:?}"),
        };
        assert_eq!(buf.on_error(p3.slot), Some(p3));
        assert_eq!(buf.pending, None);
        // Retrying the exact same broken target does not tight-loop.
        assert_eq!(
            buf.plan_update(Some(3), 2, false, false, false),
            BufferAction::Noop
        );

        // Moving to frame 2 clears failure memory and loads cleanly; simulate timeout recovery.
        let p2 = match buf.plan_update(Some(2), 2, false, false, false) {
            BufferAction::LoadIntoBack { pending } => pending,
            other => panic!("expected LoadIntoBack, got {other:?}"),
        };
        assert_eq!(buf.on_timeout(p2.req_id + 99), None);
        assert_eq!(buf.on_timeout(p2.req_id), Some(p2));
        assert_eq!(buf.pending, None);

        // Same-URI on ready back slot swaps immediately (no reload deadlock even if bleed changed).
        buf.ready[0] = true;
        assert_eq!(
            buf.plan_update(None, 2, false, false, true),
            BufferAction::SwapToReadyBack {
                back: 0,
                target: None
            }
        );
        assert_eq!(buf.front, 0);
        assert_eq!(buf.shown, None);

        // External rest handoff cancels in-flight load immediately and ignores late on_load.
        let p1 = match buf.plan_update(Some(1), 3, true, false, false) {
            BufferAction::LoadIntoBack { pending } => pending,
            other => panic!("expected LoadIntoBack, got {other:?}"),
        };
        assert_eq!(
            buf.plan_update(None, 4, true, false, false),
            BufferAction::HandOffToExternalRest
        );
        assert_eq!(buf.pending, None);
        assert_eq!(buf.shown, None);
        assert_eq!(buf.on_load(p1.slot, 4, None), LoadOutcome::ReadyOnly);
        assert_eq!(buf.shown, None);
    }

    #[test]
    fn reversible_and_phased_leave_finish_to_static_without_mid_gesture_reversal() {
        // Reversible scales by remaining distance (10% of 520ms => 52ms, floored at 50ms).
        assert!((reversible_duration_secs(0.1, 0.0, 520.0) - 0.052).abs() < 1e-3);
        assert!((reversible_duration_secs(0.02, 0.0, 520.0) - 0.05).abs() < 1e-4);
        assert!((reversible_duration_secs(0.0, 1.0, 460.0) - 0.46).abs() < 1e-4);

        // Phased: untriggered returns immediately to rest.
        assert_eq!(
            plan_phased_leave(0.0, false, false, 0.0, true, 460.0, 460.0),
            PhasedLeavePlan::ImmediateRest
        );
        // Phased: leaving mid-forward finishes forward to 1.0, then plays authored return to static.
        match plan_phased_leave(0.25, true, false, 0.0, true, 460.0, 460.0) {
            PhasedLeavePlan::FinishForwardThenReturn {
                from,
                forward_secs,
                return_secs,
                authored_return,
            } => {
                assert!((from - 0.25).abs() < 1e-4);
                assert!((forward_secs - 0.345).abs() < 1e-3);
                assert!((return_secs - 0.46).abs() < 1e-3);
                assert!(authored_return);
            }
            other => panic!("expected FinishForwardThenReturn, got {other:?}"),
        }
        // Phased: leaving after reaching peak (1.0) skips forward and directly runs authored return.
        match plan_phased_leave(1.0, true, false, 0.0, true, 460.0, 460.0) {
            PhasedLeavePlan::FinishForwardThenReturn {
                forward_secs,
                return_secs,
                authored_return,
                ..
            } => {
                assert_eq!(forward_secs, 0.0);
                assert!((return_secs - 0.46).abs() < 1e-3);
                assert!(authored_return);
            }
            other => panic!("expected FinishForwardThenReturn, got {other:?}"),
        }
        // Phased: leaving again while already returning continues the remaining authored return.
        match plan_phased_leave(0.6, true, true, 0.4, true, 460.0, 460.0) {
            PhasedLeavePlan::ContinueReturn {
                from_ret_phase,
                return_secs,
            } => {
                assert!((from_ret_phase - 0.4).abs() < 1e-4);
                assert!((return_secs - 0.276).abs() < 1e-3);
            }
            other => panic!("expected ContinueReturn, got {other:?}"),
        }
    }

    #[test]
    fn oneshot_draw_in_and_loop_rest_anchors_match_static_pose() {
        let draw_in_smil = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 12h16" stroke="currentColor" stroke-dasharray="20" stroke-dashoffset="20"><animate attributeName="stroke-dashoffset" values="20;0" dur="0.4s" fill="freeze"/></path></svg>"#;
        assert_eq!(svg_anim::inspect_svg_rest_anchor(draw_in_smil), RestAnchor::End);

        let transform_oneshot = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g><animateTransform attributeName="transform" type="rotate" values="0 12 12;15 12 12;0 12 12" dur="0.5s"/><path d="M4 12h16"/></g></svg>"#;
        assert_eq!(
            svg_anim::inspect_svg_rest_anchor(transform_oneshot),
            RestAnchor::Start
        );

        let pulse_loop = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="0"><animate attributeName="r" values="0;11" dur="1.2s" repeatCount="indefinite"/></circle></svg>"#;
        assert_eq!(
            svg_anim::inspect_svg_rest_anchor(pulse_loop),
            RestAnchor::LoopPhase(0.35)
        );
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
