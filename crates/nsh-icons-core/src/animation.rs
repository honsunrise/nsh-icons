//! Shared animation primitives and Stage 2 native frame playback for all icon sets.
//!
//! Any icon library — whether backed by AOT-compiled `VA01` scenes, sampled
//! vector keyframes, or physics-driven spring paths — can play frames smoothly
//! on every Native Shell platform using [`animated_compiled`], [`hover_compiled`],
//! [`animated_frames`], and [`hover_frames`].

#[cfg(feature = "nsh")]
use nsh_core::{
    element::{ImageSrc, IntoReactive},
    prelude::*,
};

#[cfg(feature = "nsh")]
use crate::{Icon, Rgb};
#[cfg(all(feature = "nsh", feature = "compiler"))]
use vecanim_ir::IrPayload;
pub use vecanim_ir::{
    AnimationSpec, Easing, PlaybackMode, PlaybackOptions, RepeatMode, RestAnchor,
    clip_playback_spec,
};
#[cfg(feature = "nsh")]
use vecanim_ir::{AssetFlags as IconFlags, CompiledAsset as CompiledIcon};

/// Computes the natural 1× proportional duration to finish a remaining forward segment
/// back to the static rest state without speeding up on hover leave.
#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
fn forward_settle_duration_secs(rem_frac: f32, full_span_secs: f32) -> f32 {
    (rem_frac.clamp(0.0, 1.0) * full_span_secs.max(0.05)).max(0.06)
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
#[derive(Clone, Copy, Debug, PartialEq)]
enum PhasedEnterPlan {
    HoldPeak,
    Forward {
        from: f32,
        forward_secs: f32,
    },
    RewindReturn {
        from_ret_phase: f32,
        rewind_secs: f32,
    },
}

#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
fn plan_phased_enter(
    from: f32,
    returning: bool,
    ret_phase: f32,
    has_return: bool,
    forward_ms: f32,
    reverse_ms: f32,
) -> PhasedEnterPlan {
    if returning && has_return {
        let p = ret_phase.clamp(0.0, 1.0);
        if p <= 0.001 {
            return PhasedEnterPlan::HoldPeak;
        }
        if p >= 0.999 {
            return PhasedEnterPlan::Forward {
                from: 0.0,
                forward_secs: reversible_duration_secs(0.0, 1.0, forward_ms),
            };
        }
        return PhasedEnterPlan::RewindReturn {
            from_ret_phase: p,
            rewind_secs: reversible_duration_secs(0.0, p, reverse_ms),
        };
    }
    let from = from.clamp(0.0, 1.0);
    if from >= 0.999 {
        PhasedEnterPlan::HoldPeak
    } else {
        PhasedEnterPlan::Forward {
            from,
            forward_secs: reversible_duration_secs(from, 1.0, forward_ms),
        }
    }
}

#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
fn hover_frames_rest_anchor(spec: AnimationSpec, hi: usize) -> RestAnchor {
    if matches!(
        spec.mode,
        PlaybackMode::Phased { forward_count, .. } if spec.frame_count > forward_count
    ) && hi + 1 >= spec.frame_count
    {
        RestAnchor::End
    } else {
        RestAnchor::Start
    }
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
            return_secs: forward_settle_duration_secs(1.0 - p, rev_secs),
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
    CompleteForward {
        from: f32,
        duration_secs: f32,
    },
    CompleteForwardThenReturn {
        from: f32,
        forward_secs: f32,
        return_secs: f32,
    },
}

#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
fn plan_oneshot_leave(
    from: f32,
    triggered: bool,
    span_secs: f32,
    rest_anchor: RestAnchor,
    reset_on_end: bool,
) -> OneShotLeavePlan {
    let from = from.clamp(0.0, 1.0);
    if !triggered {
        return OneShotLeavePlan::ImmediateRest;
    }
    let needs_return = !reset_on_end && matches!(rest_anchor, RestAnchor::Start);
    if needs_return {
        let forward_secs = if from >= 0.999 {
            0.0
        } else {
            forward_settle_duration_secs(1.0 - from, span_secs)
        };
        let return_secs = forward_settle_duration_secs(1.0, span_secs);
        return OneShotLeavePlan::CompleteForwardThenReturn {
            from,
            forward_secs,
            return_secs,
        };
    }
    if from >= 0.999 {
        return OneShotLeavePlan::ImmediateRest;
    }
    let rem = 1.0 - from;
    OneShotLeavePlan::CompleteForward {
        from,
        duration_secs: forward_settle_duration_secs(rem, span_secs),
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
        duration_secs: forward_settle_duration_secs(rem, span_secs),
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
        // Read `settled` untracked so synchronous settlement inside an `effect`
        // never subscribes that effect to its own counter write.
        if let Some(cur) = untracked(|| h.settled.try_get()) {
            let _ = h.settled.try_set(cur.wrapping_add(1).max(1));
        }
    }
}

#[cfg(feature = "nsh")]
fn settle_if_pending(settled_cell: &std::cell::Cell<bool>, hooks: Option<PlaybackHooks>) {
    if settled_cell.replace(false) {
        notify_settled(hooks);
    }
}

/// Component-owner-scoped bounded timeout handle shared by both animated and static
/// double-buffered image views so ordinary `effect` re-runs never cancel active timeouts.
#[cfg(feature = "nsh")]
#[derive(Clone)]
struct DecodeTimeout {
    owner: Owner,
    task: std::rc::Rc<std::cell::RefCell<Option<Spawned<()>>>>,
}

#[cfg(feature = "nsh")]
impl DecodeTimeout {
    fn new() -> Self {
        Self {
            owner: Owner::current(),
            task: std::rc::Rc::new(std::cell::RefCell::new(None)),
        }
    }

    fn cancel(&self) {
        if let Some(prev) = self.task.borrow_mut().take() {
            prev.cancel();
        }
    }

    fn arm(&self, duration_ms: u64, on_fire: impl FnOnce() + 'static) {
        self.cancel();
        let task_cb = std::rc::Rc::clone(&self.task);
        let handle = self.owner.run(|| {
            set_timeout(std::time::Duration::from_millis(duration_ms), move || {
                let _ = task_cb.borrow_mut().take();
                on_fire();
            })
        });
        *self.task.borrow_mut() = Some(handle);
    }
}

#[cfg(feature = "nsh")]
const MAX_FRAME_BANK_BUILDS_PER_TICK: u8 = 1;
#[cfg(feature = "nsh")]
const MAX_FRAME_BANK_BUILD_BUDGET: std::time::Duration = std::time::Duration::from_micros(4000);
#[cfg(feature = "nsh")]
const MAX_ACTIVE_FRAME_SWAPS_PER_TICK: u8 = 4;

/// Fair O(1) cooperative budget limiting concurrent SVG frame swaps per VSync tick.
/// When 1..=4 animations play simultaneously (hover, Inspector), every animation swaps
/// every frame at full 60fps. When many icons play concurrently ("Play All"), players
/// take fair round-robin turns on their exact wall-clock timeline so the browser stays
/// locked at 60fps with zero dropped frames.
#[cfg(feature = "nsh")]
fn claim_frame_swap_slot(frame_ts: nsh_core::time::Instant, last_swapped_tick: &mut u64) -> bool {
    use std::cell::Cell;
    thread_local! {
        static SWAP_FRAME: Cell<Option<nsh_core::time::Instant>> = const { Cell::new(None) };
        static SWAP_TICK_SEQ: Cell<u64> = const { Cell::new(0) };
        static SWAP_USED: Cell<u8> = const { Cell::new(0) };
        static SWAP_CUR_WANTED: Cell<u32> = const { Cell::new(0) };
        static SWAP_PREV_WANTED: Cell<u32> = const { Cell::new(0) };
    }
    SWAP_FRAME.with(|f| {
        SWAP_TICK_SEQ.with(|seq| {
            SWAP_USED.with(|used| {
                SWAP_CUR_WANTED.with(|cur_w| {
                    SWAP_PREV_WANTED.with(|prev_w| {
                        if f.get() != Some(frame_ts) {
                            prev_w.set(cur_w.get());
                            cur_w.set(0);
                            used.set(0);
                            seq.set(seq.get().wrapping_add(1));
                            f.set(Some(frame_ts));
                        }
                        cur_w.set(cur_w.get().saturating_add(1));
                        let cur_seq = seq.get();
                        let stride =
                            (prev_w.get() as u64 / MAX_ACTIVE_FRAME_SWAPS_PER_TICK as u64).max(1);
                        let due = *last_swapped_tick == 0
                            || cur_seq.wrapping_sub(*last_swapped_tick) >= stride;
                        if due && used.get() < MAX_ACTIVE_FRAME_SWAPS_PER_TICK {
                            used.set(used.get() + 1);
                            *last_swapped_tick = cur_seq;
                            true
                        } else {
                            false
                        }
                    })
                })
            })
        })
    })
}

/// Cooperatively staggers heavy `FrameBank` builds across actual animation frames so sweeping
/// quickly across many icons never stacks dozens of 61-frame SVG generations into one tick.
///
/// Keying the per-frame budget to the timestamp yielded by `next_frame().await` ensures that
/// even if a synchronous build takes longer than a single VSync interval, remaining coroutines
/// woken in the same frame yield until a subsequent animation frame before building.
#[cfg(feature = "nsh")]
async fn prepare_frame_bank(
    gen_check: &std::rc::Rc<std::cell::Cell<u64>>,
    gen_id: u64,
    bank: &std::rc::Rc<std::cell::RefCell<Option<FrameBank>>>,
    build: &dyn Fn() -> FrameBank,
) -> Option<nsh_core::time::Instant> {
    use std::cell::Cell;
    thread_local! {
        static TICK_FRAME: Cell<Option<nsh_core::time::Instant>> = const { Cell::new(None) };
        static TICK_START: Cell<Option<nsh_core::time::Instant>> = const { Cell::new(None) };
        static TICK_BUILDS: Cell<u8> = const { Cell::new(0) };
    }
    let mut frame_ts = next_frame().await;
    if gen_check.get() != gen_id {
        return None;
    }
    if bank.borrow().is_none() {
        loop {
            if gen_check.get() != gen_id {
                return None;
            }
            let now = nsh_core::time::now();
            let acquired = TICK_FRAME.with(|t| {
                TICK_START.with(|s| {
                    TICK_BUILDS.with(|c| {
                        if t.get() != Some(frame_ts) {
                            t.set(Some(frame_ts));
                            s.set(Some(now));
                            c.set(1);
                            true
                        } else {
                            let elapsed_ok = s.get().is_none_or(|start| {
                                now.saturating_duration_since(start) < MAX_FRAME_BANK_BUILD_BUDGET
                            });
                            if c.get() < MAX_FRAME_BANK_BUILDS_PER_TICK && elapsed_ok {
                                c.set(c.get() + 1);
                                true
                            } else {
                                false
                            }
                        }
                    })
                })
            });
            if acquired {
                break;
            }
            frame_ts = next_frame().await;
        }
        if gen_check.get() != gen_id {
            return None;
        }
        ensure_frame_bank(bank, build);
        if gen_check.get() != gen_id {
            return None;
        }
    }
    Some(nsh_core::time::now().max(frame_ts))
}

#[cfg(feature = "nsh")]
fn ensure_frame_bank(
    bank: &std::rc::Rc<std::cell::RefCell<Option<FrameBank>>>,
    build: &dyn Fn() -> FrameBank,
) {
    if bank.borrow().is_none() {
        let built = build();
        *bank.borrow_mut() = Some(built);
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

#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ErrorOutcome {
    ActivePending(PendingLoad),
    LateBackSlot,
    Ignored,
}

/// Platform-independent double-buffer state machine guarding against stale
/// out-of-direction commits, same-URI reload deadlocks, late post-timeout recovery,
/// and failed decode callbacks.
#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
#[derive(Clone, Debug)]
struct DoubleBufferState {
    front: usize,
    shown: Option<usize>,
    pending: Option<PendingLoad>,
    ready: [bool; 2],
    slot_failed: [bool; 2],
    error_target: Option<Option<usize>>,
    timed_out_target: Option<Option<usize>>,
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
            slot_failed: [false, false],
            error_target: None,
            timed_out_target: None,
            next_req_id: 1,
        }
    }

    /// Marks the currently displayed frame index stale when an in-place frame-bank rebuild
    /// occurs (e.g. changing inspector color/stroke) while keeping `front` visible and
    /// preserving each slot's decoded readiness until the back slot loads the new style.
    fn invalidate_for_style_change(&mut self) {
        self.shown = None;
        self.pending = None;
        self.error_target = None;
        self.timed_out_target = None;
    }

    fn plan_update(
        &mut self,
        target: Option<usize>,
        playback_gen: u64,
        has_external_rest: bool,
        front_same_uri: bool,
        back_same_uri: bool,
    ) -> BufferAction {
        if self.error_target.is_some() && self.error_target != Some(target) {
            self.error_target = None;
        }
        if self.timed_out_target.is_some() && self.timed_out_target != Some(target) {
            self.timed_out_target = None;
        }
        if has_external_rest && target.is_none() {
            self.pending = None;
            self.shown = None;
            self.error_target = None;
            self.timed_out_target = None;
            return BufferAction::HandOffToExternalRest;
        }
        if self.pending.is_some() || target == self.shown {
            return BufferAction::Noop;
        }
        if self.error_target == Some(target) || self.timed_out_target == Some(target) {
            return BufferAction::Noop;
        }
        let cur_front = self.front;
        let back = 1 - cur_front;
        if front_same_uri && !self.slot_failed[cur_front] {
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
        if back_same_uri && self.slot_failed[back] {
            return BufferAction::Noop;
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
            self.slot_failed[back] = false;
            BufferAction::LoadIntoBack { pending }
        }
    }

    fn on_load(
        &mut self,
        slot: usize,
        current_playback_gen: u64,
        current_target: Option<usize>,
        slot_matches_current_target: bool,
    ) -> LoadOutcome {
        self.ready[slot] = true;
        self.slot_failed[slot] = false;
        if let Some(p) = self.pending {
            if p.slot != slot {
                return LoadOutcome::ReadyOnly;
            }
            self.pending = None;
            let still_valid = p.playback_gen == current_playback_gen || p.target == current_target;
            return if still_valid {
                self.front = slot;
                self.shown = p.target;
                self.error_target = None;
                self.timed_out_target = None;
                LoadOutcome::Commit {
                    slot,
                    target: p.target,
                }
            } else {
                LoadOutcome::DiscardStale
            };
        }
        // Recover cleanly when a slow decode completes after the bounded timeout expired
        // and the decoded slot still matches the active target.
        if slot_matches_current_target && self.shown != current_target {
            self.front = slot;
            self.shown = current_target;
            self.error_target = None;
            self.timed_out_target = None;
            return LoadOutcome::Commit {
                slot,
                target: current_target,
            };
        }
        LoadOutcome::ReadyOnly
    }

    fn clear_slot_failed(&mut self, slot: usize) {
        self.slot_failed[slot] = false;
    }

    fn on_error(&mut self, slot: usize) -> ErrorOutcome {
        self.ready[slot] = false;
        self.slot_failed[slot] = true;
        if let Some(p) = self.pending {
            if p.slot == slot {
                self.pending = None;
                self.error_target = Some(p.target);
                return ErrorOutcome::ActivePending(p);
            }
            return ErrorOutcome::Ignored;
        }
        if slot != self.front {
            if let Some(timed_out) = self.timed_out_target.take() {
                self.error_target = Some(timed_out);
            }
            return ErrorOutcome::LateBackSlot;
        }
        ErrorOutcome::Ignored
    }

    fn on_timeout(&mut self, req_id: u64) -> Option<PendingLoad> {
        let p = self.pending?;
        if p.req_id != req_id {
            return None;
        }
        self.pending = None;
        self.timed_out_target = Some(p.target);
        Some(p)
    }
}

#[cfg_attr(not(all(feature = "nsh", target_arch = "wasm32")), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StaticBufferAction {
    Noop,
    Clear,
    SyncFrontInPlace { front: usize, ready: bool },
    SwapToReadyBack { back: usize },
    AwaitInFlightBack { slot: usize, req_id: u64 },
    LoadIntoBack { slot: usize, req_id: u64 },
}

#[cfg_attr(not(all(feature = "nsh", target_arch = "wasm32")), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StaticLoadOutcome {
    Commit { slot: usize },
    DiscardStale,
    ReadyOnly,
}

#[cfg_attr(not(all(feature = "nsh", target_arch = "wasm32")), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StaticErrorOutcome {
    ActivePending { clear_slot: bool },
    LateBackSlot,
    Ignored,
}

/// Platform-independent double-buffer state machine for reactive single-image views
/// (`reactive_svg_view`), handling explicit `None` clearing, timeout/late-load recovery,
/// and post-timeout error retry cleanly.
#[cfg_attr(not(all(feature = "nsh", target_arch = "wasm32")), allow(dead_code))]
#[derive(Clone, Debug)]
struct StaticBufferState<T> {
    front: usize,
    shown: Option<T>,
    pending: Option<(usize, u64, T)>,
    ready: [bool; 2],
    slot_failed: [bool; 2],
    error_target: Option<T>,
    timed_out_target: Option<T>,
    next_req_id: u64,
}

#[cfg_attr(not(all(feature = "nsh", target_arch = "wasm32")), allow(dead_code))]
impl<T: Clone + PartialEq> StaticBufferState<T> {
    fn new() -> Self {
        Self {
            front: 0,
            shown: None,
            pending: None,
            ready: [false, false],
            slot_failed: [false, false],
            error_target: None,
            timed_out_target: None,
            next_req_id: 1,
        }
    }

    fn clear_slot_failed(&mut self, slot: usize) {
        self.slot_failed[slot] = false;
    }

    fn reset_for_key_change(&mut self) {
        if let Some((p_slot, _, _)) = self.pending.take() {
            // Park `front` on the in-flight slot so the next `LoadIntoBack`
            // writes to the idle opposite slot without colliding with a pending load.
            self.front = p_slot;
        } else {
            // No in-flight decode: flip `front` so the next `LoadIntoBack` (`1 - front`)
            // reuses the already-mounted slot in place without mounting a second `<img>`
            // node during VirtualList scrolling.
            self.front = 1 - self.front;
        }
        self.shown = None;
        self.error_target = None;
        self.timed_out_target = None;
    }

    fn plan_update(
        &mut self,
        target: Option<&T>,
        front_same_uri: bool,
        back_same_uri: bool,
    ) -> StaticBufferAction {
        let Some(target) = target else {
            self.pending = None;
            self.shown = None;
            self.error_target = None;
            self.timed_out_target = None;
            return StaticBufferAction::Clear;
        };
        if self.error_target.as_ref() != Some(target) {
            self.error_target = None;
        }
        if self.timed_out_target.as_ref() != Some(target) {
            self.timed_out_target = None;
        }
        if self.pending.is_some()
            || self.shown.as_ref() == Some(target)
            || self.error_target.as_ref() == Some(target)
            || self.timed_out_target.as_ref() == Some(target)
        {
            return StaticBufferAction::Noop;
        }
        let cur_front = self.front;
        let back = 1 - cur_front;
        if front_same_uri && self.ready[cur_front] {
            self.shown = Some(target.clone());
            return StaticBufferAction::SyncFrontInPlace {
                front: cur_front,
                ready: true,
            };
        }
        if front_same_uri && !self.slot_failed[cur_front] {
            let req_id = self.next_req_id;
            self.next_req_id = self.next_req_id.wrapping_add(1).max(1);
            self.pending = Some((cur_front, req_id, target.clone()));
            return StaticBufferAction::AwaitInFlightBack {
                slot: cur_front,
                req_id,
            };
        }
        if back_same_uri && self.ready[back] {
            self.front = back;
            self.shown = Some(target.clone());
            return StaticBufferAction::SwapToReadyBack { back };
        }
        if back_same_uri && self.slot_failed[back] {
            return StaticBufferAction::Noop;
        }
        let req_id = self.next_req_id;
        self.next_req_id = self.next_req_id.wrapping_add(1).max(1);
        self.pending = Some((back, req_id, target.clone()));
        if back_same_uri {
            StaticBufferAction::AwaitInFlightBack { slot: back, req_id }
        } else {
            self.ready[back] = false;
            self.slot_failed[back] = false;
            StaticBufferAction::LoadIntoBack { slot: back, req_id }
        }
    }

    fn on_load(
        &mut self,
        slot: usize,
        loaded_uri: T,
        current_target: Option<&T>,
    ) -> StaticLoadOutcome {
        self.ready[slot] = true;
        self.slot_failed[slot] = false;
        let Some(active_target) = current_target else {
            // Never commit a late decode while the caller has cleared the source to `None`.
            if self
                .pending
                .as_ref()
                .is_some_and(|(p_slot, _, _)| *p_slot == slot)
            {
                self.pending = None;
            }
            return StaticLoadOutcome::ReadyOnly;
        };
        let matches_pending = self
            .pending
            .as_ref()
            .is_some_and(|(p_slot, _, _)| *p_slot == slot);
        if matches_pending {
            self.pending = None;
            // If front is already displaying the latest target (e.g. rapid A -> B -> A scrub
            // before B decoded), drop B without briefly flashing stale B onto screen.
            if &loaded_uri != active_target && self.shown.as_ref() == Some(active_target) {
                return StaticLoadOutcome::DiscardStale;
            }
            self.front = slot;
            self.shown = Some(loaded_uri);
            self.error_target = None;
            self.timed_out_target = None;
            return StaticLoadOutcome::Commit { slot };
        }
        let late_recovery = self.pending.is_none()
            && active_target == &loaded_uri
            && self.shown.as_ref() != Some(&loaded_uri);
        if late_recovery {
            self.front = slot;
            self.shown = Some(loaded_uri);
            self.error_target = None;
            self.timed_out_target = None;
            return StaticLoadOutcome::Commit { slot };
        }
        StaticLoadOutcome::ReadyOnly
    }

    fn on_error(&mut self, slot: usize, failed_uri: T) -> StaticErrorOutcome {
        self.ready[slot] = false;
        self.slot_failed[slot] = true;
        let is_unshown_slot = self.front != slot || self.shown.is_none();
        if let Some((p_slot, _, _)) = self.pending {
            if p_slot == slot {
                self.pending = None;
                self.error_target = Some(failed_uri);
                return StaticErrorOutcome::ActivePending {
                    clear_slot: is_unshown_slot,
                };
            }
            if is_unshown_slot {
                return StaticErrorOutcome::LateBackSlot;
            }
            return StaticErrorOutcome::Ignored;
        }
        if is_unshown_slot {
            if self.timed_out_target.as_ref() == Some(&failed_uri) {
                self.timed_out_target = None;
                self.error_target = Some(failed_uri);
            }
            return StaticErrorOutcome::LateBackSlot;
        }
        StaticErrorOutcome::Ignored
    }

    fn on_timeout(&mut self, req_id: u64) -> bool {
        let Some((_, p_req, ref target)) = self.pending else {
            return false;
        };
        if p_req != req_id {
            return false;
        }
        let target = target.clone();
        self.pending = None;
        self.timed_out_target = Some(target);
        true
    }
}

/// Unified pure-vector 2× supersampling multiplier applied on Web (`wasm32`) to
/// `<filter>` / `<mask>` / `<pattern>` `<img>`-backed SVGs. Exact 2× -> 1× bilinear
/// downsampling stays within the 2×2 box-filter Nyquist band without requiring a GPU
/// `filter: blur(...)` pass while keeping WebKit `<mask>`/`<filter>` offscreen buffers Retina-crisp.
#[cfg(all(feature = "nsh", target_arch = "wasm32"))]
pub const WEB_AA_SUPERSAMPLE: f32 = 2.0;

/// Shared DOM `data-testid` hook on supersampled Web SVG wrappers.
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
    tint_current_color: bool,
    frame_tints: Option<Vec<bool>>,
}

#[cfg(feature = "nsh")]
impl FrameBank {
    fn frame_tint(&self, clamped: usize) -> bool {
        self.frame_tints
            .as_ref()
            .and_then(|v| v.get(clamped).copied())
            .unwrap_or(self.tint_current_color)
    }

    fn frame_for_single(&self, index: usize) -> Option<(usize, ImageSrc, bool)> {
        if self.frames.is_empty() {
            return None;
        }
        let clamped = index.min(self.frames.len() - 1);
        Some((
            clamped,
            self.frames[clamped].clone(),
            self.frame_tint(clamped),
        ))
    }
}

/// Tracks per-slot probe readiness and generation for Web mixed `currentColor`
/// SVGs so same-URI `bank_rev` rebuilds never discard an already-completed
/// browser image decode and stall waiting for a duplicate `on_load`.
#[cfg_attr(not(all(feature = "nsh", target_arch = "wasm32")), allow(dead_code))]
#[derive(Clone, Debug, Default)]
struct WebProbeTracker {
    loaded: [bool; 2],
    generation: [u64; 2],
}

#[cfg_attr(not(all(feature = "nsh", target_arch = "wasm32")), allow(dead_code))]
impl WebProbeTracker {
    fn begin_load(&mut self, slot: usize) -> u64 {
        self.loaded[slot] = false;
        self.generation[slot] = self.generation[slot].wrapping_add(1);
        self.generation[slot]
    }

    fn mark_loaded(&mut self, slot: usize) -> u64 {
        self.loaded[slot] = true;
        self.generation[slot]
    }

    fn clear_slot(&mut self, slot: usize) {
        self.loaded[slot] = false;
        self.generation[slot] = self.generation[slot].wrapping_add(1);
    }

    fn loaded_gen(&self, slot: usize) -> Option<u64> {
        self.loaded[slot].then_some(self.generation[slot])
    }

    fn is_current(&self, slot: usize, generation: u64) -> bool {
        self.loaded[slot] && self.generation[slot] == generation
    }
}

#[cfg(feature = "nsh")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CurrentColorMode {
    None,
    PureTint,
    Mixed { initial_pure: bool },
}

#[cfg(feature = "nsh")]
impl CurrentColorMode {
    const fn is_mixed(self) -> bool {
        matches!(self, Self::Mixed { .. })
    }

    const fn tints_initial(self) -> bool {
        matches!(self, Self::PureTint | Self::Mixed { initial_pure: true })
    }
}

#[cfg(feature = "nsh")]
fn compiled_current_color_mode(compiled: &CompiledIcon, color: Option<Rgb>) -> CurrentColorMode {
    if color.is_some() || compiled.is_no_derivatives() {
        return CurrentColorMode::None;
    }
    if compiled.is_pure_current_color() {
        CurrentColorMode::PureTint
    } else if compiled.flags.contains(IconFlags::MIXED_CURRENT_COLOR) {
        CurrentColorMode::Mixed {
            initial_pure: false,
        }
    } else {
        CurrentColorMode::None
    }
}

#[cfg(feature = "nsh")]
fn build_compiled_frame_bank(
    compiled: &CompiledIcon,
    total_frames: usize,
    clip: Option<(usize, usize)>,
    color: Option<Rgb>,
    stroke_width: Option<f32>,
    size_pt: f32,
    allow_rgba: bool,
) -> FrameBank {
    let eff_color = if compiled.supports_color() {
        color
    } else {
        None
    };
    let count = total_frames.max(2);
    let (lo, hi) = match clip {
        Some((l, h)) if !(l == 0 && h + 1 >= count) => (l.min(count - 1), h.min(count - 1)),
        _ => (0, count - 1),
    };
    let bleed = compiled.anim.map_or(0.0, |a| a.bleed_fraction);
    let mut frames = Vec::with_capacity(hi.saturating_sub(lo) + 1);
    let mut tint_any = false;
    let mut supersample = false;

    for i in lo..=hi {
        let t_ms = compiled.anim.map(|a| a.sample_time_ms_for_frame(i, count));
        let (src, raster, tint) = crate::nsh::compiled_frame_image_src(
            compiled,
            crate::render::RenderOptions {
                time_ms: t_ms,
                time_secs: None,
                color: eff_color,
                stroke_width,
                apply_bleed: true,
                white_tint_mask: false,
            },
            size_pt,
            allow_rgba,
        );
        supersample |= raster;
        tint_any |= tint;
        frames.push(src);
    }

    FrameBank {
        frames,
        bleed,
        supersample,
        tint_current_color: tint_any,
        frame_tints: None,
    }
}

#[cfg(feature = "nsh")]
fn static_fallback_view(
    initial: ImageSrc,
    supersample: bool,
    current_color: CurrentColorMode,
) -> View {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = current_color;
        let icon = if supersample {
            let factor = WEB_AA_SUPERSAMPLE;
            let off = 0.5 - factor * 0.5;
            svg(initial)
                .absolute()
                .accessible(false)
                .test_id(WEB_AA_SVG_TEST_ID)
                .top(relative(off))
                .left(relative(off))
                .size(relative(factor))
                .scale(1.0 / factor)
        } else {
            svg(initial)
                .absolute()
                .inset_0()
                .size_full()
                .accessible(false)
        };
        view()
            .size(px(24.0))
            .relative()
            .accessible(false)
            .child(icon)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if supersample {
            let img = image(initial)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(nsh_core::ResizeMode::Contain)
                .fade_duration(0.0)
                .accessible(false);
            let img = if current_color.tints_initial() {
                img.inline_style(crate::nsh::current_color_tint_style())
            } else {
                img
            };
            view()
                .size(px(24.0))
                .relative()
                .accessible(false)
                .child(img)
        } else {
            view().size(px(24.0)).relative().accessible(false).child(
                svg(initial)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .accessible(false),
            )
        }
    }
}

#[cfg(all(feature = "nsh", not(target_arch = "wasm32")))]
#[allow(clippy::too_many_arguments)]
fn double_buffered_view(
    initial: ImageSrc,
    initial_supersample: bool,
    current_color: CurrentColorMode,
    frames: std::rc::Rc<std::cell::RefCell<Option<FrameBank>>>,
    frame_index: Signal<Option<usize>>,
    playback_gen: std::rc::Rc<std::cell::Cell<u64>>,
    hooks: Option<PlaybackHooks>,
    bank_rev: Option<Signal<u64>>,
) -> View {
    if initial_supersample {
        return double_buffered_image_view(
            initial,
            frames,
            frame_index,
            playback_gen,
            hooks,
            bank_rev,
            current_color.tints_initial(),
            false,
        );
    }
    if let Some(h) = hooks {
        effect(move || {
            if let Some(rev) = bank_rev {
                let _ = rev.get();
            }
            let show = frame_index.get().is_some();
            if h.visible.get_untracked() != show {
                h.visible.set(show);
            }
        });
    }
    let initial_for_src = initial.clone();
    let frames_for_src = frames.clone();
    let frames_for_style = frames;
    view().size(px(24.0)).relative().accessible(false).child(
        svg(move || {
            if let Some(rev) = bank_rev {
                let _ = rev.get();
            }
            match frame_index.get() {
                None => initial_for_src.clone(),
                Some(index) => match frames_for_src.borrow().as_ref() {
                    Some(bank) if !bank.frames.is_empty() => {
                        bank.frames[index.min(bank.frames.len() - 1)].clone()
                    }
                    _ => initial_for_src.clone(),
                },
            }
        })
        .absolute()
        .accessible(false)
        .style_with(move |s| {
            if let Some(rev) = bank_rev {
                let _ = rev.get();
            }
            let b = match frame_index.get() {
                None => 0.0_f32,
                Some(_) => frames_for_style
                    .borrow()
                    .as_ref()
                    .map_or(0.0_f32, |bank| bank.bleed),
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
#[allow(clippy::too_many_arguments)]
fn double_buffered_view(
    initial: ImageSrc,
    _initial_supersample: bool,
    current_color: CurrentColorMode,
    frames: std::rc::Rc<std::cell::RefCell<Option<FrameBank>>>,
    frame_index: Signal<Option<usize>>,
    playback_gen: std::rc::Rc<std::cell::Cell<u64>>,
    hooks: Option<PlaybackHooks>,
    bank_rev: Option<Signal<u64>>,
) -> View {
    match current_color {
        CurrentColorMode::Mixed { .. } => double_buffered_web_svg_view(
            initial,
            frames,
            frame_index,
            playback_gen,
            hooks,
            bank_rev,
        ),
        CurrentColorMode::PureTint => double_buffered_image_view(
            initial,
            frames,
            frame_index,
            playback_gen,
            hooks,
            bank_rev,
            true,
            true,
        ),
        CurrentColorMode::None => double_buffered_image_view(
            initial,
            frames,
            frame_index,
            playback_gen,
            hooks,
            bank_rev,
            false,
            true,
        ),
    }
}

/// Double-buffered `svg(...)` player for Web (`wasm32`) reserved for mixed SVGs
/// combining `currentColor` with fixed chromatic paints (where monochrome
/// `tintColor` would flatten the fixed accents).
///
/// Uses a companion hidden `image(...)` probe per slot together with
/// [`DoubleBufferState`], [`WebProbeTracker`], and [`DecodeTimeout`] so swaps
/// wait for genuine browser SVG parse/decode confirmation + post-`svgInColor`
/// frame settle, preserve already-decoded probes across same-URI `bank_rev`
/// rebuilds, recover on decode errors, and preserve the committed front layer on
/// timeout.
#[cfg(all(feature = "nsh", target_arch = "wasm32"))]
fn double_buffered_web_svg_view(
    initial: ImageSrc,
    frames: std::rc::Rc<std::cell::RefCell<Option<FrameBank>>>,
    frame_index: Signal<Option<usize>>,
    playback_gen: std::rc::Rc<std::cell::Cell<u64>>,
    hooks: Option<PlaybackHooks>,
    bank_rev: Option<Signal<u64>>,
) -> View {
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    let owner = Owner::current();
    let has_external_rest = hooks.is_some();
    let (init_slot0, init_slot1) = if has_external_rest {
        (ImageSrc::from(""), ImageSrc::from(""))
    } else {
        (initial.clone(), ImageSrc::from(""))
    };
    let sources = [signal(init_slot0.clone()), signal(init_slot1.clone())];
    let probe_sources = [signal(init_slot0), signal(init_slot1)];
    let slot_bleed = [signal(0.0_f32), signal(0.0_f32)];
    let front = signal(0_usize);
    let draw_tick = signal(0_u64);
    let state = Rc::new(RefCell::new(DoubleBufferState::new()));
    let probes = Rc::new(RefCell::new(WebProbeTracker::default()));
    let timeout = DecodeTimeout::new();
    let last_bank_rev = Rc::new(Cell::new(bank_rev.map_or(0, |rev| rev.get_untracked())));

    let cancel_timeout = {
        let timeout = timeout.clone();
        move || timeout.cancel()
    };

    let arm_timeout = {
        let state = Rc::clone(&state);
        let timeout = timeout.clone();
        move |req_id: u64| {
            let state_to = Rc::clone(&state);
            timeout.arm(DOUBLE_BUFFER_LOAD_TIMEOUT_MS, move || {
                let timed_out = state_to.borrow_mut().on_timeout(req_id);
                if let Some(p) = timed_out {
                    if p.target.is_none()
                        && let Some(h) = hooks
                    {
                        let _ = h.visible.try_set(false);
                    }
                    if let Some(cur) = untracked(|| draw_tick.try_get()) {
                        let _ = draw_tick.try_set(cur.wrapping_add(1));
                    }
                }
            });
        }
    };

    let schedule_slot_commit = {
        let state = Rc::clone(&state);
        let probes = Rc::clone(&probes);
        let playback_gen = Rc::clone(&playback_gen);
        let frames = Rc::clone(&frames);
        let initial = initial.clone();
        let cancel_timeout = cancel_timeout.clone();
        move |slot: usize, expected_gen: u64| {
            let state_done = Rc::clone(&state);
            let probes_done = Rc::clone(&probes);
            let gen_done = Rc::clone(&playback_gen);
            let frames_done = Rc::clone(&frames);
            let initial_done = initial.clone();
            let cancel_done = cancel_timeout.clone();
            let source = sources[slot];
            owner.run(|| {
                spawn(async move {
                    // Allow `svgInColor` microtask + blob decode to settle after the raw SVG
                    // probe confirmed valid browser image decoding.
                    next_frame().await;
                    if !probes_done.borrow().is_current(slot, expected_gen) {
                        return;
                    }
                    let current_target = frame_index.get_untracked();
                    let slot_uri = source.get_untracked();
                    let slot_matches_current = match current_target {
                        None => !has_external_rest && slot_uri == initial_done,
                        Some(idx) => frames_done.borrow().as_ref().is_some_and(|bank| {
                            !bank.frames.is_empty()
                                && bank.frames[idx.min(bank.frames.len() - 1)] == slot_uri
                        }),
                    };
                    let outcome = state_done.borrow_mut().on_load(
                        slot,
                        gen_done.get(),
                        current_target,
                        slot_matches_current,
                    );
                    match outcome {
                        LoadOutcome::Commit { slot, target } => {
                            cancel_done();
                            batch(|| {
                                let _ = front.try_set(slot);
                                if let Some(h) = hooks {
                                    let _ = h.visible.try_set(target.is_some());
                                }
                                if let Some(cur) = untracked(|| draw_tick.try_get()) {
                                    let _ = draw_tick.try_set(cur.wrapping_add(1));
                                }
                            });
                        }
                        LoadOutcome::DiscardStale => {
                            cancel_done();
                            if let Some(cur) = untracked(|| draw_tick.try_get()) {
                                let _ = draw_tick.try_set(cur.wrapping_add(1));
                            }
                        }
                        LoadOutcome::ReadyOnly => {
                            if let Some(h) = hooks {
                                let show_now = {
                                    let st = state_done.borrow();
                                    st.front == slot && st.shown.is_some()
                                };
                                if show_now {
                                    let _ = h.visible.try_set(true);
                                }
                            }
                        }
                    }
                });
            });
        }
    };

    let state_for_draw = Rc::clone(&state);
    let probes_for_draw = Rc::clone(&probes);
    let gen_for_draw = Rc::clone(&playback_gen);
    let frames_for_draw = Rc::clone(&frames);
    let initial_for_draw = initial.clone();
    let cancel_timeout_draw = cancel_timeout.clone();
    let arm_timeout_draw = arm_timeout.clone();
    let schedule_draw = schedule_slot_commit.clone();
    let last_bank_rev_draw = Rc::clone(&last_bank_rev);
    effect(move || {
        let _tick = draw_tick.get();
        if let Some(rev_sig) = bank_rev {
            let cur_rev = rev_sig.get();
            if cur_rev != last_bank_rev_draw.get() {
                last_bank_rev_draw.set(cur_rev);
                cancel_timeout_draw();
                state_for_draw.borrow_mut().invalidate_for_style_change();
            }
        }
        let frame = frame_index.get();
        let (target_slot, source, target_bleed) = match frame {
            None => (None, initial_for_draw.clone(), 0.0_f32),
            Some(index) => {
                let bank_ref = frames_for_draw.borrow();
                let Some(bank) = bank_ref.as_ref() else {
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

        let set_bleed = |slot: usize| {
            if slot_bleed[slot].get_untracked().to_bits() != target_bleed.to_bits() {
                slot_bleed[slot].set(target_bleed);
            }
        };
        let set_visible = |h: PlaybackHooks, vis: bool| {
            if untracked(|| h.visible.try_get()) != Some(vis) {
                let _ = h.visible.try_set(vis);
            }
        };

        match action {
            BufferAction::Noop => {}
            BufferAction::HandOffToExternalRest => {
                cancel_timeout_draw();
                if let Some(h) = hooks {
                    set_visible(h, false);
                }
            }
            BufferAction::SyncFrontInPlace { front: f, target } => {
                let front_ready = state_for_draw.borrow().ready[f];
                batch(|| {
                    set_bleed(f);
                    if let Some(h) = hooks {
                        if target.is_some() && front_ready {
                            set_visible(h, true);
                        } else if target.is_none() {
                            set_visible(h, false);
                        }
                    }
                });
            }
            BufferAction::SwapToReadyBack { back, target } => {
                batch(|| {
                    set_bleed(back);
                    if front.get_untracked() != back {
                        front.set(back);
                    }
                    if let Some(h) = hooks {
                        set_visible(h, target.is_some());
                    }
                });
            }
            BufferAction::AwaitInFlightBack { pending } => {
                set_bleed(pending.slot);
                arm_timeout_draw(pending.req_id);
                if let Some(loaded_gen) = probes_for_draw.borrow().loaded_gen(pending.slot) {
                    schedule_draw(pending.slot, loaded_gen);
                }
            }
            BufferAction::LoadIntoBack { pending } => {
                probes_for_draw.borrow_mut().begin_load(pending.slot);
                batch(|| {
                    set_bleed(pending.slot);
                    sources[pending.slot].set(source.clone());
                    probe_sources[pending.slot].set(source);
                });
                arm_timeout_draw(pending.req_id);
            }
        }
    });

    let mut container = view().size(px(24.0)).relative().accessible(false);
    for slot in 0..2 {
        let source = sources[slot];
        let probe_source = probe_sources[slot];
        let probes_load = Rc::clone(&probes);
        let schedule_load = schedule_slot_commit.clone();
        let state_err = Rc::clone(&state);
        let probes_err = Rc::clone(&probes);
        let cancel_err = cancel_timeout.clone();

        let el = svg(source)
            .test_id(WEB_AA_SVG_TEST_ID)
            .absolute()
            .accessible(false)
            .style_with(move |s| {
                let b = slot_bleed[slot].get();
                let factor = WEB_AA_SUPERSAMPLE;
                let box_rel = (1.0 + 2.0 * b) * factor;
                let off_rel = 0.5 - box_rel * 0.5;
                let show = front.get() == slot;
                let s = if show {
                    s.opacity(1.0)
                } else {
                    s.opacity(0.0).invisible()
                };
                s.top(relative(off_rel))
                    .left(relative(off_rel))
                    .size(relative(box_rel))
                    .scale(1.0 / factor)
            });
        let probe = image(probe_source)
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .size(px(1.0))
            .opacity(0.0)
            .pointer_events(nsh_core::PointerEvents::None)
            .fade_duration(0.0)
            .accessible(false)
            .on_load(move |_: &Size<DevicePixels>| {
                let loaded_gen = probes_load.borrow_mut().mark_loaded(slot);
                schedule_load(slot, loaded_gen);
            })
            .on_error(move |_: &str| {
                let outcome = state_err.borrow_mut().on_error(slot);
                match outcome {
                    ErrorOutcome::ActivePending(p) => {
                        cancel_err();
                        let is_back = state_err.borrow().front != slot;
                        batch(|| {
                            if is_back {
                                probes_err.borrow_mut().clear_slot(slot);
                                source.set(ImageSrc::from(""));
                                probe_source.set(ImageSrc::from(""));
                                state_err.borrow_mut().clear_slot_failed(slot);
                            }
                            if p.target.is_none()
                                && let Some(h) = hooks
                            {
                                let _ = h.visible.try_set(false);
                            }
                            if let Some(cur) = untracked(|| draw_tick.try_get()) {
                                let _ = draw_tick.try_set(cur.wrapping_add(1));
                            }
                        });
                    }
                    ErrorOutcome::LateBackSlot => {
                        batch(|| {
                            probes_err.borrow_mut().clear_slot(slot);
                            source.set(ImageSrc::from(""));
                            probe_source.set(ImageSrc::from(""));
                            state_err.borrow_mut().clear_slot_failed(slot);
                        });
                    }
                    ErrorOutcome::Ignored => {}
                }
            });
        container = container.child(el).child(probe);
    }
    container
}

/// Shared flicker-free double-buffered `image(...)` player for Web (`wasm32`) and native
/// `<filter>`/`<mask>` (`resvg`) frames.
#[cfg(feature = "nsh")]
#[allow(clippy::too_many_arguments)]
fn double_buffered_image_view(
    initial: ImageSrc,
    frames: std::rc::Rc<std::cell::RefCell<Option<FrameBank>>>,
    frame_index: Signal<Option<usize>>,
    playback_gen: std::rc::Rc<std::cell::Cell<u64>>,
    hooks: Option<PlaybackHooks>,
    bank_rev: Option<Signal<u64>>,
    initial_tint: bool,
    web_supersample: bool,
) -> View {
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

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
    let slot_tint = [signal(initial_tint), signal(initial_tint)];
    let front = signal(0_usize);
    let draw_tick = signal(0_u64);
    let state = Rc::new(RefCell::new(DoubleBufferState::new()));
    let timeout = DecodeTimeout::new();
    let last_bank_rev = Rc::new(Cell::new(bank_rev.map_or(0, |rev| rev.get_untracked())));

    let cancel_timeout = {
        let timeout = timeout.clone();
        move || timeout.cancel()
    };

    let arm_timeout = {
        let state = Rc::clone(&state);
        let timeout = timeout.clone();
        move |req_id: u64| {
            let state_to = Rc::clone(&state);
            timeout.arm(DOUBLE_BUFFER_LOAD_TIMEOUT_MS, move || {
                let timed_out = state_to.borrow_mut().on_timeout(req_id);
                if let Some(p) = timed_out {
                    if p.target.is_none() {
                        if let Some(h) = hooks {
                            let _ = h.visible.try_set(false);
                        }
                    }
                    if let Some(cur) = untracked(|| draw_tick.try_get()) {
                        let _ = draw_tick.try_set(cur.wrapping_add(1));
                    }
                }
            });
        }
    };

    let state_for_draw = Rc::clone(&state);
    let gen_for_draw = Rc::clone(&playback_gen);
    let frames_for_draw = Rc::clone(&frames);
    let initial_for_draw = initial.clone();
    let cancel_timeout_draw = cancel_timeout.clone();
    let arm_timeout_draw = arm_timeout.clone();
    let last_bank_rev_draw = Rc::clone(&last_bank_rev);
    effect(move || {
        let _tick = draw_tick.get();
        if let Some(rev_sig) = bank_rev {
            let cur_rev = rev_sig.get();
            if cur_rev != last_bank_rev_draw.get() {
                last_bank_rev_draw.set(cur_rev);
                cancel_timeout_draw();
                state_for_draw.borrow_mut().invalidate_for_style_change();
            }
        }
        let frame = frame_index.get();
        let (target_slot, source, target_bleed, target_tint) = match frame {
            None => (None, initial_for_draw.clone(), 0.0_f32, initial_tint),
            Some(index) => {
                let bank_ref = frames_for_draw.borrow();
                let Some(bank) = bank_ref.as_ref() else {
                    return;
                };
                let Some((clamped, src, tint)) = bank.frame_for_single(index) else {
                    return;
                };
                (Some(clamped), src, bank.bleed, tint)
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

        let set_slot_meta = |slot: usize| {
            if slot_bleed[slot].get_untracked().to_bits() != target_bleed.to_bits() {
                slot_bleed[slot].set(target_bleed);
            }
            if slot_tint[slot].get_untracked() != target_tint {
                slot_tint[slot].set(target_tint);
            }
        };
        let set_visible = |h: PlaybackHooks, vis: bool| {
            if untracked(|| h.visible.try_get()) != Some(vis) {
                let _ = h.visible.try_set(vis);
            }
        };

        match action {
            BufferAction::Noop => {}
            BufferAction::HandOffToExternalRest => {
                cancel_timeout_draw();
                if let Some(h) = hooks {
                    set_visible(h, false);
                }
            }
            BufferAction::SyncFrontInPlace { front: f, target } => {
                let front_ready = state_for_draw.borrow().ready[f];
                batch(|| {
                    set_slot_meta(f);
                    if let Some(h) = hooks {
                        if target.is_some() && front_ready {
                            set_visible(h, true);
                        } else if target.is_none() {
                            set_visible(h, false);
                        }
                    }
                });
            }
            BufferAction::SwapToReadyBack { back, target } => {
                batch(|| {
                    set_slot_meta(back);
                    if front.get_untracked() != back {
                        front.set(back);
                    }
                    if let Some(h) = hooks {
                        set_visible(h, target.is_some());
                    }
                });
            }
            BufferAction::AwaitInFlightBack { pending } => {
                batch(|| {
                    set_slot_meta(pending.slot);
                });
                arm_timeout_draw(pending.req_id);
            }
            BufferAction::LoadIntoBack { pending } => {
                batch(|| {
                    set_slot_meta(pending.slot);
                    sources[pending.slot].set(source);
                });
                arm_timeout_draw(pending.req_id);
            }
        }
    });

    let mut container = view().size(px(24.0)).relative().accessible(false);
    for (slot, source) in sources.into_iter().enumerate() {
        let state_load = Rc::clone(&state);
        let gen_load = Rc::clone(&playback_gen);
        let frames_load = Rc::clone(&frames);
        let initial_load = initial.clone();
        let cancel_load = cancel_timeout.clone();
        let state_err = Rc::clone(&state);
        let cancel_err = cancel_timeout.clone();

        let img = image(source)
            .absolute()
            .object_fit(nsh_core::ResizeMode::Contain)
            .accessible(false)
            .fade_duration(0.0)
            .inline_style(move || {
                if slot_tint[slot].get() {
                    crate::nsh::current_color_tint_style()
                } else {
                    nsh_core::element::Style::default()
                }
            });

        #[cfg(target_arch = "wasm32")]
        let img = if web_supersample {
            img.test_id(WEB_AA_SVG_TEST_ID)
        } else {
            img
        };

        let img = img
            .style_with(move |s| {
                let b = slot_bleed[slot].get();
                let show = front.get() == slot;
                let s = if show {
                    s.opacity(1.0)
                } else {
                    s.opacity(0.0).invisible()
                };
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
                let slot_uri = source.get_untracked();
                let slot_matches_current = match current_target {
                    None => !has_external_rest && slot_uri == initial_load,
                    Some(idx) => frames_load.borrow().as_ref().is_some_and(|bank| {
                        bank.frame_for_single(idx)
                            .is_some_and(|(_, expected, _)| expected == slot_uri)
                    }),
                };
                let outcome = state_load.borrow_mut().on_load(
                    slot,
                    gen_load.get(),
                    current_target,
                    slot_matches_current,
                );
                match outcome {
                    LoadOutcome::Commit { slot, target } => {
                        cancel_load();
                        batch(|| {
                            front.set(slot);
                            if let Some(h) = hooks {
                                let _ = h.visible.try_set(target.is_some());
                            }
                            draw_tick.update(|v| *v = v.wrapping_add(1));
                        });
                    }
                    LoadOutcome::DiscardStale => {
                        cancel_load();
                        // Do not flip `front` to the stale frame; immediately schedule latest target.
                        draw_tick.update(|v| *v = v.wrapping_add(1));
                    }
                    LoadOutcome::ReadyOnly => {
                        if let Some(h) = hooks {
                            let show_now = {
                                let st = state_load.borrow();
                                st.front == slot && st.shown.is_some()
                            };
                            if show_now {
                                let _ = h.visible.try_set(true);
                            }
                        }
                    }
                }
            })
            .on_error(move |_: &str| {
                let outcome = state_err.borrow_mut().on_error(slot);
                match outcome {
                    ErrorOutcome::ActivePending(p) => {
                        cancel_err();
                        let is_back = state_err.borrow().front != slot;
                        batch(|| {
                            if web_supersample && is_back {
                                // Clear failed back slot URI so a later retry triggers a fresh load.
                                source.set(ImageSrc::from(""));
                                state_err.borrow_mut().clear_slot_failed(slot);
                            }
                            if p.target.is_none() {
                                if let Some(h) = hooks {
                                    let _ = h.visible.try_set(false);
                                }
                            }
                            draw_tick.update(|v| *v = v.wrapping_add(1));
                        });
                    }
                    ErrorOutcome::LateBackSlot => {
                        if web_supersample {
                            source.set(ImageSrc::from(""));
                            state_err.borrow_mut().clear_slot_failed(slot);
                        }
                    }
                    ErrorOutcome::Ignored => {}
                }
            });
        container = container.child(img);
    }
    container
}

/// Flicker-free reactive SVG view for live style editing (e.g. color pickers and stroke sliders).
///
/// On Web (`wasm32`), double-buffers across two persistent 4× supersampled `image(...)` slots
/// with component-scoped timeout recovery and late-load recovery so rapid `src` changes never
/// flash blank while `nsh.js` decodes the next SVG. On native targets, keeps a persistent
/// vector `svg(...)` or `resvg` `image(...)` node without tearing down the DOM on each update.
#[cfg(feature = "nsh")]
pub fn reactive_svg_view(
    source: impl IntoReactive<Option<ImageSrc>>,
    raster: impl IntoReactive<bool>,
    hidden: impl IntoReactive<bool>,
) -> View {
    reactive_keyed_svg_view::<()>(|| (), source, raster, hidden)
}

/// Keyed variant of [`reactive_svg_view`] for virtualized icon grids.
///
/// Updates where `key` stays equal (such as style engine presets, continuous shape sliders,
/// color/variant edits, or light/dark theme switches) keep the previous decoded SVG visible
/// in the front `<img>` slot until the back slot finishes `on_load`, eliminating blank flashes.
/// Updates where `key` changes (virtual-list slot recycling to a different icon) immediately
/// hide the previous item's graphic before decoding the new item.
#[cfg(feature = "nsh")]
pub fn reactive_keyed_svg_view<K: Clone + PartialEq + 'static>(
    key: impl IntoReactive<K>,
    source: impl IntoReactive<Option<ImageSrc>>,
    raster: impl IntoReactive<bool>,
    hidden: impl IntoReactive<bool>,
) -> View {
    let key = key.into_reactive();
    let source = source.into_reactive();
    let raster = raster.into_reactive();
    let hidden = hidden.into_reactive();

    #[cfg(target_arch = "wasm32")]
    {
        use std::{cell::RefCell, rc::Rc};

        let view_owner = Owner::current();
        let sources = [signal(ImageSrc::from("")), signal(ImageSrc::from(""))];
        let slot_mounted = [signal(false), signal(false)];
        let front = signal(0_usize);
        let has_loaded = signal(false);
        let draw_tick = signal(0_u64);
        let state = Rc::new(RefCell::new(StaticBufferState::<ImageSrc>::new()));
        let last_key = Rc::new(RefCell::new(None::<K>));
        let timeout = DecodeTimeout::new();

        let arm_timeout = {
            let state = Rc::clone(&state);
            let timeout = timeout.clone();
            move |req_id: u64| {
                let state_to = Rc::clone(&state);
                timeout.arm(DOUBLE_BUFFER_LOAD_TIMEOUT_MS, move || {
                    if !view_owner.is_live() {
                        return;
                    }
                    if state_to.borrow_mut().on_timeout(req_id) {
                        if let Some(cur) = untracked(|| draw_tick.try_get()) {
                            let _ = draw_tick.try_set(cur.wrapping_add(1));
                        }
                    }
                });
            }
        };

        {
            let state_draw = Rc::clone(&state);
            let last_key_draw = Rc::clone(&last_key);
            let timeout_draw = timeout.clone();
            let arm_draw = arm_timeout.clone();
            let key_draw = key.clone();
            let source_draw = source.clone();
            effect(move || {
                if !view_owner.is_live() || draw_tick.try_get().is_none() {
                    return;
                }
                let cur_key = key_draw.get();
                if !view_owner.is_live() {
                    return;
                }
                let target = source_draw.get();
                if !view_owner.is_live() {
                    return;
                }
                let key_changed = {
                    let mut prev = last_key_draw.borrow_mut();
                    let changed = prev.as_ref().is_some_and(|k| *k != cur_key);
                    *prev = Some(cur_key);
                    changed
                };
                if key_changed {
                    timeout_draw.cancel();
                    state_draw.borrow_mut().reset_for_key_change();
                }
                let (front_same, back_same) = match target.as_ref() {
                    Some(t) => {
                        let cur_front = state_draw.borrow().front;
                        let back = 1 - cur_front;
                        untracked(|| {
                            (
                                sources[cur_front].try_get().as_ref() == Some(t),
                                sources[back].try_get().as_ref() == Some(t),
                            )
                        })
                    }
                    None => (false, false),
                };
                // Drop `RefMut` before matching so signal updates never re-enter a live borrow.
                let action =
                    state_draw
                        .borrow_mut()
                        .plan_update(target.as_ref(), front_same, back_same);
                match action {
                    StaticBufferAction::Noop => {
                        if key_changed && untracked(|| has_loaded.try_get()) == Some(true) {
                            let _ = has_loaded.try_set(false);
                        }
                    }
                    StaticBufferAction::Clear => {
                        timeout_draw.cancel();
                        if untracked(|| has_loaded.try_get()) == Some(true) {
                            let _ = has_loaded.try_set(false);
                        }
                    }
                    StaticBufferAction::SyncFrontInPlace { front: f, ready } => {
                        batch(|| {
                            if untracked(|| front.try_get()) != Some(f) {
                                let _ = front.try_set(f);
                            }
                            let loaded = untracked(|| has_loaded.try_get()) == Some(true);
                            if ready && !loaded {
                                let _ = has_loaded.try_set(true);
                            } else if !ready && key_changed && loaded {
                                let _ = has_loaded.try_set(false);
                            }
                        });
                    }
                    StaticBufferAction::SwapToReadyBack { back } => {
                        batch(|| {
                            let _ = front.try_set(back);
                            if untracked(|| has_loaded.try_get()) != Some(true) {
                                let _ = has_loaded.try_set(true);
                            }
                        });
                    }
                    StaticBufferAction::AwaitInFlightBack { req_id, .. } => {
                        if key_changed && untracked(|| has_loaded.try_get()) == Some(true) {
                            let _ = has_loaded.try_set(false);
                        }
                        arm_draw(req_id);
                    }
                    StaticBufferAction::LoadIntoBack { slot, req_id } => {
                        batch(|| {
                            if key_changed && untracked(|| has_loaded.try_get()) == Some(true) {
                                let _ = has_loaded.try_set(false);
                            }
                            if untracked(|| slot_mounted[slot].try_get()) != Some(true) {
                                let _ = slot_mounted[slot].try_set(true);
                            }
                            if let Some(t) = target {
                                let _ = sources[slot].try_set(t);
                            }
                        });
                        arm_draw(req_id);
                    }
                }
            });
        }

        let mut container = view().size(px(24.0)).relative().accessible(false);
        for (slot, slot_src) in sources.into_iter().enumerate() {
            let mounted_sig = slot_mounted[slot];
            let state_slot = Rc::clone(&state);
            let timeout_slot = timeout.clone();
            let source_slot = source.clone();
            let hidden_slot = hidden.clone();
            let raster_slot = raster.clone();
            container = container.child(when(
                move || view_owner.is_live() && mounted_sig.try_get() == Some(true),
                move || {
                    let state_load = Rc::clone(&state_slot);
                    let timeout_load = timeout_slot.clone();
                    let source_load = source_slot.clone();
                    let state_err = Rc::clone(&state_slot);
                    let timeout_err = timeout_slot.clone();
                    let hidden_style = hidden_slot.clone();
                    let raster_style = raster_slot.clone();
                    image(slot_src)
                        .test_id(WEB_AA_SVG_TEST_ID)
                        .absolute()
                        .object_fit(nsh_core::ResizeMode::Contain)
                        .pointer_events(nsh_core::PointerEvents::None)
                        .fade_duration(0.0)
                        .accessible(false)
                        .style_with(move |s| {
                            let show = view_owner.is_live()
                                && has_loaded.try_get() == Some(true)
                                && !hidden_style.get()
                                && view_owner.is_live()
                                && front.try_get() == Some(slot);
                            let s = if show {
                                s.opacity(1.0)
                            } else {
                                s.opacity(0.0).invisible()
                            };
                            let use_ss = view_owner.is_live() && raster_style.get();
                            if use_ss {
                                let factor = WEB_AA_SUPERSAMPLE;
                                let off = 0.5 - factor * 0.5;
                                s.top(relative(off))
                                    .left(relative(off))
                                    .size(relative(factor))
                                    .scale(1.0 / factor)
                            } else {
                                s.top(px(0.0)).left(px(0.0)).size(relative(1.0)).scale(1.0)
                            }
                        })
                        .on_load(move |_: &Size<DevicePixels>| {
                            if !view_owner.is_live() {
                                return;
                            }
                            let Some(loaded_uri) = untracked(|| slot_src.try_get()) else {
                                return;
                            };
                            let current_target = untracked(|| source_load.get());
                            if !view_owner.is_live() {
                                return;
                            }
                            let outcome = state_load.borrow_mut().on_load(
                                slot,
                                loaded_uri,
                                current_target.as_ref(),
                            );
                            match outcome {
                                StaticLoadOutcome::Commit { slot } => {
                                    timeout_load.cancel();
                                    batch(|| {
                                        let _ = front.try_set(slot);
                                        let _ = has_loaded.try_set(true);
                                        if let Some(cur) = untracked(|| draw_tick.try_get()) {
                                            let _ = draw_tick.try_set(cur.wrapping_add(1));
                                        }
                                    });
                                }
                                StaticLoadOutcome::DiscardStale => {
                                    timeout_load.cancel();
                                }
                                StaticLoadOutcome::ReadyOnly => {}
                            }
                        })
                        .on_error(move |_: &str| {
                            if !view_owner.is_live() {
                                return;
                            }
                            let Some(failed_uri) = untracked(|| slot_src.try_get()) else {
                                return;
                            };
                            let outcome = state_err.borrow_mut().on_error(slot, failed_uri);
                            match outcome {
                                StaticErrorOutcome::ActivePending { clear_slot } => {
                                    timeout_err.cancel();
                                    batch(|| {
                                        if clear_slot {
                                            let _ = slot_src.try_set(ImageSrc::from(""));
                                            state_err.borrow_mut().clear_slot_failed(slot);
                                        }
                                        if let Some(cur) = untracked(|| draw_tick.try_get()) {
                                            let _ = draw_tick.try_set(cur.wrapping_add(1));
                                        }
                                    });
                                }
                                StaticErrorOutcome::LateBackSlot => {
                                    let _ = slot_src.try_set(ImageSrc::from(""));
                                    state_err.borrow_mut().clear_slot_failed(slot);
                                }
                                StaticErrorOutcome::Ignored => {}
                            }
                        })
                },
            ));
        }
        container
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = key;
        let view_owner = Owner::current();
        let source_for_has = source.clone();
        let has_src = computed(move || view_owner.is_live() && source_for_has.get().is_some());
        let needs_raster = computed(move || view_owner.is_live() && raster.get());
        let layer = dynamic(move || {
            if !view_owner.is_live() || has_src.try_get() != Some(true) {
                return view().into_element();
            }
            let source_inner = source.clone();
            let hidden_inner = hidden.clone();
            if needs_raster.try_get() == Some(true) {
                image(move || {
                    if !view_owner.is_live() {
                        return ImageSrc::from("");
                    }
                    source_inner.get().unwrap_or_else(|| ImageSrc::from(""))
                })
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(nsh_core::ResizeMode::Contain)
                .fade_duration(0.0)
                .accessible(false)
                .style_with(move |s| {
                    let show = view_owner.is_live() && !hidden_inner.get();
                    s.opacity(if show { 1.0 } else { 0.0 })
                })
                .into_element()
            } else {
                svg(move || {
                    if !view_owner.is_live() {
                        return ImageSrc::from("");
                    }
                    source_inner.get().unwrap_or_else(|| ImageSrc::from(""))
                })
                .absolute()
                .inset_0()
                .size_full()
                .accessible(false)
                .style_with(move |s| {
                    let show = view_owner.is_live() && !hidden_inner.get();
                    s.opacity(if show { 1.0 } else { 0.0 })
                })
                .into_element()
            }
        });
        view()
            .size(px(24.0))
            .relative()
            .accessible(false)
            .child(layer)
    }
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
        CurrentColorMode::None,
        spec,
        true,
        RestAnchor::Start,
        move || FrameBank {
            frames: build_frames(),
            bleed: 0.0,
            supersample: raster,
            tint_current_color: false,
            frame_tints: None,
        },
        active,
        hooks,
    )
}

#[cfg(feature = "nsh")]
#[allow(clippy::too_many_arguments)]
fn animated_frame_bank(
    initial: ImageSrc,
    initial_supersample: bool,
    current_color: CurrentColorMode,
    spec: AnimationSpec,
    repeat_loop: bool,
    rest_anchor: RestAnchor,
    build_frames: impl Fn() -> FrameBank + 'static,
    active: impl IntoReactive<bool>,
    hooks: Option<PlaybackHooks>,
) -> View {
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    let max_index = spec.frame_count.saturating_sub(1).max(1);
    let max_f32 = max_index as f32;
    let rest_pos = match (spec.mode, rest_anchor) {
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
    // `IntroLoop` always starts fresh triggers from 0.0 so the authored intro plays on first hover,
    // while `rest_pos` holds the steady-loop settle target on leave.
    let initial_pos = match spec.mode {
        PlaybackMode::IntroLoop { .. } => 0.0_f32,
        _ => rest_pos,
    };

    let active = active.into_reactive();
    let position = signal(initial_pos);
    let triggered = Rc::new(Cell::new(false));
    let settled_pending = Rc::new(Cell::new(false));
    let returning = Rc::new(Cell::new(false));
    let phased_ret_phase = Rc::new(Cell::new(0.0_f32));
    let loop_advanced = Rc::new(Cell::new(false));
    let frame_index = signal(None::<usize>);
    let task = stored(None::<Spawned<()>>);
    let generation = Rc::new(Cell::new(0_u64));
    let frames = Rc::new(RefCell::<Option<FrameBank>>::new(None));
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
        let settled_cell = settled_pending.clone();
        let returning_cell = returning.clone();
        let ret_phase_cell = phased_ret_phase.clone();
        let advanced_cell = loop_advanced.clone();

        if on {
            triggered_cell.set(true);
            settled_cell.set(true);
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
                        ensure_frame_bank(&prepare, &*builder);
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
                        settle_if_pending(&settled_cell, hooks);
                    }
                    return;
                }
                if on {
                    returning_cell.set(false);
                    if from >= 0.999 && prepare.borrow().is_some() {
                        frame_index.set(Some(max_index));
                        return;
                    }
                    let duration_secs = reversible_duration_secs(from, 1.0, forward_ms);
                    let handle = spawn(async move {
                        let Some(start) =
                            prepare_frame_bank(&gen_check, gen_id, &prepare, &*builder).await
                        else {
                            return;
                        };
                        let mut now = start;
                        loop {
                            let elapsed = now.saturating_duration_since(start).as_secs_f32();
                            let time = (elapsed / duration_secs).min(1.0);
                            let pos = from + (1.0 - from) * forward_easing.evaluate(time);
                            position.set(pos);
                            frame_index.set(Some((pos.clamp(0.0, 1.0) * max_f32).round() as usize));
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
                        settle_if_pending(&settled_cell, hooks);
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
                        let Some(first_start) =
                            prepare_frame_bank(&gen_check, gen_id, &prepare, &*builder).await
                        else {
                            return;
                        };
                        if fwd_secs > 0.0 {
                            let start = first_start;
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
                                settle_if_pending(&settled_cell, hooks);
                                break;
                            }
                            frame_index.set(Some((pos.clamp(0.0, 1.0) * max_f32).round() as usize));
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
                let ret_span = spec
                    .frame_count
                    .saturating_sub(forward_count)
                    .saturating_sub(1);
                let ret_f32 = ret_span as f32;
                if on {
                    if reduced {
                        ensure_frame_bank(&prepare, &*builder);
                        returning_cell.set(false);
                        ret_phase_cell.set(0.0);
                        position.set(1.0);
                        frame_index.set(Some(fwd_last));
                        return;
                    }
                    match plan_phased_enter(
                        untracked(|| position.get()),
                        returning_cell.get(),
                        ret_phase_cell.get(),
                        has_return,
                        forward_ms,
                        reverse_ms,
                    ) {
                        PhasedEnterPlan::HoldPeak => {
                            returning_cell.set(false);
                            ret_phase_cell.set(0.0);
                            position.set(1.0);
                            if prepare.borrow().is_some() {
                                frame_index.set(Some(fwd_last));
                                return;
                            }
                            let handle = spawn(async move {
                                if prepare_frame_bank(&gen_check, gen_id, &prepare, &*builder)
                                    .await
                                    .is_some()
                                {
                                    frame_index.set(Some(fwd_last));
                                }
                            });
                            task.replace(Some(handle));
                        }
                        PhasedEnterPlan::RewindReturn {
                            from_ret_phase,
                            rewind_secs,
                        } => {
                            returning_cell.set(true);
                            let handle = spawn(async move {
                                let Some(start) =
                                    prepare_frame_bank(&gen_check, gen_id, &prepare, &*builder)
                                        .await
                                else {
                                    return;
                                };
                                let mut now = start;
                                loop {
                                    let elapsed =
                                        now.saturating_duration_since(start).as_secs_f32();
                                    let t = (elapsed / rewind_secs).min(1.0);
                                    let phase = (from_ret_phase * (1.0 - t)).clamp(0.0, 1.0);
                                    ret_phase_cell.set(phase);
                                    position.set((1.0 - phase).clamp(0.0, 1.0));
                                    if t >= 1.0 {
                                        returning_cell.set(false);
                                        ret_phase_cell.set(0.0);
                                        position.set(1.0);
                                        frame_index.set(Some(fwd_last));
                                        break;
                                    }
                                    let idx = ret_start
                                        + ((phase * ret_f32).round() as usize).min(ret_span);
                                    frame_index.set(Some(idx));
                                    now = next_frame().await;
                                    if gen_check.get() != gen_id {
                                        break;
                                    }
                                }
                            });
                            task.replace(Some(handle));
                        }
                        PhasedEnterPlan::Forward { from, forward_secs } => {
                            returning_cell.set(false);
                            ret_phase_cell.set(0.0);
                            let handle = spawn(async move {
                                let Some(start) =
                                    prepare_frame_bank(&gen_check, gen_id, &prepare, &*builder)
                                        .await
                                else {
                                    return;
                                };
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
                                        break;
                                    }
                                }
                            });
                            task.replace(Some(handle));
                        }
                    }
                } else {
                    if reduced {
                        position.set(0.0);
                        returning_cell.set(false);
                        ret_phase_cell.set(0.0);
                        triggered_cell.set(false);
                        frame_index.set(None);
                        settle_if_pending(&settled_cell, hooks);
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
                            if settled_cell.replace(false) {
                                notify_settled(hooks);
                            }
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
                                    let elapsed =
                                        now.saturating_duration_since(start).as_secs_f32();
                                    let t = (elapsed / return_secs).min(1.0);
                                    let phase = (from_ret_phase + (1.0 - from_ret_phase) * t)
                                        .clamp(0.0, 1.0);
                                    ret_phase_cell.set(phase);
                                    position.set((1.0 - phase).clamp(0.0, 1.0));
                                    if t >= 1.0 {
                                        position.set(0.0);
                                        returning_cell.set(false);
                                        ret_phase_cell.set(0.0);
                                        triggered_cell.set(false);
                                        frame_index.set(None);
                                        settle_if_pending(&settled_cell, hooks);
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
                                let Some(first_start) =
                                    prepare_frame_bank(&gen_check, gen_id, &prepare, &*builder)
                                        .await
                                else {
                                    return;
                                };
                                if forward_secs > 0.0 {
                                    let start = first_start;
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
                                    let elapsed =
                                        now.saturating_duration_since(start).as_secs_f32();
                                    let phase = (elapsed / return_secs).min(1.0);
                                    ret_phase_cell.set(phase);
                                    position.set((1.0 - phase).clamp(0.0, 1.0));
                                    if phase >= 1.0 {
                                        position.set(0.0);
                                        returning_cell.set(false);
                                        ret_phase_cell.set(0.0);
                                        triggered_cell.set(false);
                                        frame_index.set(None);
                                        settle_if_pending(&settled_cell, hooks);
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
                    frame_index.set(None);
                    if !on {
                        triggered_cell.set(false);
                        settle_if_pending(&settled_cell, hooks);
                    }
                    return;
                }
                if on {
                    if from >= 0.999 && !reset_on_end && prepare.borrow().is_some() {
                        frame_index.set(Some(max_index));
                        return;
                    }
                    let start_pos = if from >= 0.999 { 0.0 } else { from };
                    let rem_secs = ((1.0 - start_pos) * span_secs).max(0.05);
                    let handle = spawn(async move {
                        let Some(start) =
                            prepare_frame_bank(&gen_check, gen_id, &prepare, &*builder).await
                        else {
                            return;
                        };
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
                                    // Clear `triggered_cell` so leaving later will not replay a
                                    // second cycle, while keeping `settled_cell` armed so leave
                                    // still emits `notify_settled(hooks)` to unmount the player.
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
                    match plan_oneshot_leave(
                        from,
                        triggered_cell.get(),
                        span_secs,
                        rest_anchor,
                        reset_on_end,
                    ) {
                        OneShotLeavePlan::ImmediateRest => {
                            position.set(0.0);
                            triggered_cell.set(false);
                            frame_index.set(None);
                            if settled_cell.replace(false) {
                                notify_settled(hooks);
                            }
                        }
                        OneShotLeavePlan::CompleteForward {
                            from,
                            duration_secs,
                        } => {
                            let handle = spawn(async move {
                                let Some(start) =
                                    prepare_frame_bank(&gen_check, gen_id, &prepare, &*builder)
                                        .await
                                else {
                                    return;
                                };
                                let mut now = start;
                                loop {
                                    let elapsed =
                                        now.saturating_duration_since(start).as_secs_f32();
                                    let t = (elapsed / duration_secs).min(1.0);
                                    let pos = (from + (1.0 - from) * t).clamp(0.0, 1.0);
                                    position.set(pos);
                                    if t >= 1.0 {
                                        position.set(0.0);
                                        triggered_cell.set(false);
                                        frame_index.set(None);
                                        settle_if_pending(&settled_cell, hooks);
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
                        OneShotLeavePlan::CompleteForwardThenReturn {
                            from,
                            forward_secs,
                            return_secs,
                        } => {
                            let handle = spawn(async move {
                                let Some(first_start) =
                                    prepare_frame_bank(&gen_check, gen_id, &prepare, &*builder)
                                        .await
                                else {
                                    return;
                                };
                                if forward_secs > 0.0 {
                                    let start = first_start;
                                    let mut now = start;
                                    loop {
                                        let elapsed =
                                            now.saturating_duration_since(start).as_secs_f32();
                                        let t = (elapsed / forward_secs).min(1.0);
                                        let pos = (from + (1.0 - from) * t).clamp(0.0, 1.0);
                                        position.set(pos);
                                        frame_index.set(Some(
                                            ((pos * max_f32).round() as usize).min(max_index),
                                        ));
                                        if t >= 1.0 {
                                            position.set(1.0);
                                            break;
                                        }
                                        now = next_frame().await;
                                        if gen_check.get() != gen_id {
                                            return;
                                        }
                                    }
                                }
                                let start = nsh_core::time::now();
                                let mut now = start;
                                loop {
                                    let elapsed =
                                        now.saturating_duration_since(start).as_secs_f32();
                                    let t = (elapsed / return_secs).min(1.0);
                                    let pos =
                                        (1.0 - Easing::EaseOutCubic.evaluate(t)).clamp(0.0, 1.0);
                                    position.set(pos);
                                    if t >= 1.0 {
                                        position.set(0.0);
                                        triggered_cell.set(false);
                                        frame_index.set(None);
                                        settle_if_pending(&settled_cell, hooks);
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
                    advanced_cell.set(false);
                    frame_index.set(None);
                    if !on {
                        triggered_cell.set(false);
                        settle_if_pending(&settled_cell, hooks);
                    }
                    return;
                }
                if on {
                    let handle = spawn(async move {
                        let Some(start) =
                            prepare_frame_bank(&gen_check, gen_id, &prepare, &*builder).await
                        else {
                            return;
                        };
                        let mut now = start;
                        loop {
                            let elapsed = now.saturating_duration_since(start).as_secs_f32();
                            if elapsed > 0.001 {
                                advanced_cell.set(true);
                            }
                            let phase = (from + elapsed / span_secs).rem_euclid(1.0);
                            position.set(phase);
                            frame_index.set(Some(loop_phase_to_frame(phase, max_index + 1)));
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
                        advanced_cell.get(),
                        span_secs,
                    ) {
                        LoopLeavePlan::ImmediateRest => {
                            position.set(rest_phase);
                            advanced_cell.set(false);
                            triggered_cell.set(false);
                            frame_index.set(None);
                            if settled_cell.replace(false) {
                                notify_settled(hooks);
                            }
                        }
                        LoopLeavePlan::CompleteForward {
                            from,
                            rem,
                            duration_secs,
                        } => {
                            let handle = spawn(async move {
                                let Some(start) =
                                    prepare_frame_bank(&gen_check, gen_id, &prepare, &*builder)
                                        .await
                                else {
                                    return;
                                };
                                let mut now = start;
                                loop {
                                    let elapsed =
                                        now.saturating_duration_since(start).as_secs_f32();
                                    if elapsed > 0.001 {
                                        advanced_cell.set(true);
                                    }
                                    let t = (elapsed / duration_secs).min(1.0);
                                    let pos = (from + rem * t).rem_euclid(1.0);
                                    position.set(pos);
                                    if t >= 1.0 {
                                        position.set(rest_phase);
                                        advanced_cell.set(false);
                                        triggered_cell.set(false);
                                        frame_index.set(None);
                                        settle_if_pending(&settled_cell, hooks);
                                        break;
                                    }
                                    frame_index.set(Some(loop_phase_to_frame(pos, max_index + 1)));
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
                let from = untracked(|| position.get()).clamp(0.0, 1.0);
                if reduced {
                    position.set(0.0);
                    advanced_cell.set(false);
                    frame_index.set(None);
                    if !on {
                        triggered_cell.set(false);
                        settle_if_pending(&settled_cell, hooks);
                    }
                    return;
                }
                let intro_secs = (intro_ms / 1000.0).max(0.05);
                let loop_secs = (loop_ms / 1000.0).max(0.05);
                let total_once_secs = intro_secs + loop_secs;
                let start_frame = (from * max_f32).round() as usize;
                let elapsed_offset = if !advanced_cell.get() {
                    0.0
                } else if start_frame < intro_end && intro_end > 0 {
                    (start_frame as f32 / intro_end as f32) * intro_secs
                } else {
                    intro_secs
                        + (start_frame.saturating_sub(loop_start) as f32 / loop_count as f32)
                            * loop_secs
                };
                if on {
                    if !repeat_loop
                        && from >= 0.999
                        && advanced_cell.get()
                        && prepare.borrow().is_some()
                    {
                        frame_index.set(Some(max_index));
                        return;
                    }
                    let handle = spawn(async move {
                        let Some(start) =
                            prepare_frame_bank(&gen_check, gen_id, &prepare, &*builder).await
                        else {
                            return;
                        };
                        let mut now = start;
                        loop {
                            let step_elapsed = now.saturating_duration_since(start).as_secs_f32();
                            if step_elapsed > 0.001 {
                                advanced_cell.set(true);
                            }
                            let elapsed = elapsed_offset + step_elapsed;
                            if !repeat_loop && elapsed >= total_once_secs {
                                position.set(1.0);
                                frame_index.set(Some(max_index));
                                break;
                            }
                            let idx = if elapsed < intro_secs && intro_end > 0 {
                                let phase = (elapsed / intro_secs).clamp(0.0, 1.0);
                                ((phase * intro_end as f32).floor() as usize).min(intro_end - 1)
                            } else {
                                let loop_elapsed = (elapsed - intro_secs).max(0.0);
                                let phase = if repeat_loop {
                                    (loop_elapsed % loop_secs) / loop_secs
                                } else {
                                    (loop_elapsed / loop_secs).clamp(0.0, 1.0)
                                };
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
                    if !triggered_cell.get()
                        || (!repeat_loop && from >= 0.999 && advanced_cell.get())
                    {
                        position.set(0.0);
                        advanced_cell.set(false);
                        triggered_cell.set(false);
                        frame_index.set(None);
                        settle_if_pending(&settled_cell, hooks);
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
                        let rem_phase = if !advanced_cell.get() {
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
                        position.set(0.0);
                        advanced_cell.set(false);
                        triggered_cell.set(false);
                        frame_index.set(None);
                        settle_if_pending(&settled_cell, hooks);
                        return;
                    }
                    let settle_secs = rem_timeline_secs.max(0.06);
                    let handle = spawn(async move {
                        let Some(start) =
                            prepare_frame_bank(&gen_check, gen_id, &prepare, &*builder).await
                        else {
                            return;
                        };
                        let mut now = start;
                        loop {
                            let elapsed_wall = now.saturating_duration_since(start).as_secs_f32();
                            if elapsed_wall > 0.001 {
                                advanced_cell.set(true);
                            }
                            let t = (elapsed_wall / settle_secs).min(1.0);
                            if t >= 1.0 {
                                // Reset to 0.0 so the next hover replays the intro cleanly.
                                position.set(0.0);
                                advanced_cell.set(false);
                                triggered_cell.set(false);
                                frame_index.set(None);
                                settle_if_pending(&settled_cell, hooks);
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
        current_color,
        frames,
        frame_index,
        gen_for_view,
        hooks,
        None,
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
        CurrentColorMode::None,
        spec,
        move || FrameBank {
            frames: build_frames(),
            bleed: 0.0,
            supersample: false,
            tint_current_color: false,
            frame_tints: None,
        },
        play_seq,
    )
}

#[cfg(feature = "nsh")]
#[allow(clippy::too_many_arguments)]
fn replay_frame_bank(
    initial: ImageSrc,
    initial_supersample: bool,
    current_color: CurrentColorMode,
    spec: AnimationSpec,
    build_frames: impl Fn() -> FrameBank + 'static,
    play_seq: impl IntoReactive<u64>,
) -> View {
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    let play_seq = play_seq.into_reactive();
    let frame_index = signal(None::<usize>);
    let task = stored(None::<Spawned<()>>);
    let generation = Rc::new(Cell::new(0_u64));
    let gen_for_view = generation.clone();
    let frames = Rc::new(RefCell::<Option<FrameBank>>::new(None));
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

        ensure_frame_bank(&prepare, &build_frames);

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
                        frame_index.set(Some(
                            ((pos.clamp(0.0, 1.0) * max_f32).round() as usize).min(max_index),
                        ));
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
                let ret_span = spec
                    .frame_count
                    .saturating_sub(forward_count)
                    .saturating_sub(1);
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
                            let phase =
                                ((elapsed - fwd_secs - dwell_secs) / rev_secs).clamp(0.0, 1.0);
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
                        frame_index.set(Some(loop_phase_to_frame(phase, max_index + 1)));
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
                                + ((phase * loop_count as f32).floor() as usize).min(loop_count - 1)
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
        current_color,
        frames,
        frame_index,
        gen_for_view,
        None,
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
    scrub_frames_with_hooks(
        initial,
        raster,
        spec,
        build_frames,
        playing,
        current_frame,
        options,
        play_trigger,
        None,
    )
}

/// Like [`scrub_frames_with_raster`], attaching optional [`PlaybackHooks`] so a host stage
/// can keep an existing static preview visible until the scrubber player decodes its frame.
#[cfg(feature = "nsh")]
#[allow(clippy::too_many_arguments)]
pub fn scrub_frames_with_hooks(
    initial: ImageSrc,
    raster: bool,
    spec: AnimationSpec,
    build_frames: impl Fn() -> Vec<ImageSrc> + 'static,
    playing: Signal<bool>,
    current_frame: Signal<usize>,
    options: impl IntoReactive<PlaybackOptions>,
    play_trigger: impl IntoReactive<u64>,
    hooks: Option<PlaybackHooks>,
) -> View {
    scrub_frame_bank(
        initial,
        raster,
        CurrentColorMode::None,
        spec,
        move || FrameBank {
            frames: build_frames(),
            bleed: 0.0,
            supersample: raster,
            tint_current_color: false,
            frame_tints: None,
        },
        playing,
        current_frame,
        options,
        play_trigger,
        hooks,
        None,
    )
}

/// Like [`scrub_frames_with_hooks`], rebuilding the cached frame bank in-place whenever
/// `bank_rev` increments so live style edits (color, stroke width, variant) update the active
/// frame smoothly without unmounting the player or losing playback state.
#[cfg(feature = "nsh")]
#[allow(clippy::too_many_arguments)]
pub fn scrub_frames_reactive(
    initial: ImageSrc,
    raster: bool,
    spec: AnimationSpec,
    build_frames: impl Fn() -> Vec<ImageSrc> + 'static,
    playing: Signal<bool>,
    current_frame: Signal<usize>,
    options: impl IntoReactive<PlaybackOptions>,
    play_trigger: impl IntoReactive<u64>,
    hooks: Option<PlaybackHooks>,
    bank_rev: Signal<u64>,
) -> View {
    scrub_frame_bank(
        initial,
        raster,
        CurrentColorMode::None,
        spec,
        move || FrameBank {
            frames: build_frames(),
            bleed: 0.0,
            supersample: raster,
            tint_current_color: false,
            frame_tints: None,
        },
        playing,
        current_frame,
        options,
        play_trigger,
        hooks,
        Some(bank_rev),
    )
}

/// Resolves the initial raw easing phase `[0.0, 1.0]` when resuming a `Reversible`
/// timeline, reusing the cached phase only when `(lo, hi, frame_idx, dir)` all match.
#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
fn resolve_reversible_resume_phase(
    cached: Option<(usize, usize, usize, f32, f32)>,
    lo: usize,
    hi: usize,
    pos: f32,
    frame_idx: usize,
    dir: f32,
    forward_easing: Easing,
    reverse_easing: Easing,
) -> f32 {
    if let Some((saved_lo, saved_hi, saved_idx, saved_dir, saved_phase)) = cached
        && saved_lo == lo
        && saved_hi == hi
        && saved_idx == frame_idx
        && saved_dir.signum() == dir.signum()
    {
        return saved_phase.clamp(0.0, 1.0);
    }
    let span = hi.saturating_sub(lo).max(1) as f32;
    let geo = ((pos - lo as f32) / span).clamp(0.0, 1.0);
    if dir > 0.0 {
        forward_easing.invert(geo)
    } else {
        1.0 - reverse_easing.invert(1.0 - geo)
    }
}

#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
fn reversible_clipped_pass_secs(
    phase_ms: f32,
    total_frames: usize,
    lo: usize,
    hi: usize,
    speed: f32,
) -> f32 {
    let last_idx = total_frames.saturating_sub(1).max(1);
    let span_ratio = ((hi.saturating_sub(lo)).max(1) as f32 / last_idx as f32).clamp(0.05, 1.0);
    ((phase_ms / 1000.0).max(0.05) * span_ratio / speed.max(1e-4)).max(0.05)
}

fn phased_clipped_raw_ms(
    forward_ms: f32,
    reverse_ms: f32,
    forward_count: usize,
    total_frames: usize,
    lo: usize,
    hi: usize,
    loops: bool,
) -> f32 {
    let fwd_ms = forward_ms.max(50.0);
    let rev_ms = reverse_ms.max(50.0);
    let fwd_total = forward_count.clamp(1, total_frames.max(1));
    if loops {
        let rev_total = total_frames.saturating_sub(fwd_total).max(1);
        let fwd_in = (hi + 1).min(fwd_total).saturating_sub(lo);
        let rev_in = (hi + 1).saturating_sub(lo.max(fwd_total));
        fwd_ms * (fwd_in as f32 / fwd_total as f32) + rev_ms * (rev_in as f32 / rev_total as f32)
    } else {
        let last = total_frames.saturating_sub(1);
        let fwd_last = fwd_total.saturating_sub(1).min(last);
        let fwd_span_in = hi.min(fwd_last).saturating_sub(lo);
        let rev_span_total = total_frames.saturating_sub(fwd_total);
        let rev_span_in = hi.saturating_sub(lo.max(fwd_last));
        let fwd_part = if fwd_last > 0 {
            fwd_ms * (fwd_span_in as f32 / fwd_last as f32)
        } else {
            0.0
        };
        let rev_part = if rev_span_total > 0 {
            rev_ms * (rev_span_in as f32 / rev_span_total as f32)
        } else {
            0.0
        };
        fwd_part + rev_part
    }
}

#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
fn loop_phase_to_frame(phase: f32, frame_count: usize) -> usize {
    let count = frame_count.max(1);
    ((phase.rem_euclid(1.0) * count as f32).floor() as usize).min(count - 1)
}

/// Advances a continuous `IntroLoop` scrubber position by `dt` seconds within
/// `[lo, hi]`, returning `(next_pos, frame_index, finished)`.
///
/// Looping ranges use inclusive frame counts (`hi - wrap_lo + 1`) and `floor()`
/// sampling so 2-frame and N-frame loop windows give every frame equal duration
/// instead of aliasing onto a single frame.
///
/// - When `hi < intro_frames` (clipped strictly inside the intro): looping wraps
///   across `lo..=hi`.
/// - When `lo < intro_frames && hi == intro_frames` (clipped to the intro plus
///   the single opening loop frame): holds on `hi` once the intro completes,
///   matching `animated_svg_with` / TSX instead of replaying the intro.
/// - When `hi > intro_frames`: looping wraps across `lo.max(intro_frames)..=hi`.
#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
#[allow(clippy::too_many_arguments)]
fn step_intro_loop_scrub(
    mut pos: f32,
    mut dt: f32,
    speed: f32,
    lo: usize,
    hi: usize,
    loops: bool,
    intro_ms: f32,
    loop_ms: f32,
    intro_frames: usize,
    total_frames: usize,
) -> (f32, usize, bool) {
    let lo_f = lo as f32;
    let hi_f = hi as f32;
    if pos < lo_f {
        pos = lo_f;
    }
    let intro_end_f = intro_frames.min(total_frames) as f32;
    let rem_intro = (hi + 1).min(intro_frames).saturating_sub(lo);
    let rem_loop = (hi + 1).saturating_sub(lo.max(intro_frames));
    let orig_loop = total_frames.saturating_sub(intro_frames).max(1) as f32;
    let eff_speed = speed.max(1e-4);

    // When clipped strictly inside a single phase in `Once` mode, `clip_playback_spec`
    // maps to `OneShot` over `(hi - lo)` intervals with `round()` sampling; match it
    // frame-for-frame so hover/TSX and timeline players stay identical.
    if !loops && (hi < intro_frames || lo >= intro_frames) {
        let seg_secs = if hi < intro_frames {
            (intro_ms * (rem_intro as f32 / intro_frames.max(1) as f32) / eff_speed).max(50.0)
                / 1000.0
        } else {
            (loop_ms * (rem_loop as f32 / orig_loop) / eff_speed).max(50.0) / 1000.0
        };
        if dt > 0.0 && speed > 0.0 {
            let fps = hi.saturating_sub(lo).max(1) as f32 / seg_secs;
            pos += dt * fps;
        }
        if pos >= hi_f {
            return (hi_f, hi, true);
        }
        let idx = (pos.round() as usize).clamp(lo, hi);
        return (pos, idx, false);
    }

    let intro_fps = if rem_intro > 0 && intro_frames > 0 {
        let seg_secs =
            (intro_ms * (rem_intro as f32 / intro_frames as f32) / eff_speed).max(50.0) / 1000.0;
        rem_intro as f32 / seg_secs
    } else {
        (intro_frames as f32 / (intro_ms / 1000.0).max(0.05)) * eff_speed
    };
    let loop_fps = if rem_loop > 0 {
        let seg_secs = (loop_ms * (rem_loop as f32 / orig_loop) / eff_speed).max(50.0) / 1000.0;
        rem_loop as f32 / seg_secs
    } else {
        (orig_loop / (loop_ms / 1000.0).max(0.05)) * eff_speed
    };

    if dt > 0.0 && speed > 0.0 {
        if loops && hi < intro_frames && intro_frames > 0 {
            pos += dt * intro_fps;
        } else {
            if pos < intro_end_f && intro_frames > 0 {
                let dt_to_boundary = (intro_end_f - pos) / intro_fps.max(1e-4);
                if dt < dt_to_boundary {
                    pos += dt * intro_fps;
                    dt = 0.0;
                } else {
                    pos = intro_end_f;
                    dt -= dt_to_boundary;
                }
            }
            if dt > 0.0 {
                pos += dt * loop_fps;
            }
        }
    }

    if !loops {
        if pos >= (hi + 1) as f32 {
            return (hi_f, hi, true);
        }
        let idx = (pos.floor() as usize).clamp(lo, hi);
        return (pos, idx, false);
    }
    let loop_lo = lo.max(intro_frames);
    if loop_lo < hi {
        let wrap_lo = loop_lo as f32;
        let span = (hi - loop_lo + 1) as f32;
        if pos >= wrap_lo + span {
            pos = wrap_lo + (pos - wrap_lo).rem_euclid(span);
        }
    } else if hi < intro_frames {
        let span = (hi - lo + 1) as f32;
        if pos >= lo_f + span {
            pos = lo_f + (pos - lo_f).rem_euclid(span);
        }
    } else if pos >= hi_f {
        // Range ends on the single loop frame (`hi == intro_frames`): hold steady
        // after the intro finishes rather than replaying the intro.
        pos = hi_f;
    }
    let idx = (pos.floor() as usize).clamp(lo, hi);
    (pos, idx, false)
}

/// Advances a continuous `Phased` scrubber position by `dt` seconds within
/// `[lo, hi]`, returning `(next_pos, frame_index, finished)`.
///
/// Looping mode uses inclusive phase frame counts (`forward_count` on
/// `[0, forward_count)` and `total_frames - forward_count` on
/// `[forward_count, total_frames)`) and splits `dt` across both the
/// forward-to-reverse boundary and the wrap-around boundary so multi-cycle
/// playback maintains zero phase drift.
#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
#[allow(clippy::too_many_arguments)]
fn step_phased_scrub(
    mut pos: f32,
    mut dt: f32,
    speed: f32,
    lo: usize,
    hi: usize,
    loops: bool,
    forward_ms: f32,
    reverse_ms: f32,
    forward_count: usize,
    total_frames: usize,
) -> (f32, usize, bool) {
    let lo_f = lo as f32;
    let hi_f = hi as f32;
    if pos < lo_f {
        pos = lo_f;
    }
    let fwd_secs = (forward_ms / 1000.0).max(0.05);
    let rev_secs = (reverse_ms / 1000.0).max(0.05);
    let fwd_total = forward_count.clamp(1, total_frames.max(1));
    let rev_frames = total_frames.saturating_sub(fwd_total).max(1) as f32;
    // Match `clip_playback_spec`'s 50ms minimum pass duration for short clipped Phased ranges.
    let speed = if speed > 0.0 {
        let raw_ms = phased_clipped_raw_ms(
            forward_ms,
            reverse_ms,
            forward_count,
            total_frames,
            lo,
            hi,
            loops,
        );
        let eff_ms = (raw_ms / speed).max(50.0);
        if raw_ms > 0.0 && eff_ms > raw_ms / speed {
            raw_ms / eff_ms
        } else {
            speed
        }
    } else {
        speed
    };

    if !loops {
        if dt > 0.0 && speed > 0.0 {
            let last = total_frames.saturating_sub(1);
            let fwd_last = fwd_total.saturating_sub(1).min(last) as f32;
            let fwd_fps = if fwd_last > 0.0 {
                (fwd_last / fwd_secs) * speed
            } else {
                0.0
            };
            let rev_span = total_frames.saturating_sub(fwd_total) as f32;
            let rev_fps = if rev_span > 0.0 {
                (rev_span / rev_secs) * speed
            } else {
                0.0
            };
            if pos < fwd_last && fwd_fps > 0.0 {
                let dt_to_boundary = (fwd_last - pos) / fwd_fps;
                if dt <= dt_to_boundary {
                    pos += dt * fwd_fps;
                    dt = 0.0;
                } else {
                    pos = fwd_last;
                    dt -= dt_to_boundary;
                }
            }
            if dt > 0.0 && rev_fps > 0.0 {
                pos += dt * rev_fps;
            }
        }
        if pos >= hi_f {
            return (hi_f, hi, true);
        }
        let idx = (pos.floor() as usize).clamp(lo, hi);
        return (pos, idx, false);
    }

    let wrap_end = (hi + 1) as f32;
    if pos >= wrap_end {
        pos = lo_f + (pos - lo_f).rem_euclid(wrap_end - lo_f);
    }
    if dt > 0.0 && speed > 0.0 {
        let fwd_count = forward_count.clamp(1, total_frames.max(1)) as f32;
        let fwd_fps = ((fwd_count / fwd_secs) * speed).max(1e-4);
        let rev_fps = ((rev_frames / rev_secs) * speed).max(1e-4);
        let split = fwd_count.clamp(lo_f, wrap_end);
        let cycle_secs = (split - lo_f) / fwd_fps + (wrap_end - split) / rev_fps;
        if cycle_secs > 1e-6 {
            dt = dt.rem_euclid(cycle_secs);
            for _ in 0..4 {
                if dt <= 1e-7 {
                    break;
                }
                if pos < split {
                    let dt_to_end = (split - pos) / fwd_fps;
                    if dt < dt_to_end {
                        pos += dt * fwd_fps;
                        break;
                    }
                    dt -= dt_to_end;
                    pos = if split >= wrap_end - 1e-6 {
                        lo_f
                    } else {
                        split
                    };
                } else {
                    let dt_to_end = (wrap_end - pos) / rev_fps;
                    if dt < dt_to_end {
                        pos += dt * rev_fps;
                        break;
                    }
                    dt -= dt_to_end;
                    pos = lo_f;
                }
            }
        }
    }
    if pos >= wrap_end {
        pos = lo_f;
    }
    let idx = (pos.floor() as usize).clamp(lo, hi);
    (pos, idx, false)
}

#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
fn linear_scrub_fps(
    spec: AnimationSpec,
    opts: PlaybackOptions,
    lo: usize,
    hi: usize,
    loops: bool,
) -> f32 {
    let eff_secs = opts.effective_duration_secs(spec).max(0.05);
    let span = if loops {
        (hi - lo + 1) as f32
    } else {
        hi.saturating_sub(lo).max(1) as f32
    };
    span / eff_secs
}

#[cfg_attr(not(feature = "nsh"), allow(dead_code))]
fn step_linear_scrub(
    mut pos: f32,
    dt: f32,
    fps: f32,
    lo: usize,
    hi: usize,
    loops: bool,
) -> (f32, usize, bool) {
    let lo_f = lo as f32;
    let hi_f = hi as f32;
    if pos < lo_f {
        pos = lo_f;
    }
    pos += dt * fps;
    if !loops {
        if pos >= hi_f {
            return (hi_f, hi, true);
        }
        let idx = (pos.round() as usize).clamp(lo, hi);
        return (pos, idx, false);
    }
    let span = (hi - lo + 1) as f32;
    if pos >= lo_f + span {
        pos = lo_f + (pos - lo_f).rem_euclid(span);
    }
    let idx = (pos.floor() as usize).clamp(lo, hi);
    (pos, idx, false)
}

#[cfg(feature = "nsh")]
#[allow(clippy::too_many_arguments)]
fn scrub_frame_bank(
    initial: ImageSrc,
    initial_supersample: bool,
    current_color: CurrentColorMode,
    spec: AnimationSpec,
    build_frames: impl Fn() -> FrameBank + 'static,
    playing: Signal<bool>,
    current_frame: Signal<usize>,
    options: impl IntoReactive<PlaybackOptions>,
    play_trigger: impl IntoReactive<u64>,
    hooks: Option<PlaybackHooks>,
    bank_rev: Option<Signal<u64>>,
) -> View {
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    let options = options.into_reactive();
    let play_trigger = play_trigger.into_reactive();
    let frame_index = signal(None::<usize>);
    let task = stored(None::<Spawned<()>>);
    let generation = Rc::new(Cell::new(0_u64));
    let gen_for_view = generation.clone();
    let direction = Rc::new(Cell::new(1.0_f32));
    // Persists `(lo, hi, last_frame, last_dir, raw_phase)` so pause/resume continues smoothly
    // on the same range and recomputes phase whenever frame bounds change.
    let last_rev_phase: Rc<Cell<Option<(usize, usize, usize, f32, f32)>>> =
        Rc::new(Cell::new(None));
    let last_trigger = Rc::new(Cell::new(0_u64));
    let frames = Rc::new(RefCell::<Option<FrameBank>>::new(None));
    let prepare = frames.clone();
    let last_idx = spec.frame_count.saturating_sub(1).max(1);

    // Sync rendered view whenever `current_frame` updates (from playback OR user scrubbing).
    let prepare_for_sync = frames.clone();
    let sync_build = Rc::new(build_frames);
    let sync_build_play = sync_build.clone();
    let rebuilt_rev = bank_rev.map(|rev_sig| {
        let out = signal(0_u64);
        let last_seen = Rc::new(Cell::new(rev_sig.get_untracked()));
        let prepare_rebuild = frames.clone();
        let build_rebuild = sync_build.clone();
        let standalone = hooks.is_none();
        effect(move || {
            let cur = rev_sig.get();
            if cur == last_seen.get() {
                return;
            }
            last_seen.set(cur);
            // When backed by external `hooks` (e.g. a host static specimen layer), keep idle
            // players lazy until playback/scrubbing starts — and if a finished non-looping
            // animation is already resting on its exact static pose, hand back to the 1-SVG
            // static layer instead of synchronously rebuilding all 61 frames on slider drags.
            if !standalone && !playing.get_untracked() {
                let idx = untracked(|| current_frame.get()).min(last_idx);
                if is_external_rest_frame(spec, idx) {
                    let had_bank = prepare_rebuild.borrow().is_some();
                    if had_bank {
                        *prepare_rebuild.borrow_mut() = None;
                    }
                    let had_frame = frame_index.get_untracked().is_some();
                    if had_bank || had_frame {
                        batch(|| {
                            if had_frame {
                                frame_index.set(None);
                            }
                            out.update(|v| *v = v.wrapping_add(1));
                        });
                    }
                    return;
                }
            }
            if prepare_rebuild.borrow().is_some() || standalone {
                let next_bank = (build_rebuild)();
                *prepare_rebuild.borrow_mut() = Some(next_bank);
                batch(|| {
                    if standalone && frame_index.get_untracked().is_none() {
                        let idx = untracked(|| current_frame.get()).min(last_idx);
                        frame_index.set(Some(idx));
                    }
                    out.update(|v| *v = v.wrapping_add(1));
                });
            }
        });
        out
    });
    effect(move || {
        let idx = current_frame.get().min(last_idx);
        let reduced = reduce_motion();
        if idx == 0 && (!playing.get_untracked() || reduced) && prepare_for_sync.borrow().is_none()
        {
            if frame_index.get_untracked().is_some() {
                frame_index.set(None);
            }
            return;
        }
        // While playback is active and the bank has not been built yet, let the
        // async playback coroutine build it cooperatively via `prepare_frame_bank`
        // instead of stalling the click/mount frame synchronously.
        if playing.get_untracked() && !reduced && prepare_for_sync.borrow().is_none() {
            return;
        }
        ensure_frame_bank(&prepare_for_sync, &*sync_build);
        if frame_index.get_untracked() != Some(idx) {
            frame_index.set(Some(idx));
        }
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
            last_rev_phase.set(None);
            current_frame.set(start_pos);
        } else if start_pos <= init_lo
            || (trigger_changed && start_pos >= init_hi && !is_reversible)
        {
            direction.set(1.0);
        }
        let bank_ready_now = prepare.borrow().is_some();
        if bank_ready_now && frame_index.get_untracked() != Some(start_pos) {
            frame_index.set(Some(start_pos));
        }

        let dir_cell = direction.clone();
        let rev_phase_cell = last_rev_phase.clone();
        let options_for_task = options.clone();
        let prepare_task = prepare.clone();
        let build_task = sync_build_play.clone();
        let handle = spawn(async move {
            let mut prev_time = if bank_ready_now {
                nsh_core::time::now()
            } else {
                let Some(ts) =
                    prepare_frame_bank(&gen_check, gen_id, &prepare_task, &*build_task).await
                else {
                    return;
                };
                if frame_index.get_untracked() != Some(start_pos) {
                    let _ = frame_index.try_set(Some(start_pos));
                }
                ts
            };
            let mut pos = start_pos as f32;
            let mut dir = dir_cell.get();
            let mut dwell_remaining = 0.0_f32;
            let mut prev_bounds = (init_lo, init_hi);
            let mut rev_phase = if let PlaybackMode::Reversible {
                forward_easing,
                reverse_easing,
                ..
            } = spec.mode
            {
                resolve_reversible_resume_phase(
                    rev_phase_cell.get(),
                    init_lo,
                    init_hi,
                    pos,
                    start_pos,
                    dir,
                    forward_easing,
                    reverse_easing,
                )
            } else {
                0.0
            };

            let mut last_swapped_tick = 0_u64;
            loop {
                let now = next_frame().await;
                if gen_check.get() != gen_id {
                    break;
                }
                let dt = now
                    .saturating_duration_since(prev_time)
                    .as_secs_f32()
                    .min(0.1);
                prev_time = now;

                let opts = untracked(|| options_for_task.get());
                let (lo, hi) = opts.frame_bounds(spec.frame_count);
                let lo_f = lo as f32;
                let hi_f = hi as f32;
                let loops = opts.effective_loops(spec);
                let speed = opts.clamped_speed();

                if lo >= hi {
                    prev_bounds = (lo, hi);
                    pos = lo_f;
                    dwell_remaining = 0.0;
                    rev_phase = 0.0;
                    rev_phase_cell.set(None);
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

                let idx = match spec.mode {
                    PlaybackMode::Reversible {
                        forward_ms,
                        reverse_ms,
                        forward_easing,
                        reverse_easing,
                    } => {
                        if (lo, hi) != prev_bounds {
                            prev_bounds = (lo, hi);
                            pos = pos.clamp(lo_f, hi_f);
                            rev_phase = resolve_reversible_resume_phase(
                                None,
                                lo,
                                hi,
                                pos,
                                pos.round() as usize,
                                dir,
                                forward_easing,
                                reverse_easing,
                            );
                        }
                        let fwd_secs = reversible_clipped_pass_secs(
                            forward_ms,
                            spec.frame_count,
                            lo,
                            hi,
                            speed,
                        );
                        let rev_secs = reversible_clipped_pass_secs(
                            reverse_ms,
                            spec.frame_count,
                            lo,
                            hi,
                            speed,
                        );
                        if dir > 0.0 {
                            rev_phase = (rev_phase + dt / fwd_secs).min(1.0);
                            let eased = forward_easing.evaluate(rev_phase);
                            pos = lo_f + eased * (hi_f - lo_f);
                            if rev_phase >= 1.0 {
                                pos = hi_f;
                                current_frame.set(hi);
                                dir = -1.0;
                                dir_cell.set(dir);
                                rev_phase_cell.set(Some((lo, hi, hi, dir, 1.0)));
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
                                rev_phase_cell.set(Some((lo, hi, lo, dir, 0.0)));
                                if loops {
                                    dwell_remaining = (0.12 / speed).clamp(0.03, 0.25);
                                    continue;
                                } else {
                                    playing.set(false);
                                    break;
                                }
                            }
                        }
                        let cur_idx = (pos.clamp(lo_f, hi_f).round() as usize).clamp(lo, hi);
                        rev_phase_cell.set(Some((lo, hi, cur_idx, dir, rev_phase)));
                        cur_idx
                    }
                    PlaybackMode::Phased {
                        forward_ms,
                        reverse_ms,
                        forward_count,
                    } => {
                        let (next_pos, frame_idx, finished) = step_phased_scrub(
                            pos,
                            dt,
                            speed,
                            lo,
                            hi,
                            loops,
                            forward_ms,
                            reverse_ms,
                            forward_count,
                            spec.frame_count,
                        );
                        pos = next_pos;
                        if finished {
                            current_frame.set(hi);
                            playing.set(false);
                            break;
                        }
                        frame_idx
                    }
                    PlaybackMode::IntroLoop {
                        intro_ms,
                        loop_ms,
                        intro_frames,
                    } => {
                        let (next_pos, frame_idx, finished) = step_intro_loop_scrub(
                            pos,
                            dt,
                            speed,
                            lo,
                            hi,
                            loops,
                            intro_ms,
                            loop_ms,
                            intro_frames,
                            spec.frame_count,
                        );
                        pos = next_pos;
                        if finished {
                            current_frame.set(hi);
                            playing.set(false);
                            break;
                        }
                        frame_idx
                    }
                    PlaybackMode::OneShot { .. } | PlaybackMode::Loop { .. } => {
                        let frames_per_sec = linear_scrub_fps(spec, opts, lo, hi, loops);
                        let (next_pos, frame_idx, finished) =
                            step_linear_scrub(pos, dt, frames_per_sec, lo, hi, loops);
                        pos = next_pos;
                        if finished {
                            current_frame.set(hi);
                            playing.set(false);
                            break;
                        }
                        frame_idx
                    }
                };

                if untracked(|| current_frame.get()) != idx
                    && claim_frame_swap_slot(now, &mut last_swapped_tick)
                {
                    current_frame.set(idx);
                }
            }
        });
        task.replace(Some(handle));
    });

    double_buffered_view(
        initial,
        initial_supersample,
        current_color,
        frames,
        frame_index,
        gen_for_view,
        hooks,
        rebuilt_rev,
    )
}

#[cfg(feature = "nsh")]
fn is_external_rest_frame(spec: AnimationSpec, idx: usize) -> bool {
    let last_idx = spec.frame_count.saturating_sub(1);
    match spec.mode {
        PlaybackMode::Reversible { .. } => idx == 0,
        PlaybackMode::Phased { forward_count, .. } => {
            idx == 0 || (spec.frame_count > forward_count && idx == last_idx)
        }
        PlaybackMode::OneShot { .. }
        | PlaybackMode::Loop { .. }
        | PlaybackMode::IntroLoop { .. } => false,
    }
}

/// Default native raster point size for `animated_icon` / `hover_icon` when caller
/// scales the returned `View` via `.size(...)`.
#[cfg(feature = "nsh")]
const DEFAULT_ANIM_SIZE_PT: f32 = 32.0;

#[cfg(feature = "nsh")]
fn effective_icon_color(icon: Icon, color: Option<Rgb>) -> Option<Rgb> {
    if icon.is_no_derivatives() {
        None
    } else {
        color
    }
}

/// Animates a compiled `VA01` icon natively with custom [`PlaybackOptions`], stroke width,
/// and target display size (used for HiDPI Stage 2 `tiny-skia` rasterization on native).
#[cfg(feature = "nsh")]
#[allow(clippy::too_many_arguments)]
pub fn animated_compiled_with_hooks(
    compiled: CompiledIcon,
    color: Option<Rgb>,
    stroke_width: Option<f32>,
    size_pt: f32,
    playback: PlaybackOptions,
    active: impl IntoReactive<bool>,
    hooks: Option<PlaybackHooks>,
) -> View {
    let eff_color = if compiled.supports_color() {
        color
    } else {
        None
    };
    let (initial, initial_supersample, _) = crate::nsh::compiled_frame_image_src(
        &compiled,
        crate::render::RenderOptions {
            time_ms: None,
            time_secs: None,
            color: eff_color,
            stroke_width,
            apply_bleed: false,
            white_tint_mask: false,
        },
        size_pt,
        true,
    );
    let current_color = compiled_current_color_mode(&compiled, eff_color);
    let Some(anim) = compiled.anim else {
        return static_fallback_view(initial, initial_supersample, current_color);
    };
    let total_frames = anim.spec.frame_count;
    let (lo, hi) = playback.frame_bounds(total_frames);
    let (spec, repeat_loop) = clip_playback_spec(anim.spec, playback);
    let rest_anchor = if lo == 0 && hi + 1 >= total_frames {
        anim.rest_anchor
    } else if anim.rest_anchor == RestAnchor::End && hi + 1 >= total_frames {
        RestAnchor::End
    } else {
        RestAnchor::Start
    };
    let clip = if playback.is_default() {
        None
    } else {
        Some((lo, hi))
    };
    animated_frame_bank(
        initial,
        initial_supersample,
        current_color,
        spec,
        repeat_loop,
        rest_anchor,
        move || {
            build_compiled_frame_bank(
                &compiled,
                total_frames,
                clip,
                eff_color,
                stroke_width,
                size_pt,
                initial_supersample,
            )
        },
        active,
        hooks,
    )
}

/// Animates a compiled `VA01` icon while `active` is true using default playback options.
#[cfg(feature = "nsh")]
pub fn animated_compiled(
    compiled: CompiledIcon,
    color: Option<Rgb>,
    stroke_width: Option<f32>,
    size_pt: f32,
    active: impl IntoReactive<bool>,
) -> View {
    animated_compiled_with_hooks(
        compiled,
        color,
        stroke_width,
        size_pt,
        PlaybackOptions::default(),
        active,
        None,
    )
}

/// Self-triggered hover/focus/press animation for a compiled `VA01` icon with custom [`PlaybackOptions`].
#[cfg(feature = "nsh")]
pub fn hover_compiled_with(
    compiled: CompiledIcon,
    color: Option<Rgb>,
    stroke_width: Option<f32>,
    size_pt: f32,
    playback: PlaybackOptions,
) -> View {
    let hovered = signal(false);
    let focused = signal(false);
    let pressed = signal(false);
    attach_hover_triggers(
        hovered,
        focused,
        pressed,
        animated_compiled_with_hooks(
            compiled,
            color,
            stroke_width,
            size_pt,
            playback,
            move || hovered.get() || focused.get() || pressed.get(),
            None,
        ),
    )
}

/// Self-triggered hover/focus/press animation for a compiled `VA01` icon.
#[cfg(feature = "nsh")]
pub fn hover_compiled(
    compiled: CompiledIcon,
    color: Option<Rgb>,
    stroke_width: Option<f32>,
    size_pt: f32,
) -> View {
    hover_compiled_with(
        compiled,
        color,
        stroke_width,
        size_pt,
        PlaybackOptions::default(),
    )
}

/// Plays a compiled `VA01` icon driven by a monotonic replay counter.
#[cfg(feature = "nsh")]
pub fn replay_compiled(
    compiled: CompiledIcon,
    color: Option<Rgb>,
    stroke_width: Option<f32>,
    size_pt: f32,
    play_seq: impl IntoReactive<u64>,
) -> View {
    let eff_color = if compiled.supports_color() {
        color
    } else {
        None
    };
    let (initial, initial_supersample, _) = crate::nsh::compiled_frame_image_src(
        &compiled,
        crate::render::RenderOptions {
            time_ms: None,
            time_secs: None,
            color: eff_color,
            stroke_width,
            apply_bleed: false,
            white_tint_mask: false,
        },
        size_pt,
        true,
    );
    let current_color = compiled_current_color_mode(&compiled, eff_color);
    let Some(anim) = compiled.anim else {
        return static_fallback_view(initial, initial_supersample, current_color);
    };
    replay_frame_bank(
        initial,
        initial_supersample,
        current_color,
        anim.spec,
        move || {
            build_compiled_frame_bank(
                &compiled,
                anim.spec.frame_count,
                None,
                eff_color,
                stroke_width,
                size_pt,
                initial_supersample,
            )
        },
        play_seq,
    )
}

/// Interactive timeline player for a compiled `VA01` icon with live style updates (`color` /
/// `stroke_width`) triggered by `bank_rev` without unmounting the player.
#[cfg(feature = "nsh")]
#[allow(clippy::too_many_arguments)]
pub fn scrub_compiled_reactive(
    compiled: CompiledIcon,
    color: impl Fn() -> Option<Rgb> + 'static,
    stroke_width: impl Fn() -> Option<f32> + 'static,
    size_pt: f32,
    playing: Signal<bool>,
    current_frame: Signal<usize>,
    options: impl IntoReactive<PlaybackOptions>,
    play_trigger: impl IntoReactive<u64>,
    hooks: Option<PlaybackHooks>,
    bank_rev: Option<Signal<u64>>,
) -> View {
    let init_color = color();
    let init_stroke = stroke_width();
    let eff_init_color = if compiled.supports_color() {
        init_color
    } else {
        None
    };
    let initial_mode = compiled_current_color_mode(&compiled, eff_init_color);
    let uncolored_mode = compiled_current_color_mode(&compiled, None);
    let allow_initial_rgba =
        !(bank_rev.is_some() && uncolored_mode.is_mixed() && !compiled.needs_raster());
    let (initial, initial_supersample, _) = crate::nsh::compiled_frame_image_src(
        &compiled,
        crate::render::RenderOptions {
            time_ms: None,
            time_secs: None,
            color: eff_init_color,
            stroke_width: init_stroke,
            apply_bleed: false,
            white_tint_mask: false,
        },
        size_pt,
        allow_initial_rgba,
    );
    let view_mode = if bank_rev.is_some() && uncolored_mode != initial_mode {
        CurrentColorMode::Mixed {
            initial_pure: initial_mode.tints_initial(),
        }
    } else {
        initial_mode
    };
    let Some(anim) = compiled.anim else {
        return static_fallback_view(initial, initial_supersample, initial_mode);
    };
    let uses_raster = initial_supersample;
    scrub_frame_bank(
        initial,
        uses_raster,
        view_mode,
        anim.spec,
        move || {
            let c = color();
            let sw = stroke_width();
            build_compiled_frame_bank(
                &compiled,
                anim.spec.frame_count,
                None,
                c,
                sw,
                size_pt,
                uses_raster,
            )
        },
        playing,
        current_frame,
        options,
        play_trigger,
        hooks,
        bank_rev,
    )
}

/// Animates a collection [`Icon`] natively with custom [`PlaybackOptions`].
#[cfg(feature = "nsh")]
pub fn animated_icon_with(
    icon: Icon,
    color: Option<Rgb>,
    playback: PlaybackOptions,
    active: impl IntoReactive<bool>,
) -> View {
    let eff = effective_icon_color(icon, color);
    animated_compiled_with_hooks(
        icon.compiled(),
        eff,
        None,
        DEFAULT_ANIM_SIZE_PT,
        playback,
        active,
        None,
    )
}

/// Self-triggered hover/focus/press animation for a collection [`Icon`] with [`PlaybackOptions`].
#[cfg(feature = "nsh")]
pub fn hover_icon_with(icon: Icon, color: Option<Rgb>, playback: PlaybackOptions) -> View {
    let eff = effective_icon_color(icon, color);
    hover_compiled_with(icon.compiled(), eff, None, DEFAULT_ANIM_SIZE_PT, playback)
}

/// Animates a collection [`Icon`] natively while `active` is true.
#[cfg(feature = "nsh")]
pub fn animated_icon(icon: Icon, color: Option<Rgb>, active: impl IntoReactive<bool>) -> View {
    let eff = effective_icon_color(icon, color);
    animated_compiled(icon.compiled(), eff, None, DEFAULT_ANIM_SIZE_PT, active)
}

/// Self-triggered hover/focus/press animation for a collection [`Icon`].
#[cfg(feature = "nsh")]
pub fn hover_icon(icon: Icon, color: Option<Rgb>) -> View {
    let eff = effective_icon_color(icon, color);
    hover_compiled(icon.compiled(), eff, None, DEFAULT_ANIM_SIZE_PT)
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
    hover_frames_with_playback(
        initial,
        raster,
        spec,
        PlaybackOptions::default(),
        build_frames,
    )
}

/// Like [`hover_frames_with_raster`], applying custom [`PlaybackOptions`] (repeat, speed, frame range).
#[cfg(feature = "nsh")]
pub fn hover_frames_with_playback(
    initial: ImageSrc,
    raster: bool,
    spec: AnimationSpec,
    playback: PlaybackOptions,
    build_frames: impl Fn() -> Vec<ImageSrc> + 'static,
) -> View {
    let total_frames = spec.frame_count;
    let (lo, hi) = playback.frame_bounds(total_frames);
    let (clipped_spec, repeat_loop) = clip_playback_spec(spec, playback);
    let rest_anchor = hover_frames_rest_anchor(spec, hi);
    let clip = (!playback.is_default()).then_some((lo, hi));
    let hovered = signal(false);
    let focused = signal(false);
    let pressed = signal(false);
    attach_hover_triggers(
        hovered,
        focused,
        pressed,
        animated_frame_bank(
            initial,
            raster,
            CurrentColorMode::None,
            clipped_spec,
            repeat_loop,
            rest_anchor,
            move || {
                let mut frames = build_frames();
                if let Some((start, end)) = clip
                    && !frames.is_empty()
                {
                    let s = start.min(frames.len() - 1);
                    let e = end.min(frames.len() - 1).max(s);
                    frames = frames[s..=e].to_vec();
                }
                FrameBank {
                    frames,
                    bleed: 0.0,
                    supersample: raster,
                    tint_current_color: false,
                    frame_tints: None,
                }
            },
            move || hovered.get() || focused.get() || pressed.get(),
            None,
        ),
    )
}

#[cfg(all(feature = "nsh", feature = "compiler"))]
fn compile_raw_svg_pair(raw_svg: &str, static_svg: &str) -> CompiledIcon {
    vecanim_compiler::compile_svg_with_static(
        raw_svg,
        Some(static_svg),
        vecanim_compiler::CompileOptions::default(),
    )
    .unwrap_or_else(|_| CompiledIcon {
        flags: IconFlags::default(),
        view_box: [0.0, 0.0, 24.0, 24.0],
        width: None,
        height: None,
        anim: None,
        payload: IrPayload::BakedFrames {
            static_svg: crate::svg_lite::ensure_view_box(static_svg),
            anim_frames: Vec::new(),
        },
    })
}

/// Animates a raw SVG document with custom [`PlaybackOptions`] (requires the `compiler` feature).
#[cfg(all(feature = "nsh", feature = "compiler"))]
pub fn animated_svg_with(
    raw_svg: String,
    static_svg: String,
    color: Option<Rgb>,
    playback: PlaybackOptions,
    active: impl IntoReactive<bool>,
) -> View {
    let compiled = compile_raw_svg_pair(&raw_svg, &static_svg);
    animated_compiled_with_hooks(
        compiled,
        color,
        None,
        DEFAULT_ANIM_SIZE_PT,
        playback,
        active,
        None,
    )
}

/// Self-triggered hover/focus/press animation for a raw SVG document (requires the `compiler` feature).
#[cfg(all(feature = "nsh", feature = "compiler"))]
pub fn hover_svg_with(
    raw_svg: String,
    static_svg: String,
    color: Option<Rgb>,
    playback: PlaybackOptions,
) -> View {
    let compiled = compile_raw_svg_pair(&raw_svg, &static_svg);
    hover_compiled_with(compiled, color, None, DEFAULT_ANIM_SIZE_PT, playback)
}

/// Animates a raw SVG document while `active` is true (requires the `compiler` feature).
#[cfg(all(feature = "nsh", feature = "compiler"))]
pub fn animated_svg(
    raw_svg: String,
    static_svg: String,
    color: Option<Rgb>,
    active: impl IntoReactive<bool>,
) -> View {
    animated_svg_with_hooks(raw_svg, static_svg, color, active, None)
}

/// Like [`animated_svg`], attaching optional [`PlaybackHooks`] (requires the `compiler` feature).
#[cfg(all(feature = "nsh", feature = "compiler"))]
pub fn animated_svg_with_hooks(
    raw_svg: String,
    static_svg: String,
    color: Option<Rgb>,
    active: impl IntoReactive<bool>,
    hooks: Option<PlaybackHooks>,
) -> View {
    let compiled = compile_raw_svg_pair(&raw_svg, &static_svg);
    animated_compiled_with_hooks(
        compiled,
        color,
        None,
        DEFAULT_ANIM_SIZE_PT,
        PlaybackOptions::default(),
        active,
        hooks,
    )
}

/// Plays a raw SMIL or CSS animated SVG document driven by a monotonic replay counter
/// (requires the `compiler` feature).
#[cfg(all(feature = "nsh", feature = "compiler"))]
pub fn replay_svg(
    raw_svg: String,
    static_svg: String,
    color: Option<Rgb>,
    play_seq: impl IntoReactive<u64>,
) -> View {
    let compiled = compile_raw_svg_pair(&raw_svg, &static_svg);
    replay_compiled(compiled, color, None, DEFAULT_ANIM_SIZE_PT, play_seq)
}

/// Interactive timeline player for a raw SMIL or CSS animated SVG document
/// (requires the `compiler` feature).
#[cfg(all(feature = "nsh", feature = "compiler"))]
pub fn scrub_svg(
    raw_svg: String,
    static_svg: String,
    color: Option<Rgb>,
    playing: Signal<bool>,
    current_frame: Signal<usize>,
    options: impl IntoReactive<PlaybackOptions>,
    play_trigger: impl IntoReactive<u64>,
) -> View {
    scrub_svg_with_hooks(
        raw_svg,
        static_svg,
        color,
        playing,
        current_frame,
        options,
        play_trigger,
        None,
    )
}

/// Like [`scrub_svg`], attaching optional [`PlaybackHooks`] (requires the `compiler` feature).
#[cfg(all(feature = "nsh", feature = "compiler"))]
#[allow(clippy::too_many_arguments)]
pub fn scrub_svg_with_hooks(
    raw_svg: String,
    static_svg: String,
    color: Option<Rgb>,
    playing: Signal<bool>,
    current_frame: Signal<usize>,
    options: impl IntoReactive<PlaybackOptions>,
    play_trigger: impl IntoReactive<u64>,
    hooks: Option<PlaybackHooks>,
) -> View {
    let compiled = compile_raw_svg_pair(&raw_svg, &static_svg);
    scrub_compiled_reactive(
        compiled,
        move || color,
        || None,
        DEFAULT_ANIM_SIZE_PT,
        playing,
        current_frame,
        options,
        play_trigger,
        hooks,
        None,
    )
}

/// Like [`scrub_svg_with_hooks`], resampling in-place whenever `bank_rev` increments
/// (requires the `compiler` feature).
#[cfg(all(feature = "nsh", feature = "compiler"))]
#[allow(clippy::too_many_arguments)]
pub fn scrub_svg_reactive(
    raw_svg: String,
    static_svg: String,
    color: impl Fn() -> Option<Rgb> + 'static,
    playing: Signal<bool>,
    current_frame: Signal<usize>,
    options: impl IntoReactive<PlaybackOptions>,
    play_trigger: impl IntoReactive<u64>,
    hooks: Option<PlaybackHooks>,
    bank_rev: Signal<u64>,
) -> View {
    let compiled = compile_raw_svg_pair(&raw_svg, &static_svg);
    scrub_compiled_reactive(
        compiled,
        color,
        || None,
        DEFAULT_ANIM_SIZE_PT,
        playing,
        current_frame,
        options,
        play_trigger,
        hooks,
        Some(bank_rev),
    )
}

/// Self-triggered hover/focus/press animation for a raw SMIL or CSS animated SVG document
/// (requires the `compiler` feature).
#[cfg(all(feature = "nsh", feature = "compiler"))]
pub fn hover_svg(raw_svg: String, static_svg: String, color: Option<Rgb>) -> View {
    let compiled = compile_raw_svg_pair(&raw_svg, &static_svg);
    hover_compiled(compiled, color, None, DEFAULT_ANIM_SIZE_PT)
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
        let loop_spec = AnimationSpec::new(
            PlaybackMode::Loop {
                duration_ms: 1000.0,
            },
            48,
        );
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

        // R14 F-10: `effective_duration_secs` agrees with `clip_playback_spec` for piecewise
        // `IntroLoop` (e.g. `line-md/my-location-loop`) and `Phased` (e.g. Kubai 61+31).
        let my_loc = AnimationSpec::new(
            PlaybackMode::IntroLoop {
                intro_ms: 1100.0,
                loop_ms: 30_000.0,
                intro_frames: 24,
            },
            84,
        );
        let clip_intro = PlaybackOptions {
            repeat: RepeatMode::Once,
            speed: 1.0,
            start_frame: 0.0,
            end_frame: 12.0 / 83.0,
        };
        assert_eq!(clip_intro.frame_bounds(84), (0, 12));
        let expected_intro = 1.1 * (13.0 / 24.0);
        assert!((clip_intro.effective_duration_secs(my_loc) - expected_intro).abs() < 1e-4);
        assert!((def.effective_duration_secs(my_loc) - 31.1).abs() < 1e-3);

        let kubai_phased = AnimationSpec::new(
            PlaybackMode::Phased {
                forward_ms: 460.0,
                reverse_ms: 460.0,
                forward_count: 61,
            },
            92,
        );
        let clip_fwd = PlaybackOptions {
            repeat: RepeatMode::Once,
            speed: 1.0,
            start_frame: 0.0,
            end_frame: 60.0 / 91.0,
        };
        assert_eq!(clip_fwd.frame_bounds(92), (0, 60));
        assert!((clip_fwd.effective_duration_secs(kubai_phased) - 0.46).abs() < 1e-4);
        assert!((def.effective_duration_secs(kubai_phased) - 0.92).abs() < 1e-4);
    }

    #[test]
    fn hover_leave_completes_forward_to_static_without_reversing() {
        // Forward settle scales proportionally at exact 1× speed without compressing long cycles.
        assert!((forward_settle_duration_secs(1.0, 0.5) - 0.5).abs() < 1e-4);
        assert!((forward_settle_duration_secs(0.6, 0.5) - 0.3).abs() < 1e-4);
        assert!((forward_settle_duration_secs(0.8, 12.0) - 9.6).abs() < 1e-4);
        assert!((forward_settle_duration_secs(0.01, 0.5) - 0.06).abs() < 1e-4);

        // OneShot: untrigged settles immediately; round-trip / draw-in (RestAnchor::End)
        // completes forward without reversing, while displaced fill="freeze" (RestAnchor::Start,
        // !reset_on_end) finishes forward and smoothly glides back to rest at 1× speed.
        assert_eq!(
            plan_oneshot_leave(0.0, false, 0.5, RestAnchor::End, false),
            OneShotLeavePlan::ImmediateRest
        );
        assert_eq!(
            plan_oneshot_leave(1.0, true, 0.5, RestAnchor::End, false),
            OneShotLeavePlan::ImmediateRest
        );
        match plan_oneshot_leave(0.3, true, 0.5, RestAnchor::End, false) {
            OneShotLeavePlan::CompleteForward {
                from,
                duration_secs,
            } => {
                assert!((from - 0.3).abs() < 1e-4);
                assert!((duration_secs - 0.35).abs() < 1e-3);
            }
            other => panic!("expected CompleteForward, got {other:?}"),
        }
        match plan_oneshot_leave(0.3, true, 0.5, RestAnchor::Start, true) {
            OneShotLeavePlan::CompleteForward {
                from,
                duration_secs,
            } => {
                assert!((from - 0.3).abs() < 1e-4);
                assert!((duration_secs - 0.35).abs() < 1e-3);
            }
            other => panic!("expected CompleteForward for reset_on_end, got {other:?}"),
        }
        match plan_oneshot_leave(0.4, true, 0.5, RestAnchor::Start, false) {
            OneShotLeavePlan::CompleteForwardThenReturn {
                from,
                forward_secs,
                return_secs,
            } => {
                assert!((from - 0.4).abs() < 1e-4);
                assert!((forward_secs - 0.3).abs() < 1e-3);
                assert!((return_secs - 0.5).abs() < 1e-3);
            }
            other => panic!("expected CompleteForwardThenReturn, got {other:?}"),
        }
        // Already at displaced freeze end (pos=1.0) skips forward and returns at natural 1× speed.
        match plan_oneshot_leave(1.0, true, 1.5, RestAnchor::Start, false) {
            OneShotLeavePlan::CompleteForwardThenReturn {
                forward_secs,
                return_secs,
                ..
            } => {
                assert_eq!(forward_secs, 0.0);
                assert!((return_secs - 1.5).abs() < 1e-3);
            }
            other => panic!("expected natural 1× return from displaced end, got {other:?}"),
        }

        // Loop: leaving mid-cycle advances strictly forward at 1× speed to rest_phase.
        match plan_loop_leave(0.25, 0.0, true, true, 4.0) {
            LoopLeavePlan::CompleteForward {
                from,
                rem,
                duration_secs,
            } => {
                assert!((from - 0.25).abs() < 1e-4);
                assert!((rem - 0.75).abs() < 1e-4);
                assert!((duration_secs - 3.0).abs() < 1e-3);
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
            LoopLeavePlan::CompleteForward {
                rem, duration_secs, ..
            } => {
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
            buf.on_load(1, 1, Some(6), true),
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
        assert_eq!(buf.on_load(0, 2, Some(3), false), LoadOutcome::DiscardStale);
        // Front MUST stay on frame 6 (slot 1), never jumping forward to stale frame 10.
        assert_eq!(buf.front, 1);
        assert_eq!(buf.shown, Some(6));
        assert_eq!(buf.pending, None);

        // Next update requests frame 3 into slot 0; simulate decode error.
        let p3 = match buf.plan_update(Some(3), 2, false, false, false) {
            BufferAction::LoadIntoBack { pending } => pending,
            other => panic!("expected LoadIntoBack, got {other:?}"),
        };
        assert_eq!(buf.on_error(p3.slot), ErrorOutcome::ActivePending(p3));
        assert_eq!(buf.pending, None);
        // Retrying the exact same broken target does not tight-loop.
        assert_eq!(
            buf.plan_update(Some(3), 2, false, false, false),
            BufferAction::Noop
        );
        // Even if target changes away and back while the failed URI stays in the back slot,
        // `slot_failed` guards against awaiting a dead load until the URI is replaced/cleared.
        assert_eq!(
            buf.plan_update(Some(2), 2, false, false, true),
            BufferAction::Noop
        );

        // Replacing back-slot URI loads cleanly; simulate timeout followed by late on_error
        // and confirm clearing the back slot enables a clean retry after switching away and back.
        let p2_err = match buf.plan_update(Some(2), 2, false, false, false) {
            BufferAction::LoadIntoBack { pending } => pending,
            other => panic!("expected LoadIntoBack, got {other:?}"),
        };
        assert_eq!(buf.on_timeout(p2_err.req_id), Some(p2_err));
        assert_eq!(buf.on_error(p2_err.slot), ErrorOutcome::LateBackSlot);
        buf.clear_slot_failed(p2_err.slot);
        // Staying on target 2 still suppresses tight-looping...
        assert_eq!(
            buf.plan_update(Some(2), 2, false, false, false),
            BufferAction::Noop
        );
        // ...moving away clears error memory, and returning to target 2 retries cleanly.
        let p4 = match buf.plan_update(Some(4), 2, false, false, false) {
            BufferAction::LoadIntoBack { pending } => pending,
            other => panic!("expected LoadIntoBack for frame 4, got {other:?}"),
        };
        assert_eq!(
            buf.on_load(p4.slot, 2, Some(4), true),
            LoadOutcome::Commit {
                slot: p4.slot,
                target: Some(4)
            }
        );

        // Simulate timeout followed by late on_load recovery.
        let p2 = match buf.plan_update(Some(2), 2, false, false, false) {
            BufferAction::LoadIntoBack { pending } => pending,
            other => panic!("expected LoadIntoBack, got {other:?}"),
        };
        assert_eq!(buf.on_timeout(p2.req_id + 99), None);
        assert_eq!(buf.on_timeout(p2.req_id), Some(p2));
        assert_eq!(buf.pending, None);
        // Timed-out target does not tight-loop...
        assert_eq!(
            buf.plan_update(Some(2), 2, false, false, true),
            BufferAction::Noop
        );
        // ...and if the slow decode finishes late while still targeting frame 2, it commits!
        assert_eq!(
            buf.on_load(p2.slot, 2, Some(2), true),
            LoadOutcome::Commit {
                slot: p2.slot,
                target: Some(2)
            }
        );
        assert_eq!(buf.front, p2.slot);
        assert_eq!(buf.shown, Some(2));

        // In-place style invalidation keeps front visible and ready while forcing a fresh back load.
        buf.invalidate_for_style_change();
        assert_eq!(buf.front, p2.slot);
        assert!(buf.ready[p2.slot]);
        assert_eq!(buf.shown, None);
        let p2_recolored = match buf.plan_update(Some(2), 2, false, false, false) {
            BufferAction::LoadIntoBack { pending } => pending,
            other => panic!("expected LoadIntoBack after style invalidation, got {other:?}"),
        };
        assert_eq!(p2_recolored.slot, 1 - p2.slot);
        assert_eq!(
            buf.on_load(p2_recolored.slot, 2, Some(2), true),
            LoadOutcome::Commit {
                slot: p2_recolored.slot,
                target: Some(2)
            }
        );

        // Same-URI on ready back slot swaps immediately (no reload deadlock even if bleed changed).
        let back_slot = 1 - buf.front;
        buf.ready[back_slot] = true;
        assert_eq!(
            buf.plan_update(None, 2, false, false, true),
            BufferAction::SwapToReadyBack {
                back: back_slot,
                target: None
            }
        );
        assert_eq!(buf.front, back_slot);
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
        assert_eq!(buf.on_load(p1.slot, 4, None, false), LoadOutcome::ReadyOnly);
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

        // Phased re-enter: mid-return with authored return frames rewinds the return
        // trajectory directly instead of jumping back into the forward trajectory.
        match plan_phased_enter(0.6, true, 0.4, true, 460.0, 460.0) {
            PhasedEnterPlan::RewindReturn {
                from_ret_phase,
                rewind_secs,
            } => {
                assert!((from_ret_phase - 0.4).abs() < 1e-4);
                assert!((rewind_secs - 0.184).abs() < 1e-3);
            }
            other => panic!("expected RewindReturn, got {other:?}"),
        }
        // Re-entering right at peak (ret_phase ~0) holds peak without restarting.
        assert_eq!(
            plan_phased_enter(1.0, true, 0.0, true, 460.0, 460.0),
            PhasedEnterPlan::HoldPeak
        );
        // Re-entering once return reached rest (ret_phase ~1) starts fresh forward.
        match plan_phased_enter(0.0, true, 1.0, true, 460.0, 460.0) {
            PhasedEnterPlan::Forward { from, forward_secs } => {
                assert_eq!(from, 0.0);
                assert!((forward_secs - 0.46).abs() < 1e-3);
            }
            other => panic!("expected Forward from 0.0, got {other:?}"),
        }
        // Without authored return frames, re-entering resumes forward from current position.
        match plan_phased_enter(0.6, true, 0.4, false, 460.0, 460.0) {
            PhasedEnterPlan::Forward { from, forward_secs } => {
                assert!((from - 0.6).abs() < 1e-4);
                assert!((forward_secs - 0.184).abs() < 1e-3);
            }
            other => panic!("expected Forward from 0.6, got {other:?}"),
        }

        // hover_frames_with_playback rest anchor: full-range Phased with authored return
        // ends at rest (RestAnchor::End) so RepeatMode::Once does not rewind on leave.
        let phased_with_return = AnimationSpec::new(
            PlaybackMode::Phased {
                forward_ms: 460.0,
                reverse_ms: 460.0,
                forward_count: 61,
            },
            92,
        );
        assert_eq!(
            hover_frames_rest_anchor(phased_with_return, 91),
            RestAnchor::End
        );
        assert_eq!(
            plan_oneshot_leave(
                1.0,
                true,
                0.92,
                hover_frames_rest_anchor(phased_with_return, 91),
                false
            ),
            OneShotLeavePlan::ImmediateRest
        );
        assert_eq!(
            hover_frames_rest_anchor(phased_with_return, 60),
            RestAnchor::Start
        );
        let phased_forward_only = AnimationSpec::new(
            PlaybackMode::Phased {
                forward_ms: 460.0,
                reverse_ms: 460.0,
                forward_count: 61,
            },
            61,
        );
        assert_eq!(
            hover_frames_rest_anchor(phased_forward_only, 60),
            RestAnchor::Start
        );
    }

    #[test]
    fn static_buffer_handles_none_clear_late_load_and_post_timeout_error_retry() {
        let mut buf = StaticBufferState::<&str>::new();
        // Initial load of A into back slot 1.
        let req_a = match buf.plan_update(Some(&"A"), false, false) {
            StaticBufferAction::LoadIntoBack { slot: 1, req_id } => req_id,
            other => panic!("expected LoadIntoBack(1), got {other:?}"),
        };
        assert!(req_a > 0);
        assert_eq!(
            buf.on_load(1, "A", Some(&"A")),
            StaticLoadOutcome::Commit { slot: 1 }
        );
        assert_eq!(buf.front, 1);

        // Switching to None clears immediately and refuses late commits while None.
        let _req_b_cancel = match buf.plan_update(Some(&"B"), false, false) {
            StaticBufferAction::LoadIntoBack { slot: 0, req_id } => req_id,
            other => panic!("expected LoadIntoBack(0), got {other:?}"),
        };
        assert_eq!(
            buf.plan_update(None, false, false),
            StaticBufferAction::Clear
        );
        assert_eq!(buf.on_load(0, "B", None), StaticLoadOutcome::ReadyOnly);
        // Re-selecting A syncs front in place since slot 1 is still ready.
        assert_eq!(
            buf.plan_update(Some(&"A"), true, false),
            StaticBufferAction::SyncFrontInPlace {
                front: 1,
                ready: true
            }
        );

        // Request C -> timeout -> late on_error -> clear back slot -> switch A -> retry C succeeds!
        let req_c = match buf.plan_update(Some(&"C"), false, false) {
            StaticBufferAction::LoadIntoBack { slot: 0, req_id } => req_id,
            other => panic!("expected LoadIntoBack(0) for C, got {other:?}"),
        };
        assert!(buf.on_timeout(req_c));
        assert_eq!(buf.on_error(0, "C"), StaticErrorOutcome::LateBackSlot);
        buf.clear_slot_failed(0);
        // Staying on C does not tight-loop.
        assert_eq!(
            buf.plan_update(Some(&"C"), false, false),
            StaticBufferAction::Noop
        );
        // Switching back to already-shown A clears error memory cleanly without redundant writes,
        // and re-selecting C triggers a fresh load into back slot 0.
        assert_eq!(
            buf.plan_update(Some(&"A"), true, false),
            StaticBufferAction::Noop
        );
        assert_eq!(buf.error_target, None);
        let req_c_retry = match buf.plan_update(Some(&"C"), false, false) {
            StaticBufferAction::LoadIntoBack { slot: 0, req_id } => req_id,
            other => panic!("expected fresh LoadIntoBack(0) for C retry, got {other:?}"),
        };
        // Timeout followed by late on_load recovers cleanly when still targeting C.
        assert!(buf.on_timeout(req_c_retry));
        assert_eq!(
            buf.on_load(0, "C", Some(&"C")),
            StaticLoadOutcome::Commit { slot: 0 }
        );
        assert_eq!(buf.front, 0);

        // Rapid C -> D -> C scrub while D is in flight discards stale D without flashing front.
        let _req_d = match buf.plan_update(Some(&"D"), false, false) {
            StaticBufferAction::LoadIntoBack { slot: 1, req_id } => req_id,
            other => panic!("expected LoadIntoBack(1) for D, got {other:?}"),
        };
        assert_eq!(
            buf.on_load(1, "D", Some(&"C")),
            StaticLoadOutcome::DiscardStale
        );
        assert_eq!(buf.front, 0);
        assert_eq!(buf.shown, Some("C"));
        assert_eq!(buf.pending, None);
    }

    #[test]
    fn static_buffer_key_change_isolates_in_flight_slot_and_recovers_alias_uri() {
        let mut buf = StaticBufferState::<&str>::new();
        // Load A1 into slot 1 and commit.
        let _ = buf.plan_update(Some(&"A1"), false, false);
        assert_eq!(
            buf.on_load(1, "A1", Some(&"A1")),
            StaticLoadOutcome::Commit { slot: 1 }
        );
        assert_eq!(buf.front, 1);

        // Start in-flight style update A2 into slot 0, then recycle cell key to item B ("B1").
        let _ = buf.plan_update(Some(&"A2"), false, false);
        buf.reset_for_key_change();
        assert_eq!(buf.front, 0);
        assert_eq!(buf.shown, None);
        assert_eq!(buf.pending, None);

        // B1 loads into idle slot 1 instead of colliding with in-flight slot 0.
        match buf.plan_update(Some(&"B1"), false, false) {
            StaticBufferAction::LoadIntoBack { slot: 1, .. } => {}
            other => panic!("expected LoadIntoBack(1) on idle slot, got {other:?}"),
        }
        // Late completion of A2 on slot 0 is ignored and never commits onto item B.
        assert_eq!(
            buf.on_load(0, "A2", Some(&"B1")),
            StaticLoadOutcome::ReadyOnly
        );
        assert_eq!(buf.shown, None);
        assert_eq!(
            buf.on_load(1, "B1", Some(&"B1")),
            StaticLoadOutcome::Commit { slot: 1 }
        );
        assert_eq!(buf.front, 1);
        assert_eq!(buf.shown, Some("B1"));

        // Alias edge case: slot 0 is mid-load for "SHARED" when cell recycles to an item
        // that also resolves to "SHARED" (`front_same_uri == true`, `ready[0] == false`).
        let mut alias_buf = StaticBufferState::<&str>::new();
        let _ = alias_buf.plan_update(Some(&"INIT"), false, false);
        let _ = alias_buf.on_load(1, "INIT", Some(&"INIT"));
        let _ = alias_buf.plan_update(Some(&"SHARED"), false, false);
        alias_buf.reset_for_key_change();
        assert_eq!(alias_buf.front, 0);
        match alias_buf.plan_update(Some(&"SHARED"), true, false) {
            StaticBufferAction::AwaitInFlightBack { slot: 0, .. } => {}
            other => panic!("expected AwaitInFlightBack(0) for in-flight alias, got {other:?}"),
        }
        assert_eq!(
            alias_buf.on_load(0, "SHARED", Some(&"SHARED")),
            StaticLoadOutcome::Commit { slot: 0 }
        );
        assert_eq!(alias_buf.shown, Some("SHARED"));

        // Idle key change (no in-flight load): reuses the already-mounted slot in place
        // so VirtualList scrolling does not mount a second `<img>` slot.
        let mut idle_buf = StaticBufferState::<&str>::new();
        match idle_buf.plan_update(Some(&"ITEM_A"), false, false) {
            StaticBufferAction::LoadIntoBack { slot: 1, .. } => {}
            other => panic!("expected initial LoadIntoBack(1), got {other:?}"),
        }
        assert_eq!(
            idle_buf.on_load(1, "ITEM_A", Some(&"ITEM_A")),
            StaticLoadOutcome::Commit { slot: 1 }
        );
        idle_buf.reset_for_key_change();
        match idle_buf.plan_update(Some(&"ITEM_B"), false, false) {
            StaticBufferAction::LoadIntoBack { slot: 1, .. } => {}
            other => panic!("expected idle recycle to reuse slot 1, got {other:?}"),
        }

        // Late on_error on an abandoned slot after key recycle must return `LateBackSlot`
        // so the caller clears `slot_src` + `slot_failed`, allowing a future recycle back
        // to that same URI ("A2") to issue a fresh `LoadIntoBack` instead of stalling.
        let mut err_buf = StaticBufferState::<&str>::new();
        let _ = err_buf.plan_update(Some(&"A1"), false, false);
        assert_eq!(
            err_buf.on_load(1, "A1", Some(&"A1")),
            StaticLoadOutcome::Commit { slot: 1 }
        );
        let _ = err_buf.plan_update(Some(&"A2"), false, false); // slot 0 in-flight
        err_buf.reset_for_key_change(); // front parked on 0, shown = None
        match err_buf.plan_update(Some(&"B"), false, false) {
            StaticBufferAction::LoadIntoBack { slot: 1, .. } => {}
            other => panic!("expected LoadIntoBack(1) for B, got {other:?}"),
        }
        assert_eq!(err_buf.on_error(0, "A2"), StaticErrorOutcome::LateBackSlot);
        err_buf.clear_slot_failed(0); // caller clears slot_src[0] = "" and slot_failed[0]
        assert_eq!(
            err_buf.on_load(1, "B", Some(&"B")),
            StaticLoadOutcome::Commit { slot: 1 }
        );
        err_buf.reset_for_key_change();
        match err_buf.plan_update(Some(&"A2"), false, false) {
            StaticBufferAction::LoadIntoBack { slot: 1, .. } => {}
            other => panic!("expected fresh LoadIntoBack(1) for A2 retry, got {other:?}"),
        }
        assert_eq!(
            err_buf.on_load(1, "A2", Some(&"A2")),
            StaticLoadOutcome::Commit { slot: 1 }
        );
        assert_eq!(err_buf.shown, Some("A2"));
        // Style update after retry uses slot 0 cleanly (not stalled by earlier `LateBackSlot`).
        match err_buf.plan_update(Some(&"A2_SOFT"), false, false) {
            StaticBufferAction::LoadIntoBack { slot: 0, .. } => {}
            other => panic!("expected fresh LoadIntoBack(0) after cleared slot 0, got {other:?}"),
        }
        assert_eq!(
            err_buf.on_load(0, "A2_SOFT", Some(&"A2_SOFT")),
            StaticLoadOutcome::Commit { slot: 0 }
        );
        assert_eq!(err_buf.shown, Some("A2_SOFT"));
    }

    #[test]
    fn oneshot_draw_in_and_loop_rest_anchors_match_static_pose() {
        let draw_in_smil = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 12h16" stroke="currentColor" stroke-dasharray="20" stroke-dashoffset="20"><animate attributeName="stroke-dashoffset" values="20;0" dur="0.4s" fill="freeze"/></path></svg>"#;
        assert_eq!(
            vecanim_compiler::svg_anim::inspect_svg_rest_anchor(draw_in_smil, None),
            RestAnchor::End
        );

        let transform_oneshot = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g><animateTransform attributeName="transform" type="rotate" values="0 12 12;15 12 12;0 12 12" dur="0.5s"/><path d="M4 12h16"/></g></svg>"#;
        assert_eq!(
            vecanim_compiler::svg_anim::inspect_svg_rest_anchor(transform_oneshot, None),
            RestAnchor::End
        );

        // Morph transition (e.g. Line MD `close-to-menu-alt-transition`): static_svg matches the
        // frozen end path, so leaving after completion must NOT play backward.
        let morph_raw = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5 5l14 14M5 19l14 -14M12 12h0"><animate attributeName="d" dur="0.4s" fill="freeze" values="M5 5l14 14M5 19l14 -14M12 12h0;M5 5l14 0M5 19l14 0M5 12h14"/></path></svg>"#;
        let morph_static = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5 5l14 0M5 19l14 0M5 12h14"/></svg>"#;
        assert_eq!(
            vecanim_compiler::svg_anim::inspect_svg_rest_anchor(morph_raw, Some(morph_static)),
            RestAnchor::End
        );

        // Displaced transform freeze (e.g. Lucide Animated `cloud-download`): static_svg stays at
        // identity rest pose, so leaving smoothly returns to Start.
        let displaced_freeze = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g><animateTransform attributeName="transform" type="translate" values="0 0;0 4" dur="0.4s" fill="freeze"/><path d="M4 12h16"/></g></svg>"#;
        let displaced_static = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g><path d="M4 12h16"/></g></svg>"#;
        assert_eq!(
            vecanim_compiler::svg_anim::inspect_svg_rest_anchor(
                displaced_freeze,
                Some(displaced_static)
            ),
            RestAnchor::Start
        );

        // Full-turn SMIL rotation (e.g. Lucide Animated `cloud-backup` / `accessibility`)
        // ends geometrically identical to static `rotate(0 12 16)` -> RestAnchor::End.
        let full_turn_raw = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g transform="rotate(0 12 16)"><animateTransform attributeName="transform" type="rotate" additive="sum" values="0 12 16;-360 12 16" dur="0.8s" fill="freeze"/><path d="M4 12h16"/></g></svg>"#;
        let full_turn_static = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g transform="rotate(0 12 16)"><path d="M4 12h16"/></g></svg>"#;
        assert_eq!(
            vecanim_compiler::svg_anim::inspect_svg_rest_anchor(
                full_turn_raw,
                Some(full_turn_static)
            ),
            RestAnchor::End
        );

        // Scale-from-0 reveal ends at visible scale(1) matching static pose.
        let scale_reveal = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g><animateTransform attributeName="transform" type="scale" values="0;1" dur="0.4s" fill="freeze"/><circle cx="12" cy="12" r="8"/></g></svg>"#;
        assert_eq!(
            vecanim_compiler::svg_anim::inspect_svg_rest_anchor(scale_reveal, None),
            RestAnchor::End
        );

        // Single-stop CSS `to` keyframe with `forwards` ends displaced from identity.
        let css_to_only = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><style>@keyframes drop{to{transform:translateY(4px)}}.a{animation:drop 0.4s forwards}</style><path class="a" d="M4 12h16"/></svg>"#;
        assert_eq!(
            vecanim_compiler::svg_anim::inspect_svg_rest_anchor(css_to_only, None),
            RestAnchor::Start
        );

        // CSS keyframe with only 50% stop synthesizes implicit neutral 0%/100% rest pose.
        let css_midpoint_only = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><style>@keyframes nudge{50%{transform:translateY(4px)}}.a{animation:nudge 0.4s forwards}</style><path class="a" d="M4 12h16"/></svg>"#;
        assert_eq!(
            vecanim_compiler::svg_anim::inspect_svg_rest_anchor(css_midpoint_only, None),
            RestAnchor::End
        );

        // CSS slide-in to neutral translateY(0px) ends at static rest pose.
        let css_slide_in = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><style>@keyframes slide{0%{transform:translateY(-4px)}100%{transform:translateY(0px)}}.a{animation:slide 0.4s forwards}</style><path class="a" d="M4 12h16"/></svg>"#;
        assert_eq!(
            vecanim_compiler::svg_anim::inspect_svg_rest_anchor(css_slide_in, None),
            RestAnchor::End
        );

        // Even-count alternating CSS animation returns to 0% rest pose even with `forwards`.
        let css_alt_even = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><style>@keyframes nudge{0%{transform:translateY(0)}100%{transform:translateY(4px)}}.a{animation:nudge 0.3s 2 alternate forwards}</style><path class="a" d="M4 12h16"/></svg>"#;
        assert_eq!(
            vecanim_compiler::svg_anim::inspect_svg_rest_anchor(css_alt_even, None),
            RestAnchor::End
        );

        let pulse_loop = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="0"><animate attributeName="r" values="0;11" dur="1.2s" repeatCount="indefinite"/></circle></svg>"#;
        assert_eq!(
            vecanim_compiler::svg_anim::inspect_svg_rest_anchor(pulse_loop, None),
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

    #[test]
    fn easing_invert_recovers_exact_phase_for_kubai_and_cubic_curves() {
        for easing in [
            Easing::Linear,
            Easing::EaseOutCubic,
            Easing::CubicBezier(0.22, 1.0, 0.36, 1.0),
            Easing::CubicBezier(0.42, 0.0, 0.58, 1.0),
        ] {
            for target_y in [0.0_f32, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0] {
                let x = easing.invert(target_y);
                let roundtrip = easing.evaluate(x);
                assert!(
                    (roundtrip - target_y).abs() < 1e-3,
                    "easing {easing:?}: invert({target_y}) = {x}, evaluate({x}) = {roundtrip}"
                );
            }
        }
        // Regression for A7: Kubai Layered `folder` resumed from frame 30/60 (y = 0.5)
        // must invert to phase ~0.1456 so next frame stays near 30 instead of jumping to 58.
        let kubai_fwd = Easing::CubicBezier(0.22, 1.0, 0.36, 1.0);
        let phase_at_mid = kubai_fwd.invert(0.5);
        assert!(
            phase_at_mid < 0.25,
            "expected early raw phase, got {phase_at_mid}"
        );
        assert!((kubai_fwd.evaluate(phase_at_mid) - 0.5).abs() < 1e-3);
    }

    #[test]
    fn clip_playback_spec_preserves_piecewise_intro_loop_timing_for_repeat_once() {
        // Mirrors `line-md/my-location-loop`: 1.1s intro (24 frames) + 30s loop (60 frames).
        let spec = AnimationSpec::new(
            PlaybackMode::IntroLoop {
                intro_ms: 1100.0,
                loop_ms: 30_000.0,
                intro_frames: 24,
            },
            84,
        );

        let once_opts = PlaybackOptions {
            repeat: RepeatMode::Once,
            speed: 1.0,
            start_frame: 0.0,
            end_frame: 1.0,
        };
        let (clipped, repeat_loop) = clip_playback_spec(spec, once_opts);
        assert!(!repeat_loop);
        assert_eq!(clipped.frame_count, 84);
        match clipped.mode {
            PlaybackMode::IntroLoop {
                intro_ms,
                loop_ms,
                intro_frames,
            } => {
                assert!((intro_ms - 1100.0).abs() < 1.0, "intro_ms={intro_ms}");
                assert!((loop_ms - 30_000.0).abs() < 1.0, "loop_ms={loop_ms}");
                assert_eq!(intro_frames, 24);
            }
            other => panic!("expected piecewise IntroLoop for RepeatMode::Once, got {other:?}"),
        }

        // Clipped strictly inside intro segment must scale against intro_ms, not 31.1s total.
        let intro_only = PlaybackOptions {
            repeat: RepeatMode::Once,
            speed: 1.0,
            start_frame: 0.0,
            end_frame: 12.0 / 83.0,
        };
        let (intro_clipped, intro_repeat) = clip_playback_spec(spec, intro_only);
        assert!(!intro_repeat);
        assert!(
            intro_clipped.duration_ms() < 700.0,
            "intro-only clip must not stretch with loop_ms, got {}ms",
            intro_clipped.duration_ms()
        );

        // Clipped strictly inside loop segment must scale against loop_ms.
        let loop_only = PlaybackOptions {
            repeat: RepeatMode::Once,
            speed: 2.0,
            start_frame: 54.0 / 83.0,
            end_frame: 1.0,
        };
        let (loop_clipped, loop_repeat) = clip_playback_spec(spec, loop_only);
        assert!(!loop_repeat);
        assert!(
            (loop_clipped.duration_ms() - 7500.0).abs() < 300.0,
            "expected ~7500ms half-loop at 2x speed, got {}ms",
            loop_clipped.duration_ms()
        );

        // R26-08: Clipped `PlaybackMode::Loop` must use inclusive loop frame span `(hi - lo + 1) / total`
        // matching the timeline scrubber (`3 / 36 = 83.33ms`), while `RepeatMode::Once` uses endpoint intervals (`2 / 35 = 57.14ms`).
        let loop36 = AnimationSpec::new(
            PlaybackMode::Loop {
                duration_ms: 1000.0,
            },
            36,
        );
        let clip_loop_opts = PlaybackOptions {
            repeat: RepeatMode::Loop,
            speed: 1.0,
            start_frame: 0.0,
            end_frame: 0.06,
        };
        assert_eq!(clip_loop_opts.frame_bounds(36), (0, 2));
        let (clipped_loop, is_loop) = clip_playback_spec(loop36, clip_loop_opts);
        assert!(is_loop);
        let expected_loop_ms = (3.0 / 36.0) * 1000.0;
        assert!(
            (clipped_loop.duration_ms() - expected_loop_ms).abs() < 1e-2,
            "clipped loop period must match timeline 3/36s (83.33ms), got {}ms",
            clipped_loop.duration_ms()
        );
        assert!(
            (clip_loop_opts.effective_duration_secs(loop36) - expected_loop_ms / 1000.0).abs()
                < 1e-4
        );
        let clip_once_opts = PlaybackOptions {
            repeat: RepeatMode::Once,
            ..clip_loop_opts
        };
        let (clipped_once, is_once_loop) = clip_playback_spec(loop36, clip_once_opts);
        assert!(!is_once_loop);
        let expected_once_ms = (2.0 / 35.0) * 1000.0;
        assert!(
            (clipped_once.duration_ms() - expected_once_ms).abs() < 1e-2,
            "clipped once duration must keep endpoint interval 2/35s (57.14ms), got {}ms",
            clipped_once.duration_ms()
        );

        // R27-10: 3-frame clipped loop at 0.25x speed (333.33ms period -> 111.11ms/frame) must yield
        // identical frame indices between timeline scrubber and hover loop player at every timestamp.
        let slow_loop_opts = PlaybackOptions {
            repeat: RepeatMode::Loop,
            speed: 0.25,
            start_frame: 0.0,
            end_frame: 0.06,
        };
        let (slow_clipped, is_slow_loop) = clip_playback_spec(loop36, slow_loop_opts);
        assert!(is_slow_loop);
        let period_secs = slow_clipped.duration_ms() / 1000.0;
        let fps = (36.0 / 1.0) * 0.25; // 9 fps
        for (ms, expected_idx) in [(0.0_f32, 0), (100.0, 0), (150.0, 1), (240.0, 2), (340.0, 0)] {
            let dt = ms / 1000.0;
            let (_, timeline_idx, _) = step_linear_scrub(0.0, dt, fps, 0, 2, true);
            let hover_phase = (dt / period_secs).rem_euclid(1.0);
            let hover_idx = loop_phase_to_frame(hover_phase, slow_clipped.frame_count);
            assert_eq!(timeline_idx, expected_idx, "timeline at {ms}ms");
            assert_eq!(hover_idx, expected_idx, "hover loop player at {ms}ms");
        }

        // R28-09: 3-frame `PlaybackMode::Loop` (1000ms) replay/hover/timeline all share `loop_phase_to_frame`.
        for (ms, expected_idx) in [
            (0.0_f32, 0),
            (300.0, 0),
            (400.0, 1),
            (700.0, 2),
            (1000.0, 0),
        ] {
            let phase = ((ms / 1000.0) % 1.0).rem_euclid(1.0);
            assert_eq!(
                loop_phase_to_frame(phase, 3),
                expected_idx,
                "loop phase at {ms}ms"
            );
        }

        // R28-10: 3-frame clipped `RepeatMode::Once` at 0.25x speed (228.57ms) must match nearest-frame
        // `round()` semantics between timeline scrubber and hover/replay `OneShot` players.
        let slow_once_opts = PlaybackOptions {
            repeat: RepeatMode::Once,
            speed: 0.25,
            start_frame: 0.0,
            end_frame: 0.06,
        };
        let (slow_once_clipped, is_slow_once_loop) = clip_playback_spec(loop36, slow_once_opts);
        assert!(!is_slow_once_loop);
        let once_secs = slow_once_clipped.duration_ms() / 1000.0;
        let once_fps = (35.0 / 1.0) * 0.25; // 8.75 fps
        for (ms, expected_idx) in [
            (0.0_f32, 0),
            (50.0, 0),
            (100.0, 1),
            (150.0, 1),
            (200.0, 2),
            (228.57, 2),
        ] {
            let dt = ms / 1000.0;
            let (_, timeline_idx, _) = step_linear_scrub(0.0, dt, once_fps, 0, 2, false);
            let hover_phase = (dt / once_secs).clamp(0.0, 1.0);
            let hover_idx = ((hover_phase * 2.0).round() as usize).min(2);
            assert_eq!(timeline_idx, expected_idx, "once timeline at {ms}ms");
            assert_eq!(hover_idx, expected_idx, "once hover/replay at {ms}ms");
        }

        // R29-10: Short 2-frame clipped loop at 2x speed clamps to 50ms minimum period identically
        // across hover player (`clip_playback_spec`) and timeline scrubber (`linear_scrub_fps`).
        let fast_short_opts = PlaybackOptions {
            repeat: RepeatMode::Loop,
            speed: 2.0,
            start_frame: 0.0,
            end_frame: 0.03,
        };
        assert_eq!(fast_short_opts.frame_bounds(36), (0, 1));
        let (fast_clipped, is_fast_loop) = clip_playback_spec(loop36, fast_short_opts);
        assert!(is_fast_loop);
        let fast_period = fast_clipped.duration_ms() / 1000.0;
        assert!(
            (fast_period - 0.05).abs() < 1e-4,
            "expected 50ms clamp, got {fast_period}s"
        );
        let fast_fps = linear_scrub_fps(loop36, fast_short_opts, 0, 1, true);
        for (ms, expected_idx) in [(0.0_f32, 0), (20.0, 0), (30.0, 1), (40.0, 1), (50.0, 0)] {
            let dt = ms / 1000.0;
            let (_, timeline_idx, _) = step_linear_scrub(0.0, dt, fast_fps, 0, 1, true);
            let hover_phase = (dt / fast_period).rem_euclid(1.0);
            let hover_idx = loop_phase_to_frame(hover_phase, fast_clipped.frame_count);
            assert_eq!(timeline_idx, expected_idx, "fast short timeline at {ms}ms");
            assert_eq!(hover_idx, expected_idx, "fast short hover at {ms}ms");
        }

        // R30-11: `IntroLoop` clipped strictly inside loop `[24, 25]` or intro `[0, 1]` at 2x speed
        // must clamp to 50ms minimum period identically in `step_intro_loop_scrub` and `clip_playback_spec`.
        let intro_loop_spec = AnimationSpec::new(
            PlaybackMode::IntroLoop {
                intro_ms: 1000.0,
                loop_ms: 1000.0,
                intro_frames: 24,
            },
            60,
        );
        let clip_loop_seg = PlaybackOptions {
            repeat: RepeatMode::Loop,
            speed: 2.0,
            start_frame: 24.0 / 59.0,
            end_frame: 25.0 / 59.0,
        };
        assert_eq!(clip_loop_seg.frame_bounds(60), (24, 25));
        let (il_clipped, il_loops) = clip_playback_spec(intro_loop_spec, clip_loop_seg);
        assert!(il_loops);
        let il_period = il_clipped.duration_ms() / 1000.0;
        assert!(
            (il_period - 0.05).abs() < 1e-4,
            "expected 50ms clamp, got {il_period}s"
        );
        for (ms, expected_idx) in [
            (0.0_f32, 24),
            (20.0, 24),
            (30.0, 25),
            (40.0, 25),
            (50.0, 24),
        ] {
            let dt = ms / 1000.0;
            let (_, timeline_idx, _) =
                step_intro_loop_scrub(24.0, dt, 2.0, 24, 25, true, 1000.0, 1000.0, 24, 60);
            let hover_phase = (dt / il_period).rem_euclid(1.0);
            let hover_idx = 24 + loop_phase_to_frame(hover_phase, il_clipped.frame_count);
            assert_eq!(
                timeline_idx, expected_idx,
                "IntroLoop loop-clip timeline at {ms}ms"
            );
            assert_eq!(
                hover_idx, expected_idx,
                "IntroLoop loop-clip hover at {ms}ms"
            );
        }
        // Intro-only 2-frame clip `[0, 1]` at 2x speed also clamps to 50ms.
        let (_, intro_t20, _) =
            step_intro_loop_scrub(0.0, 0.020, 2.0, 0, 1, true, 1000.0, 1000.0, 24, 60);
        let (_, intro_t30, _) =
            step_intro_loop_scrub(0.0, 0.030, 2.0, 0, 1, true, 1000.0, 1000.0, 24, 60);
        assert_eq!(intro_t20, 0);
        assert_eq!(intro_t30, 1);

        // R31-07: Single-phase clipped `IntroLoop` with `RepeatMode::Once` must match the
        // `OneShot` hover player (`round()` over `(hi - lo)` spans) at every timestamp.
        let clip_once_loop = PlaybackOptions {
            repeat: RepeatMode::Once,
            speed: 2.0,
            start_frame: 24.0 / 59.0,
            end_frame: 26.0 / 59.0,
        };
        assert_eq!(clip_once_loop.frame_bounds(60), (24, 26));
        let (once_clipped, once_loops) = clip_playback_spec(intro_loop_spec, clip_once_loop);
        assert!(!once_loops);
        let once_dur = once_clipped.duration_ms() / 1000.0;
        assert!((once_dur - 0.05).abs() < 1e-4);
        for (ms, expected_idx) in [
            (0.0_f32, 24),
            (15.0, 25),
            (20.0, 25),
            (35.0, 25),
            (40.0, 26),
            (50.0, 26),
        ] {
            let dt = ms / 1000.0;
            let (_, timeline_idx, done) =
                step_intro_loop_scrub(24.0, dt, 2.0, 24, 26, false, 1000.0, 1000.0, 24, 60);
            let hover_phase = (dt / once_dur).clamp(0.0, 1.0);
            let hover_idx = 24 + ((hover_phase * 2.0).round() as usize).min(2);
            assert_eq!(timeline_idx, expected_idx, "R31-07 timeline at {ms}ms");
            assert_eq!(hover_idx, expected_idx, "R31-07 hover at {ms}ms");
            assert_eq!(done, ms >= 50.0, "R31-07 done at {ms}ms");
        }

        // R31-08: Clipped `Phased` `Once` public `effective_duration_secs` must match
        // `step_phased_scrub`'s actual completion time across forward, reverse, cross-phase, and 50ms-clamped clips.
        let phased8 = AnimationSpec::new(
            PlaybackMode::Phased {
                forward_ms: 150.0,
                reverse_ms: 150.0,
                forward_count: 4,
            },
            8,
        );
        for (lo, hi, speed, expected_ms) in [
            (0usize, 1usize, 1.0_f32, 50.0_f32),
            (4, 7, 1.0, 112.5),
            (2, 5, 1.0, 125.0),
        ] {
            let opts = PlaybackOptions {
                repeat: RepeatMode::Once,
                speed,
                start_frame: lo as f32 / 7.0,
                end_frame: hi as f32 / 7.0,
            };
            assert_eq!(opts.frame_bounds(8), (lo, hi));
            let pub_ms = opts.effective_duration_secs(phased8) * 1000.0;
            assert!(
                (pub_ms - expected_ms).abs() < 1e-3,
                "R31-08 public duration for [{lo},{hi}] expected {expected_ms}ms, got {pub_ms}ms"
            );
            let (_, _, done_before) = step_phased_scrub(
                lo as f32,
                (expected_ms - 1.0) / 1000.0,
                speed,
                lo,
                hi,
                false,
                150.0,
                150.0,
                4,
                8,
            );
            let (_, end_idx, done_at) = step_phased_scrub(
                lo as f32,
                expected_ms / 1000.0,
                speed,
                lo,
                hi,
                false,
                150.0,
                150.0,
                4,
                8,
            );
            assert!(!done_before, "R31-08 [{lo},{hi}] must not finish 1ms early");
            assert!(
                done_at && end_idx == hi,
                "R31-08 [{lo},{hi}] must finish at {expected_ms}ms"
            );
        }
        // Short Kubai clip `[0, 1]` at 2x speed clamps to 50ms in both public duration and scrubber.
        let kubai_short_opts = PlaybackOptions {
            repeat: RepeatMode::Once,
            speed: 2.0,
            start_frame: 0.0,
            end_frame: 1.0 / 91.0,
        };
        let kubai_spec = AnimationSpec::new(
            PlaybackMode::Phased {
                forward_ms: 460.0,
                reverse_ms: 460.0,
                forward_count: 61,
            },
            92,
        );
        assert!((kubai_short_opts.effective_duration_secs(kubai_spec) - 0.05).abs() < 1e-4);
        let (_, _, kubai_done_40) =
            step_phased_scrub(0.0, 0.040, 2.0, 0, 1, false, 460.0, 460.0, 61, 92);
        let (_, kubai_end_50, kubai_done_50) =
            step_phased_scrub(0.0, 0.050, 2.0, 0, 1, false, 460.0, 460.0, 61, 92);
        assert!(!kubai_done_40);
        assert!(kubai_done_50 && kubai_end_50 == 1);

        // R32-10: `Reversible` short clipped forward duration agrees between public
        // `effective_duration_secs` / `clip_playback_spec` and the timeline scrubber (`reversible_clipped_pass_secs`)
        // across `Once`, `Auto`, and `Loop` for 1%, 5%, full, and 50ms-clamped ranges.
        let rev101 = AnimationSpec::new(
            PlaybackMode::Reversible {
                forward_ms: 4000.0,
                reverse_ms: 4000.0,
                forward_easing: Easing::Linear,
                reverse_easing: Easing::Linear,
            },
            101,
        );
        for repeat in [RepeatMode::Once, RepeatMode::Auto, RepeatMode::Loop] {
            for (end_frame, exp_hi, exp_secs) in [
                (0.01_f32, 1usize, 0.20_f32),
                (0.05, 5, 0.20),
                (1.0, 100, 4.0),
            ] {
                let opts = PlaybackOptions {
                    repeat,
                    speed: 1.0,
                    start_frame: 0.0,
                    end_frame,
                };
                assert_eq!(opts.frame_bounds(101), (0, exp_hi));
                let pub_secs = opts.effective_duration_secs(rev101);
                let scrub_secs = reversible_clipped_pass_secs(4000.0, 101, 0, exp_hi, 1.0);
                assert!(
                    (pub_secs - exp_secs).abs() < 1e-4 && (scrub_secs - exp_secs).abs() < 1e-4,
                    "R32-10 {repeat:?} [0,{exp_hi}]: pub={pub_secs}s scrub={scrub_secs}s expected={exp_secs}s"
                );
            }
            // Fast short clip clamps to 50ms in both public duration and timeline scrubber.
            let fast_opts = PlaybackOptions {
                repeat,
                speed: 4.0,
                start_frame: 0.0,
                end_frame: 0.01,
            };
            let fast_rev = AnimationSpec::new(
                PlaybackMode::Reversible {
                    forward_ms: 400.0,
                    reverse_ms: 400.0,
                    forward_easing: Easing::Linear,
                    reverse_easing: Easing::Linear,
                },
                101,
            );
            assert!((fast_opts.effective_duration_secs(fast_rev) - 0.05).abs() < 1e-4);
            assert!((reversible_clipped_pass_secs(400.0, 101, 0, 1, 4.0) - 0.05).abs() < 1e-4);
        }
    }

    #[test]
    fn reversible_resume_phase_invalidates_when_bounds_change() {
        let fwd = Easing::Linear;
        let rev = Easing::Linear;
        // Cached phase 0.5 at frame 30 on range 0..=60.
        let cached = Some((0, 60, 30, 1.0, 0.5));

        // Same range reuses cached phase.
        assert!(
            (resolve_reversible_resume_phase(cached, 0, 60, 30.0, 30, 1.0, fwd, rev) - 0.5).abs()
                < 1e-6
        );

        // Range start moved to 30 (30..=60): must recompute from pos=30 -> phase 0.0, not 0.5!
        let recomputed = resolve_reversible_resume_phase(cached, 30, 60, 30.0, 30, 1.0, fwd, rev);
        assert!(
            recomputed.abs() < 1e-6,
            "expected phase 0.0 after moving lo to 30, got {recomputed}"
        );
    }

    #[cfg(feature = "nsh")]
    #[test]
    fn current_color_mode_distinguishes_pure_tint_from_mixed_artwork() {
        let peertube = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><defs><mask id="m"><path d="M4 1l16 11-16 11Z" fill="#fff"/></mask></defs><path d="M0 0h24v24H0z" fill="currentColor" mask="url(#m)"/></svg>"##;
        let compiled_peertube =
            vecanim_compiler::compile_svg(peertube, vecanim_compiler::CompileOptions::default())
                .expect("compile peertube");
        assert_eq!(
            compiled_current_color_mode(&compiled_peertube, None),
            CurrentColorMode::PureTint
        );
        assert_eq!(
            compiled_current_color_mode(&compiled_peertube, Some(Rgb::new(255, 0, 0))),
            CurrentColorMode::None
        );

        let mixed = r##"<svg xmlns="http://www.w3.org/2000/svg" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path d="M4 5h10v14H4z"/><circle cx="5" cy="7.5" fill="red" stroke="none" r="1"/></svg>"##;
        let compiled_mixed =
            vecanim_compiler::compile_svg(mixed, vecanim_compiler::CompileOptions::default())
                .expect("compile mixed");
        assert_eq!(
            compiled_current_color_mode(&compiled_mixed, None),
            CurrentColorMode::Mixed {
                initial_pure: false
            }
        );

        // Verify `current_color_tint_style` uses `StyleDecl::Set(TintColor, CurrentColor)`.
        let style = crate::nsh::current_color_tint_style();
        assert_eq!(
            style.decls(),
            &[nsh_core::StyleDecl::Set(
                nsh_core::StyleKey::TintColor,
                nsh_core::PropertyValue::CurrentColor,
            )]
        );
    }

    #[test]
    fn web_probe_tracker_preserves_completed_decode_across_same_uri_style_invalidation() {
        let mut state = DoubleBufferState::new();
        let mut probes = WebProbeTracker::default();

        // 1. Load target frame 3 into back slot 1.
        let action = state.plan_update(Some(3), 1, false, false, false);
        let BufferAction::LoadIntoBack { pending } = action else {
            panic!("expected LoadIntoBack, got {action:?}");
        };
        assert_eq!(pending.slot, 1);
        let gen1 = probes.begin_load(1);

        // 2. Probe finishes decoding before next_frame().await completes.
        let loaded_gen = probes.mark_loaded(1);
        assert_eq!(loaded_gen, gen1);
        assert!(probes.is_current(1, loaded_gen));

        // 3. `bank_rev` increments with an unchanged URI on slot 1.
        state.invalidate_for_style_change();
        let action2 = state.plan_update(Some(3), 1, false, false, true);
        let BufferAction::AwaitInFlightBack { pending: p2 } = action2 else {
            panic!("expected AwaitInFlightBack, got {action2:?}");
        };
        // Tracker still reports slot 1 decoded at `gen1`, allowing immediate reschedule instead of 450ms stall.
        assert_eq!(probes.loaded_gen(p2.slot), Some(gen1));
        assert!(probes.is_current(p2.slot, gen1));
        let outcome = state.on_load(p2.slot, 1, Some(3), true);
        assert_eq!(
            outcome,
            LoadOutcome::Commit {
                slot: 1,
                target: Some(3)
            }
        );

        // 4. Counterpart: loading a DIFFERENT URI into slot 1 bumps generation and invalidates old settle task.
        let gen2 = probes.begin_load(1);
        assert_ne!(gen2, gen1);
        assert!(!probes.is_current(1, gen1));
        assert_eq!(probes.loaded_gen(1), None);
    }

    #[test]
    fn intro_loop_scrub_handles_intro_only_single_loop_frame_and_multi_loop_ranges() {
        // Mirrors `line-md/loading-twotone-loop`: 1.2s intro (24 frames) + 1.5s loop (48 frames) = 72 frames.
        let intro_ms = 1200.0;
        let loop_ms = 1500.0;
        let intro_frames = 24;
        let total = 72;

        // Range 0..=23 (strictly inside intro): looping wraps back to 0..=23.
        let (pos_intro, idx_intro, done_intro) = step_intro_loop_scrub(
            23.75,
            0.03125,
            1.0,
            0,
            23,
            true,
            intro_ms,
            loop_ms,
            intro_frames,
            total,
        );
        assert!(!done_intro);
        assert_eq!(
            idx_intro, 0,
            "intro-only range should wrap to 0, got pos={pos_intro}"
        );
        assert!(pos_intro < 1.0);

        // Range 0..=24 (intro + single loop frame 24): once intro completes, must hold at 24 instead of replaying intro!
        let (pos_single, idx_single, done_single) = step_intro_loop_scrub(
            23.75,
            0.03125,
            1.0,
            0,
            24,
            true,
            intro_ms,
            loop_ms,
            intro_frames,
            total,
        );
        assert!(!done_single);
        assert_eq!(idx_single, 24);
        assert!(
            (pos_single - 24.0).abs() < 1e-4,
            "single loop frame boundary 0..=24 must hold on 24, got {pos_single}"
        );
        // Subsequent steps stay held at 24.
        let (pos_single_2, idx_single_2, done_single_2) = step_intro_loop_scrub(
            pos_single,
            0.03125,
            1.0,
            0,
            24,
            true,
            intro_ms,
            loop_ms,
            intro_frames,
            total,
        );
        assert!(!done_single_2);
        assert_eq!(idx_single_2, 24);
        assert!((pos_single_2 - 24.0).abs() < 1e-4);

        // A-7: Range 0..=25 (intro + 2 loop frames 24..=25) at 31.25ms ticks (32 fps = 1 frame/tick):
        // must alternate 24 -> 25 -> 24 -> 25 across cycles instead of aliasing onto 24.
        let mut pos = 23.75;
        let mut seen = Vec::new();
        for _ in 0..6 {
            let (next_pos, idx, done) = step_intro_loop_scrub(
                pos,
                0.03125,
                1.0,
                0,
                25,
                true,
                intro_ms,
                loop_ms,
                intro_frames,
                total,
            );
            assert!(!done);
            pos = next_pos;
            seen.push(idx);
        }
        assert_eq!(seen, vec![24, 25, 24, 25, 24, 25]);

        // Linear 2-frame loop (0..=1 at 1 frame/tick) also alternates cleanly.
        let mut lpos = 0.0;
        let mut lseen = Vec::new();
        for _ in 0..4 {
            let (next_pos, idx, done) = step_linear_scrub(lpos, 0.03125, 32.0, 0, 1, true);
            assert!(!done);
            lpos = next_pos;
            lseen.push(idx);
        }
        assert_eq!(lseen, vec![1, 0, 1, 0]);

        // Non-looping on 0..=24 finishes cleanly at 24.
        let (pos_once, idx_once, done_once) = step_intro_loop_scrub(
            23.5,
            0.1,
            1.0,
            0,
            24,
            false,
            intro_ms,
            loop_ms,
            intro_frames,
            total,
        );
        assert!(done_once);
        assert_eq!(idx_once, 24);
        assert!((pos_once - 24.0).abs() < 1e-4);

        // F-11: `line-md/my-location-loop` (intro=1100ms/24f, loop=30000ms/60f, total=84):
        // stepping across the intro->loop boundary must split `dt` at frame 24 instead of
        // applying intro_fps to the loop remainder.
        let (ml_pos, ml_idx, ml_done) =
            step_intro_loop_scrub(23.8, 0.1, 1.0, 0, 83, true, 1100.0, 30000.0, 24, 84);
        assert!(!ml_done);
        assert_eq!(ml_idx, 24);
        assert!(
            (ml_pos - 24.18167).abs() < 1e-3,
            "expected ~24.1817 after boundary split, got {ml_pos}"
        );

        // F-11 one-shot total duration matches `animated_frame_bank` (`intro_secs + loop_secs`).
        let mut op = 0.0_f32;
        let mut elapsed = 0.0_f32;
        let step_dt = 0.05_f32;
        let mut completed_at = None;
        for _ in 0..700 {
            let (next_p, idx, done) =
                step_intro_loop_scrub(op, step_dt, 1.0, 0, 83, false, 1100.0, 30000.0, 24, 84);
            elapsed += step_dt;
            op = next_p;
            if done {
                assert_eq!(idx, 83);
                completed_at = Some(elapsed);
                break;
            }
        }
        let completed_at = completed_at.expect("one-shot intro+loop completed");
        assert!(
            (completed_at - 31.1).abs() <= step_dt + 1e-3,
            "expected one-shot completion at 31.1s, got {completed_at}s"
        );
    }

    #[test]
    fn phased_scrub_loop_and_oneshot_preserve_exact_phase_durations() {
        // A-11: 4-frame Phased (forward_count=2, total=4, 1000ms + 1000ms) must loop in 2000ms, not 2500ms.
        let mut pos = 0.0_f32;
        let dt = 0.03125_f32; // exact binary fraction 1/32s -> 64 ticks = 2000ms
        let mut wrapped_at_ms = None;
        let mut seen = Vec::new();
        for step in 1..=100 {
            let prev = pos;
            let (next_pos, idx, done) =
                step_phased_scrub(pos, dt, 1.0, 0, 3, true, 1000.0, 1000.0, 2, 4);
            assert!(!done);
            seen.push(idx);
            if next_pos < prev && wrapped_at_ms.is_none() {
                wrapped_at_ms = Some(step as f32 * dt * 1000.0);
            }
            pos = next_pos;
        }
        assert_eq!(wrapped_at_ms, Some(2000.0));
        assert!(seen.contains(&0) && seen.contains(&1) && seen.contains(&2) && seen.contains(&3));

        // Kubai 92-frame Phased (61 forward + 31 reverse, 460ms + 460ms) must loop in 920ms, not 934.84ms.
        let mut kpos = 0.0_f32;
        let kdt = 0.005_f32;
        let mut kwrapped_ms = None;
        for step in 1..=250 {
            let prev = kpos;
            let (next_pos, _, done) =
                step_phased_scrub(kpos, kdt, 1.0, 0, 91, true, 460.0, 460.0, 61, 92);
            assert!(!done);
            if next_pos < prev && kwrapped_ms.is_none() {
                kwrapped_ms = Some(step as f32 * kdt * 1000.0);
            }
            kpos = next_pos;
        }
        assert!(
            (kwrapped_ms.expect("kubai phased wrapped") - 920.0).abs() <= 5.0,
            "kubai 92-frame phased cycle should be 920ms, got {kwrapped_ms:?}"
        );

        // Non-looping Kubai 92-frame finishes at frame 91 in 920ms.
        let mut opos = 0.0_f32;
        let mut finished_ms = None;
        for step in 1..=250 {
            let (next_pos, idx, done) =
                step_phased_scrub(opos, kdt, 1.0, 0, 91, false, 460.0, 460.0, 61, 92);
            opos = next_pos;
            if done {
                assert_eq!(idx, 91);
                finished_ms = Some(step as f32 * kdt * 1000.0);
                break;
            }
        }
        assert!(
            (finished_ms.expect("kubai phased finished") - 920.0).abs() <= 5.0,
            "kubai one-shot phased duration should be 920ms, got {finished_ms:?}"
        );

        // F-10: 60 Hz continuous multi-cycle Kubai 92-frame Phased (61+31, 460ms+460ms)
        // must split `dt` at wrap-around using `fwd_fps`, preventing cumulative drift.
        let mut p60 = 0.0_f32;
        let dt60 = 1.0_f32 / 60.0;
        let mut checkpoints = std::collections::HashMap::new();
        for tick in 1..=277 {
            let (next_p, idx, done) =
                step_phased_scrub(p60, dt60, 1.0, 0, 91, true, 460.0, 460.0, 61, 92);
            assert!(!done);
            p60 = next_p;
            if matches!(tick, 55 | 56 | 111 | 166 | 277) {
                checkpoints.insert(tick, (p60, idx));
            }
        }
        for &(tick, exp_pos, exp_idx) in &[
            (55usize, 91.7754_f32, 91usize),
            (56, 1.7681, 1),
            (111, 1.3261, 1),
            (166, 0.8841, 0),
            (277, 2.2101, 2),
        ] {
            let (got_pos, got_idx) = checkpoints[&tick];
            assert_eq!(
                got_idx, exp_idx,
                "tick {tick}: expected frame {exp_idx}, got {got_idx} (pos={got_pos})"
            );
            assert!(
                (got_pos - exp_pos).abs() < 0.01,
                "tick {tick}: expected pos {exp_pos}, got {got_pos}"
            );
        }

        // Multi-cycle jump (`dt = 5 * 2.0s = 10.0s` exact binary cycle, plus `5 * 0.92s + 0.01s`
        // Kubai jump) lands cleanly without cumulative drift.
        let (exact_pos, exact_idx, exact_done) =
            step_phased_scrub(0.0, 10.0, 1.0, 0, 3, true, 1000.0, 1000.0, 2, 4);
        assert!(!exact_done);
        assert_eq!(exact_idx, 0);
        assert!(exact_pos.abs() < 1e-4);

        let (jump_pos, jump_idx, jump_done) =
            step_phased_scrub(0.0, 4.61, 1.0, 0, 91, true, 460.0, 460.0, 61, 92);
        assert!(!jump_done);
        assert_eq!(jump_idx, 1);
        assert!(
            (jump_pos - 1.3261).abs() < 0.01,
            "expected ~1.3261 after 5 cycles + 10ms, got {jump_pos}"
        );
    }

    #[cfg(feature = "nsh")]
    #[test]
    fn compiled_frame_bank_renders_stage2_frames_and_tints_pure_current_color() {
        let raw_pure = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M4 12h16" stroke="currentColor" stroke-width="2"><animate attributeName="opacity" values="0;1" dur="1s"/></path></svg>"#;
        let compiled =
            vecanim_compiler::compile_svg(raw_pure, vecanim_compiler::CompileOptions::default())
                .expect("compile animated svg");
        assert!(compiled.is_animated());
        assert!(compiled.is_pure_current_color());

        let bank_inherited = build_compiled_frame_bank(&compiled, 4, None, None, None, 24.0, true);
        assert_eq!(bank_inherited.frames.len(), 4);
        assert!(bank_inherited.tint_current_color);
        let (_, _, tint_none) = bank_inherited.frame_for_single(0).unwrap();
        assert!(tint_none);

        let bank_red = build_compiled_frame_bank(
            &compiled,
            4,
            None,
            Some(Rgb::new(255, 0, 0)),
            None,
            24.0,
            true,
        );
        assert_eq!(bank_red.frames.len(), 4);
        assert!(!bank_red.tint_current_color);
        let (_, _, tint_red) = bank_red.frame_for_single(0).unwrap();
        assert!(!tint_red);

        // When `allow_rgba` is false (SVG player), explicit color must stay SVG markup.
        let bank_svg_only = build_compiled_frame_bank(
            &compiled,
            4,
            None,
            Some(Rgb::new(255, 0, 0)),
            None,
            24.0,
            false,
        );
        assert!(!bank_svg_only.supersample);
    }

    #[cfg(feature = "nsh")]
    #[test]
    fn external_rest_frame_requires_return_phase_for_phased_last_frame() {
        let forward_only = AnimationSpec::new(
            PlaybackMode::Phased {
                forward_ms: 460.0,
                reverse_ms: 460.0,
                forward_count: 4,
            },
            4,
        );
        assert!(is_external_rest_frame(forward_only, 0));
        assert!(!is_external_rest_frame(forward_only, 1));
        assert!(!is_external_rest_frame(forward_only, 3));

        let with_return = AnimationSpec::new(
            PlaybackMode::Phased {
                forward_ms: 460.0,
                reverse_ms: 460.0,
                forward_count: 4,
            },
            8,
        );
        assert!(is_external_rest_frame(with_return, 0));
        assert!(!is_external_rest_frame(with_return, 3));
        assert!(is_external_rest_frame(with_return, 7));

        let reversible = AnimationSpec::new(
            PlaybackMode::Reversible {
                forward_ms: 300.0,
                reverse_ms: 300.0,
                forward_easing: Easing::Linear,
                reverse_easing: Easing::Linear,
            },
            6,
        );
        assert!(is_external_rest_frame(reversible, 0));
        assert!(!is_external_rest_frame(reversible, 5));

        let oneshot = AnimationSpec::new(
            PlaybackMode::OneShot {
                duration_ms: 400.0,
                reset_on_end: false,
            },
            5,
        );
        assert!(!is_external_rest_frame(oneshot, 0));
        assert!(!is_external_rest_frame(oneshot, 4));
    }
}
