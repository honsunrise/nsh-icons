//! Catalog data and selection bindings for the application's continuous grid.
use super::catalog_flow;
use super::chrome_icons::Lucide;
use super::components as ui;
use super::thumbnails::{Thumbnail, Thumbnails};
use crate::{
    i18n,
    model::{self, Item, KubaiLineVariant, KubaiVariant, Library},
    state::{ClearScope, SiteState},
    store::CollectionKind,
    theme,
};
use nsh_core::{element::ImageSrc, prelude::*};
use nsh_icons_kubai::line::LineShape;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

const STYLE_FRAME_BUDGET: Duration = Duration::from_micros(3000);
const SCROLL_EVENT_BUDGET: Duration = Duration::from_micros(1500);
const SCROLL_BURST_WINDOW: Duration = Duration::from_millis(55);
const FAST_FLING_WINDOW: Duration = Duration::from_millis(75);
const MAX_COLD_KUBAI_LINE_PER_FRAME: usize = 4;
const MAX_COLD_KUBAI_LAYERED_PER_FRAME: usize = 5;
const MAX_COLD_PUBLISHER_STYLE_PER_FRAME: usize = 6;
const MAX_COLD_PUBLISHER_SCROLL_PER_FRAME: usize = 10;
const MAX_COLD_KUBAI_SCROLL_EVENT: usize = 2;
const MAX_COLD_PUBLISHER_SCROLL_EVENT: usize = 5;
const MAX_WARM_KUBAI_LINE_SWAPS_PER_FRAME: usize = 16;
const MAX_WARM_KUBAI_LAYERED_SWAPS_PER_FRAME: usize = 27;
const MAX_WARM_PUBLISHER_STYLE_SWAPS_PER_FRAME: usize = 12;
const MAX_WARM_FEED_KUBAI_PER_FRAME: usize = 5;
const MAX_WARM_PUBLISHER_FEED_SWAPS_PER_FRAME: usize = 10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum PendingKind {
    WarmStyle {
        is_kubai_line: bool,
        is_kubai_layered: bool,
    },
    ColdStyle {
        is_kubai_line: bool,
        is_kubai_layered: bool,
    },
    WarmFeed {
        is_kubai_line: bool,
        is_kubai_layered: bool,
    },
    ColdScroll {
        is_kubai_line: bool,
        is_kubai_layered: bool,
    },
}

fn catalog_visible_index_range(scroll_y: f32, width: f32, height: f32) -> (usize, usize) {
    let row_pitch = ui::CATALOG_ROW_HEIGHT + ui::CATALOG_GAP;
    let cols = if width > 0.0 {
        catalog_flow::columns(width)
    } else {
        8
    };
    let eff_height = if height > 0.0 { height } else { 760.0 };
    let first_row = (scroll_y.max(0.0) / row_pitch).floor() as usize;
    let visible_rows = ((eff_height / row_pitch).ceil() as usize).max(1) + 1;
    let start = first_row.saturating_mul(cols);
    let end = first_row.saturating_add(visible_rows).saturating_mul(cols);
    (start, end)
}

fn tile_priority_key(index: usize, vis_start: usize, vis_end: usize) -> (u8, usize) {
    if index >= vis_start && index < vis_end {
        (0, index - vis_start)
    } else if index >= vis_end {
        (1, index - vis_end)
    } else {
        (2, vis_start - index)
    }
}

struct PendingTile {
    owner: Owner,
    wake: Signal<u64>,
    queued_gen: Rc<Cell<u64>>,
    index: usize,
    kind: PendingKind,
}

#[derive(Clone)]
struct TileWake {
    owner: Owner,
    wake: Signal<u64>,
    queued_gen: Rc<Cell<u64>>,
    index: usize,
}

struct LoadedSlots {
    slots: [Option<(Item, ImageSrc)>; 2],
    next_slot: usize,
}

impl LoadedSlots {
    fn new() -> Self {
        Self {
            slots: [None, None],
            next_slot: 0,
        }
    }

    fn contains(&self, item: Item, source: &ImageSrc) -> bool {
        self.slots
            .iter()
            .flatten()
            .any(|(it, src)| *it == item && src == source)
    }

    fn record(
        &mut self,
        item: Item,
        source: ImageSrc,
        active: Option<&(Item, Thumbnail)>,
        same_item: bool,
    ) {
        if self.contains(item, &source) {
            return;
        }
        // Mirror `reactive_keyed_svg_view`'s 2-slot buffer:
        // - In-place style swap (`same_item == true`): preserve the currently visible slot
        //   and write the new variant into the opposite back slot.
        // - Idle key recycle (`same_item == false`): `StaticBufferState::reset_for_key_change`
        //   reuses the previously active slot in place and keeps the opposite slot intact.
        let target = if let Some((active_item, active_thumb)) = active {
            let active_slot = if self.slots[0]
                .as_ref()
                .is_some_and(|(it, src)| *it == *active_item && *src == active_thumb.source)
            {
                Some(0)
            } else if self.slots[1]
                .as_ref()
                .is_some_and(|(it, src)| *it == *active_item && *src == active_thumb.source)
            {
                Some(1)
            } else {
                None
            };
            match active_slot {
                Some(slot) if same_item => slot ^ 1,
                Some(slot) => slot,
                None => {
                    let s = self.next_slot;
                    self.next_slot ^= 1;
                    s
                }
            }
        } else {
            let s = self.next_slot;
            self.next_slot ^= 1;
            s
        };
        self.slots[target] = Some((item, source));
        self.next_slot = target ^ 1;
    }

    fn clear(&mut self) {
        self.slots = [None, None];
        self.next_slot = 0;
    }
}

struct StyleFramePacer {
    owner: Owner,
    dock_moving: Signal<bool>,
    generation: Cell<u64>,
    yield_first_frame: Cell<bool>,
    feed_wave_active: Cell<bool>,
    in_raf_drain: Cell<bool>,
    frame_start: Cell<Option<nsh_core::time::Instant>>,
    cold_count: Cell<usize>,
    warm_count: Cell<usize>,
    scroll_event_start: Cell<Option<nsh_core::time::Instant>>,
    scroll_event_cold: Cell<usize>,
    scroll_burst_until: Cell<Option<nsh_core::time::Instant>>,
    fast_fling_until: Cell<Option<nsh_core::time::Instant>>,
    raf_armed: Cell<bool>,
    queue: RefCell<Vec<PendingTile>>,
    queue_sorted: Cell<bool>,
    scroll_y: Cell<f32>,
    viewport_width: Cell<f32>,
    viewport_height: Cell<f32>,
}

impl StyleFramePacer {
    fn new(owner: Owner, dock_moving: Signal<bool>) -> Rc<Self> {
        Rc::new(Self {
            owner,
            dock_moving,
            generation: Cell::new(1_u64),
            yield_first_frame: Cell::new(false),
            feed_wave_active: Cell::new(false),
            in_raf_drain: Cell::new(false),
            frame_start: Cell::new(None),
            cold_count: Cell::new(0),
            warm_count: Cell::new(0),
            scroll_event_start: Cell::new(None),
            scroll_event_cold: Cell::new(0),
            scroll_burst_until: Cell::new(None),
            fast_fling_until: Cell::new(None),
            raf_armed: Cell::new(false),
            queue: RefCell::new(Vec::new()),
            queue_sorted: Cell::new(false),
            scroll_y: Cell::new(0.0),
            viewport_width: Cell::new(0.0),
            viewport_height: Cell::new(0.0),
        })
    }

    fn set_scroll_y(&self, y: f32) {
        self.scroll_y.set(y.max(0.0));
        self.queue_sorted.set(false);
    }

    fn on_scroll(&self, y: f32, delta: f32) {
        let now = nsh_core::time::now();
        self.scroll_y.set(y.max(0.0));
        self.queue_sorted.set(false);
        self.scroll_event_start.set(Some(now));
        self.scroll_event_cold.set(0);
        self.scroll_burst_until.set(Some(now + SCROLL_BURST_WINDOW));
        if delta > 180.0 {
            self.fast_fling_until.set(Some(now + FAST_FLING_WINDOW));
        }
    }

    fn clear_scroll_state(&self) {
        self.scroll_y.set(0.0);
        self.scroll_event_start.set(None);
        self.scroll_event_cold.set(0);
        self.scroll_burst_until.set(None);
        self.fast_fling_until.set(None);
        self.queue_sorted.set(false);
    }

    fn is_scroll_burst(&self) -> bool {
        self.scroll_burst_until
            .get()
            .is_some_and(|until| nsh_core::time::now() < until)
    }

    fn is_fast_flinging(&self) -> bool {
        self.fast_fling_until
            .get()
            .is_some_and(|until| nsh_core::time::now() < until)
    }

    fn set_viewport_size(&self, width: f32, height: f32) {
        self.viewport_width.set(width.max(0.0));
        self.viewport_height.set(height.max(0.0));
    }

    fn on_style_change(self: &Rc<Self>) {
        let next_gen = self.generation.get().wrapping_add(1).max(1);
        self.generation.set(next_gen);
        self.queue.borrow_mut().clear();
        self.queue_sorted.set(false);
        self.yield_first_frame.set(true);
        self.frame_start.set(None);
        self.cold_count.set(0);
        self.warm_count.set(0);
        self.arm_raf();
    }

    fn on_feed_change(self: &Rc<Self>) {
        let next_gen = self.generation.get().wrapping_add(1).max(1);
        self.generation.set(next_gen);
        self.queue.borrow_mut().clear();
        self.queue_sorted.set(false);
        self.yield_first_frame.set(true);
        self.feed_wave_active.set(true);
        self.frame_start.set(None);
        self.cold_count.set(0);
        self.warm_count.set(0);
        self.arm_raf();
    }

    fn arm_raf(self: &Rc<Self>) {
        if !self.raf_armed.replace(true) {
            let pacer = Rc::clone(self);
            self.owner.run(|| {
                request_animation_frame(move |_| {
                    pacer.drain_frame();
                });
            });
        }
    }

    fn drain_frame(self: &Rc<Self>) {
        self.raf_armed.set(false);
        if self.dock_moving.get_untracked() {
            if !self.queue.borrow().is_empty() {
                self.arm_raf();
            }
            return;
        }
        self.yield_first_frame.set(false);
        self.frame_start.set(None);
        self.cold_count.set(0);
        self.warm_count.set(0);

        let cur_gen = self.generation.get();
        let flinging = self.is_fast_flinging();
        let mut to_wake: Vec<Signal<u64>> =
            Vec::with_capacity(MAX_WARM_PUBLISHER_FEED_SWAPS_PER_FRAME);
        {
            let mut q = self.queue.borrow_mut();
            if flinging
                && !self.feed_wave_active.get()
                && q.iter()
                    .all(|t| matches!(t.kind, PendingKind::ColdScroll { .. }))
            {
                // Wait for high-velocity fling to settle before decoding deferred scroll cells.
                drop(q);
                if !self.queue.borrow().is_empty() {
                    self.arm_raf();
                }
                return;
            }
            if !self.queue_sorted.get() && q.len() > 1 {
                let (vis_start, vis_end) = catalog_visible_index_range(
                    self.scroll_y.get(),
                    self.viewport_width.get(),
                    self.viewport_height.get(),
                );
                // Reverse-sort so the highest-priority visible tiles sit at the back for O(1) pop.
                q.sort_unstable_by(|a, b| {
                    tile_priority_key(b.index, vis_start, vis_end)
                        .cmp(&tile_priority_key(a.index, vis_start, vis_end))
                });
                self.queue_sorted.set(true);
            }
            let mut planned_cold = 0usize;
            let mut planned_warm = 0usize;
            while let Some(tile) = q.pop() {
                if !tile.owner.is_live() || tile.queued_gen.get() != cur_gen {
                    continue;
                }
                let (is_warm, cold_weight, max_cold, max_warm) = match tile.kind {
                    PendingKind::WarmStyle {
                        is_kubai_line,
                        is_kubai_layered,
                    } => (
                        true,
                        if is_kubai_line { 3 } else { 2 },
                        if is_kubai_line {
                            MAX_COLD_KUBAI_LINE_PER_FRAME
                        } else if is_kubai_layered {
                            MAX_COLD_KUBAI_LAYERED_PER_FRAME
                        } else {
                            MAX_COLD_PUBLISHER_STYLE_PER_FRAME
                        },
                        if is_kubai_line {
                            MAX_WARM_KUBAI_LINE_SWAPS_PER_FRAME
                        } else if is_kubai_layered {
                            MAX_WARM_KUBAI_LAYERED_SWAPS_PER_FRAME
                        } else {
                            MAX_WARM_PUBLISHER_STYLE_SWAPS_PER_FRAME
                        },
                    ),
                    PendingKind::ColdStyle {
                        is_kubai_line,
                        is_kubai_layered,
                    } => (
                        false,
                        if is_kubai_line { 3 } else { 2 },
                        if is_kubai_line {
                            MAX_COLD_KUBAI_LINE_PER_FRAME
                        } else if is_kubai_layered {
                            MAX_COLD_KUBAI_LAYERED_PER_FRAME
                        } else {
                            MAX_COLD_PUBLISHER_STYLE_PER_FRAME
                        },
                        if is_kubai_line {
                            MAX_WARM_KUBAI_LINE_SWAPS_PER_FRAME
                        } else if is_kubai_layered {
                            MAX_WARM_KUBAI_LAYERED_SWAPS_PER_FRAME
                        } else {
                            MAX_WARM_PUBLISHER_STYLE_SWAPS_PER_FRAME
                        },
                    ),
                    PendingKind::WarmFeed {
                        is_kubai_line,
                        is_kubai_layered,
                    } => {
                        let max_w = if is_kubai_line || is_kubai_layered {
                            MAX_WARM_FEED_KUBAI_PER_FRAME
                        } else {
                            MAX_WARM_PUBLISHER_FEED_SWAPS_PER_FRAME
                        };
                        (true, 2, MAX_COLD_PUBLISHER_SCROLL_PER_FRAME, max_w)
                    }
                    PendingKind::ColdScroll {
                        is_kubai_line,
                        is_kubai_layered,
                    } => {
                        if flinging && !self.feed_wave_active.get() {
                            q.push(tile);
                            break;
                        }
                        let max_c = if is_kubai_line {
                            MAX_COLD_KUBAI_LINE_PER_FRAME
                        } else if is_kubai_layered {
                            MAX_COLD_KUBAI_LAYERED_PER_FRAME
                        } else {
                            MAX_COLD_PUBLISHER_SCROLL_PER_FRAME
                        };
                        (false, 2, max_c, MAX_WARM_PUBLISHER_FEED_SWAPS_PER_FRAME)
                    }
                };
                let planned_cost = planned_cold * cold_weight + planned_warm;
                let fits = if is_warm {
                    planned_cost < max_warm
                } else {
                    planned_cold < max_cold && (planned_cold == 0 || planned_cost < max_warm)
                };
                if !fits {
                    q.push(tile);
                    break;
                }
                tile.queued_gen.set(0);
                if is_warm {
                    planned_warm += 1;
                } else {
                    planned_cold += 1;
                }
                to_wake.push(tile.wake);
            }
        }

        if !to_wake.is_empty() {
            self.in_raf_drain.set(true);
            batch(|| {
                for wake in to_wake {
                    if let Some(cur) = untracked(|| wake.try_get()) {
                        let _ = wake.try_set(cur.wrapping_add(1));
                    }
                }
            });
            self.in_raf_drain.set(false);
        }

        if !self.queue.borrow().is_empty() {
            self.arm_raf();
        } else {
            self.feed_wave_active.set(false);
        }
    }

    fn defer_tile(self: &Rc<Self>, tile: &TileWake, kind: PendingKind) {
        // Subscribe only this tile to its own wake signal so subsequent frames
        // evaluate only the popped batch instead of broadcasting to every mounted cell.
        let _ = tile.wake.get();
        let cur_gen = self.generation.get();
        if tile.queued_gen.get() != cur_gen {
            tile.queued_gen.set(cur_gen);
            self.queue.borrow_mut().push(PendingTile {
                owner: tile.owner,
                wake: tile.wake,
                queued_gen: Rc::clone(&tile.queued_gen),
                index: tile.index,
                kind,
            });
            self.queue_sorted.set(false);
        }
        self.arm_raf();
    }

    fn dom_cost(&self, is_kubai_line: bool) -> usize {
        let cold_weight = if is_kubai_line { 3 } else { 2 };
        self.cold_count.get() * cold_weight + self.warm_count.get()
    }

    fn budget_exceeded(&self) -> bool {
        self.frame_start.get().is_some_and(|t| {
            nsh_core::time::now().saturating_duration_since(t) >= STYLE_FRAME_BUDGET
        })
    }

    fn is_yielding_first_frame(&self) -> bool {
        self.yield_first_frame.get()
    }

    fn claim_warm_swap(
        self: &Rc<Self>,
        tile: &TileWake,
        is_kubai_line: bool,
        is_kubai_layered: bool,
    ) -> bool {
        if self.yield_first_frame.get() {
            self.defer_tile(
                tile,
                PendingKind::WarmStyle {
                    is_kubai_line,
                    is_kubai_layered,
                },
            );
            return false;
        }
        let max_warm = if is_kubai_line {
            MAX_WARM_KUBAI_LINE_SWAPS_PER_FRAME
        } else if is_kubai_layered {
            MAX_WARM_KUBAI_LAYERED_SWAPS_PER_FRAME
        } else {
            MAX_WARM_PUBLISHER_STYLE_SWAPS_PER_FRAME
        };
        let cost = self.dom_cost(is_kubai_line);
        if cost >= max_warm || (cost > 0 && self.budget_exceeded()) {
            self.defer_tile(
                tile,
                PendingKind::WarmStyle {
                    is_kubai_line,
                    is_kubai_layered,
                },
            );
            return false;
        }
        if self.frame_start.get().is_none() {
            self.frame_start.set(Some(nsh_core::time::now()));
        }
        self.warm_count.set(self.warm_count.get() + 1);
        true
    }

    fn claim_cold_slot(
        self: &Rc<Self>,
        tile: &TileWake,
        is_kubai_line: bool,
        is_kubai_layered: bool,
    ) -> bool {
        if self.yield_first_frame.get() {
            self.defer_tile(
                tile,
                PendingKind::ColdStyle {
                    is_kubai_line,
                    is_kubai_layered,
                },
            );
            return false;
        }
        let cold = self.cold_count.get();
        let max_cold = if is_kubai_line {
            MAX_COLD_KUBAI_LINE_PER_FRAME
        } else if is_kubai_layered {
            MAX_COLD_KUBAI_LAYERED_PER_FRAME
        } else {
            MAX_COLD_PUBLISHER_STYLE_PER_FRAME
        };
        let max_warm = if is_kubai_line {
            MAX_WARM_KUBAI_LINE_SWAPS_PER_FRAME
        } else if is_kubai_layered {
            MAX_WARM_KUBAI_LAYERED_SWAPS_PER_FRAME
        } else {
            MAX_WARM_PUBLISHER_STYLE_SWAPS_PER_FRAME
        };
        if cold >= max_cold
            || (cold > 0 && (self.dom_cost(is_kubai_line) >= max_warm || self.budget_exceeded()))
        {
            self.defer_tile(
                tile,
                PendingKind::ColdStyle {
                    is_kubai_line,
                    is_kubai_layered,
                },
            );
            return false;
        }
        if self.frame_start.get().is_none() {
            self.frame_start.set(Some(nsh_core::time::now()));
        }
        self.cold_count.set(cold + 1);
        true
    }

    fn claim_feed_warm_slot(
        self: &Rc<Self>,
        tile: &TileWake,
        is_kubai_line: bool,
        is_kubai_layered: bool,
    ) -> bool {
        if !self.feed_wave_active.get() {
            return true;
        }
        let kind = PendingKind::WarmFeed {
            is_kubai_line,
            is_kubai_layered,
        };
        if self.yield_first_frame.get() {
            self.defer_tile(tile, kind);
            return false;
        }
        let max_warm = if is_kubai_line || is_kubai_layered {
            MAX_WARM_FEED_KUBAI_PER_FRAME
        } else {
            MAX_WARM_PUBLISHER_FEED_SWAPS_PER_FRAME
        };
        let cost = self.dom_cost(is_kubai_line);
        if cost >= max_warm || (cost > 0 && self.budget_exceeded()) {
            self.defer_tile(tile, kind);
            return false;
        }
        if self.frame_start.get().is_none() {
            self.frame_start.set(Some(nsh_core::time::now()));
        }
        self.warm_count.set(self.warm_count.get() + 1);
        true
    }

    fn claim_scroll_cold_slot(
        self: &Rc<Self>,
        tile: &TileWake,
        is_kubai_line: bool,
        is_kubai_layered: bool,
    ) -> bool {
        let kind = PendingKind::ColdScroll {
            is_kubai_line,
            is_kubai_layered,
        };
        if self.yield_first_frame.get() {
            self.defer_tile(tile, kind);
            return false;
        }
        if self.feed_wave_active.get() || self.in_raf_drain.get() {
            let cold = self.cold_count.get();
            let max_cold = if is_kubai_line {
                MAX_COLD_KUBAI_LINE_PER_FRAME
            } else if is_kubai_layered {
                MAX_COLD_KUBAI_LAYERED_PER_FRAME
            } else {
                MAX_COLD_PUBLISHER_SCROLL_PER_FRAME
            };
            if cold >= max_cold || (cold > 0 && self.budget_exceeded()) {
                self.defer_tile(tile, kind);
                return false;
            }
            if self.frame_start.get().is_none() {
                self.frame_start.set(Some(nsh_core::time::now()));
            }
            self.cold_count.set(cold + 1);
            return true;
        }
        if self.is_fast_flinging() {
            self.defer_tile(tile, kind);
            return false;
        }
        if !self.is_scroll_burst() {
            return true;
        }
        let now = nsh_core::time::now();
        let start = match self.scroll_event_start.get() {
            Some(s) if now.saturating_duration_since(s) < Duration::from_millis(8) => s,
            _ => {
                self.scroll_event_start.set(Some(now));
                self.scroll_event_cold.set(0);
                now
            }
        };
        let count = self.scroll_event_cold.get();
        let max_event = if is_kubai_line || is_kubai_layered {
            MAX_COLD_KUBAI_SCROLL_EVENT
        } else {
            MAX_COLD_PUBLISHER_SCROLL_EVENT
        };
        if count >= max_event
            || (count > 0 && now.saturating_duration_since(start) >= SCROLL_EVENT_BUDGET)
        {
            self.defer_tile(tile, kind);
            return false;
        }
        self.scroll_event_cold.set(count + 1);
        true
    }
}

pub fn grid(
    state: SiteState,
    thumbnails: Rc<RefCell<Thumbnails>>,
    dock: super::dock::Dock,
) -> AnyElement {
    let grid_owner = Owner::current();
    let catalog = element_ref();
    let empty_seen = stored(false);
    let last_scroll_y = signal(0.0_f32);
    let last_ink = Cell::new([23_u8, 23, 23]);
    let ink = computed(move || {
        if state.semantic_open.get() {
            return last_ink.get();
        }
        let _appearance = dark();
        let rgb = color(theme::ink()).to_rgb();
        let byte = |channel: f32| (channel.clamp(0.0, 1.0) * 255.0).round() as u8;
        let next = [byte(rgb.r), byte(rgb.g), byte(rgb.b)];
        last_ink.set(next);
        next
    });
    let style_pacer = StyleFramePacer::new(grid_owner, dock.moving);
    let pacer_for_feed = Rc::clone(&style_pacer);
    let first_pos = Rc::new(Cell::new(None::<Position>));
    let pos_for_feed = Rc::clone(&first_pos);
    let feed_seq = Rc::new(Cell::new(0_u64));
    let cell_feed_rev = computed(move || {
        let _len = state.filtered.with(Vec::len);
        // Bring VirtualList's row-move memo up to date under `grid`'s permanent owner
        // so trailing `index >= count` cell owners are disposed before notifying live cells
        // (avoiding `DisposedRun` unwind traps on `wasm32` `panic = "abort"`).
        if let Some(pos) = pos_for_feed.get() {
            let _ = untracked(|| pos.count());
        }
        let next = feed_seq.get().wrapping_add(1);
        feed_seq.set(next);
        pacer_for_feed.on_feed_change();
        next
    });
    let style_epoch_seen = Cell::new(false);
    let pacer_for_epoch = Rc::clone(&style_pacer);
    let last_style_env = Cell::new((
        untracked(dark),
        state.variant.get_untracked(),
        state.line_variant.get_untracked(),
        state.grid_line_shape.get_untracked(),
    ));
    let style_epoch = computed(move || {
        if state.semantic_open.get() {
            return last_style_env.get();
        }
        let env = (
            dark(),
            state.variant.get(),
            state.line_variant.get(),
            state.grid_line_shape.get(),
        );
        let prev = last_style_env.replace(env);
        if style_epoch_seen.replace(true) && prev != env {
            pacer_for_epoch.on_style_change();
        }
        env
    });

    // Filter changes reset the list; opening/closing detail does not touch it.
    let pacer_for_reset = Rc::clone(&style_pacer);
    effect(move || {
        let _filters = (
            state.library.get(),
            state.category.get(),
            state.motion_filter.get(),
        );
        state.query.with(|_| {});
        let prev_y = last_scroll_y.get_untracked();
        last_scroll_y.set(0.0);
        pacer_for_reset.clear_scroll_state();
        if prev_y > 0.5 {
            catalog.scroll_to(point(px(0.0), px(0.0)), false);
        }
    });
    effect(move || {
        if state.filtered.with(Vec::len) > 0 {
            empty_seen.replace(false);
        }
    });
    // Undo restores the filters and then the offset that belonged to them.
    // The short delay lets the virtual list rebuild before it scrolls.
    let pacer_for_undo = Rc::clone(&style_pacer);
    effect(move || {
        if let Some(offset) = state.pending_scroll.get() {
            let pacer_for_undo = Rc::clone(&pacer_for_undo);
            set_timeout(Duration::from_millis(16), move || {
                last_scroll_y.set(offset.y.0);
                pacer_for_undo.set_scroll_y(offset.y.0);
                catalog.scroll_to(offset, false);
                state.pending_scroll.set(None);
            });
        }
    });
    let selection = computed(move || state.inspect.get().then(|| state.current()).flatten());
    let modal = computed(move || !crate::state::docked_inspector() && state.inspect.get());
    let pacer_for_layout = Rc::clone(&style_pacer);
    let pacer_for_columns = Rc::clone(&style_pacer);
    let pacer_for_scroll = Rc::clone(&style_pacer);
    view()
        .test_id("grid-panel")
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .flex_col()
        .on_layout(move |bounds: &Bounds<Points>| {
            let pad = if crate::state::wide() { 32.0 } else { 16.0 };
            let content_w = (bounds.size.width.0 - 2.0 * pad).clamp(0.0, 1440.0);
            pacer_for_layout.set_viewport_size(content_w, bounds.size.height.0);
        })
        .child(when(
            move || {
                grid_owner.is_live() && state.library.get().kind() == CollectionKind::KubaiLayered
            },
            || {
                view()
                    .test_id("nsh-kubai-layered-grid")
                    .size(px(0.0))
                    .absolute()
                    .pointer_events(PointerEvents::None)
                    .accessible(false)
            },
        ))
        .child(
            catalog_flow::flow(
                move || state.filtered.with(Vec::len),
                dock,
                last_scroll_y,
                move || pacer_for_columns.on_feed_change(),
                move |placement| {
                    let at = placement.position;
                    first_pos.set(Some(at));
                    let row_owner = Owner::current();
                    let item = computed(move || {
                        let _rev = cell_feed_rev.get();
                        if !row_owner.is_live() {
                            return None;
                        }
                        let idx = at.index();
                        if !row_owner.is_live() {
                            return None;
                        }
                        untracked(|| state.filtered.with(|items| items.get(idx).copied()))
                    });
                    let thumbnails = Rc::clone(&thumbnails);
                    let style_pacer = Rc::clone(&style_pacer);
                    let tile_wake = signal(0_u64);
                    let tile_queued_gen = Rc::new(Cell::new(0_u64));
                    let last_ready = Rc::new(RefCell::new(None::<(Item, Thumbnail)>));
                    let loaded_slots = Rc::new(RefCell::new(LoadedSlots::new()));
                    let source = computed(move || {
                        if !row_owner.is_live() {
                            return Thumbnail::pending();
                        }
                        if state.semantic_open.get() {
                            return last_ready
                                .borrow()
                                .as_ref()
                                .map_or_else(Thumbnail::pending, |(_, th)| th.clone());
                        }
                        let Some(current) = item.try_get().flatten() else {
                            *last_ready.borrow_mut() = None;
                            loaded_slots.borrow_mut().clear();
                            return Thumbnail::pending();
                        };
                        if !row_owner.is_live() {
                            return Thumbnail::pending();
                        }
                        let ink_rgb = ink.get();
                        let (dark_mode, cur_kubai_variant, cur_line_variant, cur_line_shape) =
                            style_epoch.get();
                        let kind = current.library.kind();
                        let is_kubai_line = kind == CollectionKind::KubaiLine;
                        let is_kubai_layered = kind == CollectionKind::KubaiLayered;
                        let kubai_variant = if is_kubai_layered {
                            cur_kubai_variant
                        } else {
                            KubaiVariant::Color
                        };
                        let (line_variant, line_shape) = if is_kubai_line {
                            (cur_line_variant, cur_line_shape)
                        } else {
                            (KubaiLineVariant::Outline, LineShape::ROUND)
                        };
                        let prev_same = last_ready
                            .borrow()
                            .as_ref()
                            .filter(|(prev_it, _)| *prev_it == current)
                            .map(|(_, prev_th)| prev_th.clone());
                        let tile_index = untracked(|| at.index());
                        let tile_ctx = TileWake {
                            owner: row_owner,
                            wake: tile_wake,
                            queued_gen: Rc::clone(&tile_queued_gen),
                            index: tile_index,
                        };
                        // Fast-path Frame-0 yield before touching the thumbnail LRU cache or
                        // slot trackers across all 144 mounted tiles during feed/style changes.
                        if style_pacer.is_yielding_first_frame() {
                            let kind = if prev_same.is_some() {
                                PendingKind::ColdStyle {
                                    is_kubai_line,
                                    is_kubai_layered,
                                }
                            } else {
                                PendingKind::WarmFeed {
                                    is_kubai_line,
                                    is_kubai_layered,
                                }
                            };
                            style_pacer.defer_tile(&tile_ctx, kind);
                            return prev_same.unwrap_or_else(Thumbnail::pending);
                        }
                        // Cache hits skip fast-scroll deferral and avoid subscribing to `chunk_rev`.
                        if let Some(cached) = thumbnails.borrow_mut().get_cached(
                            current,
                            ink_rgb,
                            dark_mode,
                            kubai_variant,
                            line_variant,
                            line_shape,
                        ) {
                            let same_item = prev_same.is_some();
                            if let Some(prev_thumb) = prev_same {
                                if prev_thumb.source != cached.source {
                                    let slot_hot =
                                        loaded_slots.borrow().contains(current, &cached.source);
                                    let allowed = if slot_hot {
                                        style_pacer.claim_warm_swap(
                                            &tile_ctx,
                                            is_kubai_line,
                                            is_kubai_layered,
                                        )
                                    } else {
                                        style_pacer.claim_cold_slot(
                                            &tile_ctx,
                                            is_kubai_line,
                                            is_kubai_layered,
                                        )
                                    };
                                    if !allowed {
                                        return prev_thumb;
                                    }
                                }
                            } else if !style_pacer.claim_feed_warm_slot(
                                &tile_ctx,
                                is_kubai_line,
                                is_kubai_layered,
                            ) {
                                return Thumbnail::pending();
                            }
                            let active = last_ready.borrow();
                            loaded_slots.borrow_mut().record(
                                current,
                                cached.source.clone(),
                                active.as_ref(),
                                same_item,
                            );
                            drop(active);
                            *last_ready.borrow_mut() = Some((current, cached.clone()));
                            return cached;
                        }
                        // Pace cold in-place style/theme transitions across all collections by
                        // wall-clock budget and tile cap while yielding Frame 0.
                        let same_item = prev_same.is_some();
                        if let Some(prev_thumb) = prev_same {
                            if !style_pacer.claim_cold_slot(
                                &tile_ctx,
                                is_kubai_line,
                                is_kubai_layered,
                            ) {
                                return prev_thumb;
                            }
                        } else if !style_pacer.claim_scroll_cold_slot(
                            &tile_ctx,
                            is_kubai_line,
                            is_kubai_layered,
                        ) {
                            return Thumbnail::pending();
                        }
                        let _chk = state.store.chunk_rev.get();
                        let rendered = thumbnails.borrow_mut().render_or_fetch(
                            state.store,
                            current,
                            ink_rgb,
                            dark_mode,
                            kubai_variant,
                            line_variant,
                            line_shape,
                        );
                        if rendered.ready {
                            let active = last_ready.borrow();
                            loaded_slots.borrow_mut().record(
                                current,
                                rendered.source.clone(),
                                active.as_ref(),
                                same_item,
                            );
                            drop(active);
                            *last_ready.borrow_mut() = Some((current, rendered.clone()));
                        }
                        rendered
                    });
                    tile(state, row_owner, item, source, selection, modal, placement)
                },
            )
            .test_id("icon-grid")
            .element_ref(&catalog)
            .on_scroll(move |event: &ScrollEvent| {
                state.catalog_scroll.replace(event.offset);
                let prev_y = last_scroll_y.get_untracked();
                last_scroll_y.set(event.offset.y.0);
                let delta = (event.offset.y.0 - prev_y).abs();
                pacer_for_scroll.on_scroll(event.offset.y.0, delta);
            })
            .empty(empty_state(state, empty_seen)),
        )
        .child(dynamic(move || {
            let _rev = state.store.index_rev.get();
            let _chk = state.store.chunk_rev.get();
            match state.loading.get() {
                Some(library) if crate::store::index_failed(library.0) => {
                    load_error_state(state, library).into_element()
                }
                Some(library) => loading_state(state, library).into_element(),
                None => {
                    let lib = state.library.get();
                    if crate::store::library_has_failed_chunks(lib.0) {
                        chunk_retry_banner(state, lib)
                    } else {
                        view().into_element()
                    }
                }
            }
        }))
        .into_element()
}

fn chunk_retry_banner(state: SiteState, library: Library) -> AnyElement {
    view()
        .test_id("chunk-error-banner")
        .absolute()
        .top(px(8.0))
        .end(move || px(catalog_flow::padding(super::gallery_width())))
        .z_index(3)
        .px(px(12.0))
        .py(px(8.0))
        .rounded(px(ui::RADIUS_MD))
        .border_1()
        .border_color(theme::line_strong())
        .bg(theme::popover())
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .child(
            text(move || i18n::tr_args("grid.load_failed_title", &[("name", &library.name())]))
                .font_family(theme::sans())
                .text_size(px(12.0))
                .text_color(theme::ink()),
        )
        .child(
            ui::small_action_reactive(|| i18n::tr("search.retry"))
                .test_id("chunk-retry-button")
                .on_press(move |_: &()| state.store.retry_failed_chunks(library.0)),
        )
        .into_element()
}

fn load_error_state(state: SiteState, library: Library) -> AnyElement {
    view()
        .test_id("load-error-state")
        .absolute()
        .inset_0()
        .z_index(3)
        .bg(theme::background())
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(12.0))
        .px(px(24.0))
        .child(
            text(move || i18n::tr_args("grid.load_failed_title", &[("name", &library.name())]))
                .font_family(theme::sans())
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(15.0))
                .line_height(px(22.0))
                .text_color(theme::ink()),
        )
        .child(
            text(move || i18n::tr("grid.load_failed_subtitle"))
                .font_family(theme::sans())
                .text_size(px(13.0))
                .line_height(px(18.0))
                .text_color(theme::quiet()),
        )
        .child(
            ui::small_action_reactive(|| i18n::tr("search.retry"))
                .test_id("grid-retry-button")
                .on_press(move |_: &()| state.store.retry_index(library.0)),
        )
        .into_element()
}

fn loading_state(state: SiteState, library: Library) -> AnyElement {
    let columns = catalog_flow::columns(catalog_flow::inner(super::gallery_width()));
    let mut rows = view().w_full().flex_col().gap(px(ui::CATALOG_GAP));
    for _ in 0..4 {
        let mut row = view().w_full().flex_row().gap(px(ui::CATALOG_GAP));
        for _ in 0..columns {
            row = row.child(
                view()
                    .flex_1()
                    .h(px(ui::CATALOG_ROW_HEIGHT))
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(10.0))
                    .rounded(px(10.0))
                    .child(
                        view()
                            .size(px(ui::CATALOG_ICON_SIZE))
                            .rounded(px(ui::RADIUS_MD))
                            .bg(theme::raised()),
                    )
                    .child(
                        view()
                            .w(px(56.0))
                            .h(px(8.0))
                            .rounded(px(4.0))
                            .bg(theme::raised()),
                    ),
            );
        }
        rows = rows.child(row);
    }
    view()
        .test_id("loading-state")
        .absolute()
        .inset_0()
        .z_index(3)
        .overflow_hidden()
        .bg(theme::background())
        .flex_col()
        .items_center()
        .px(move || px(super::content_horizontal_pad(state)))
        .child(
            view()
                .w_full()
                .max_w(px(1440.0))
                .flex_col()
                .gap(px(20.0))
                .child(
                    view()
                        .w_full()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            text(move || {
                                i18n::tr_args("grid.loading_title", &[("name", &library.name())])
                            })
                            .font_family(theme::sans())
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(14.0))
                            .line_height(px(20.0))
                            .text_color(theme::ink()),
                        )
                        .child(
                            text(move || i18n::tr("grid.loading_subtitle"))
                                .font_family(theme::sans())
                                .text_size(px(12.0))
                                .line_height(px(18.0))
                                .text_color(theme::quiet()),
                        ),
                )
                .child(rows),
        )
        .label(move || {
            SharedString::from(i18n::tr_args(
                "grid.loading_a11y",
                &[("name", &library.name())],
            ))
        })
        .into_element()
}

/// Delay before mounting a hover animation player on a catalog tile so fast pointer sweeps
/// across dozens of cards do not trigger redundant `FrameBank` builds.
const HOVER_INTENT_DELAY_MS: u64 = 45;

fn tile(
    state: SiteState,
    tile_owner: Owner,
    item: Memo<Option<Item>>,
    source: Memo<Thumbnail>,
    selection: Memo<Option<Item>>,
    modal: Memo<bool>,
    placement: catalog_flow::Placement,
) -> AnyElement {
    // Separate pointer presence from mounted player identity so:
    // - Hover triggers animation after a short intent delay (or immediately if already mounted).
    // - Leaving while a ready animation is mounted lets it finish smoothly at 1× speed to its
    //   static state, then unmounts on `player_settled` to free the FrameBank and 4× layers.
    // - Leaving before the debounce fires or before a lazy motion chunk arrives cancels the mount.
    // - Virtual-list slot recycling while the pointer stays inside cleanly rebinds to the new item.
    let pointer_inside = signal(false);
    let mounted = signal(None::<Item>);
    let player_visible = signal(false);
    let player_settled = signal(0_u64);
    let last_item = Rc::new(Cell::new(untracked(|| item.try_get()).flatten()));
    let hover_seq = Rc::new(Cell::new(0_u64));
    let hover_timer: Rc<RefCell<Option<Spawned<()>>>> = Rc::new(RefCell::new(None));

    let live_item = move || -> Option<Item> {
        if !tile_owner.is_live() {
            return None;
        }
        let cur = item.try_get().flatten();
        if tile_owner.is_live() { cur } else { None }
    };
    let live_item_untracked = move || -> Option<Item> {
        if !tile_owner.is_live() {
            return None;
        }
        let cur = untracked(|| item.try_get()).flatten();
        if tile_owner.is_live() { cur } else { None }
    };

    let hooks = nsh_icons_core::animation::PlaybackHooks {
        visible: player_visible,
        settled: player_settled,
    };

    let cancel_hover_timer = {
        let hover_seq = Rc::clone(&hover_seq);
        let hover_timer = Rc::clone(&hover_timer);
        move || {
            hover_seq.set(hover_seq.get().wrapping_add(1));
            if let Some(prev) = hover_timer.borrow_mut().take() {
                prev.cancel();
            }
        }
    };

    let trigger_hover = {
        let hover_seq = Rc::clone(&hover_seq);
        let hover_timer = Rc::clone(&hover_timer);
        let cancel_hover_timer = cancel_hover_timer.clone();
        move |it: Item| {
            if !tile_owner.is_live() {
                return;
            }
            cancel_hover_timer();
            let _ = pointer_inside.try_set(true);
            let modal_inspect = state.inspect.get_untracked() && !crate::state::docked_inspector();
            if reduce_motion() || modal_inspect {
                return;
            }
            if untracked(|| mounted.try_get()).flatten() == Some(it) {
                return;
            }
            let seq = hover_seq.get();
            let seq_cb = Rc::clone(&hover_seq);
            let timer_cb = Rc::clone(&hover_timer);
            let handle = tile_owner.run(|| {
                set_timeout(Duration::from_millis(HOVER_INTENT_DELAY_MS), move || {
                    let _ = timer_cb.borrow_mut().take();
                    if !tile_owner.is_live()
                        || seq_cb.get() != seq
                        || untracked(|| pointer_inside.try_get()) != Some(true)
                    {
                        return;
                    }
                    if live_item_untracked() != Some(it) {
                        return;
                    }
                    let modal_inspect =
                        state.inspect.get_untracked() && !crate::state::docked_inspector();
                    if reduce_motion() || modal_inspect {
                        return;
                    }
                    if let Some(mcid) = it.kubai_motion_chunk_id() {
                        let _ = state.store.get_or_fetch_motion_chunk(it.library.0, mcid);
                    }
                    if untracked(|| mounted.try_get()).flatten() != Some(it) {
                        let _ = mounted.try_set(Some(it));
                    }
                })
            });
            *hover_timer.borrow_mut() = Some(handle);
        }
    };

    {
        let cancel_hover_timer = cancel_hover_timer.clone();
        effect(move || {
            if !tile_owner.is_live() {
                return;
            }
            let modal_inspect = modal.get();
            let suppressed = modal_inspect || reduce_motion();
            if !suppressed || !tile_owner.is_live() {
                return;
            }
            cancel_hover_timer();
            let clear_pointer =
                modal_inspect && untracked(|| pointer_inside.try_get()) == Some(true);
            let clear_player = untracked(|| mounted.try_get()).flatten().is_some()
                || untracked(|| player_visible.try_get()) == Some(true);
            if clear_pointer || clear_player {
                batch(|| {
                    if clear_pointer {
                        let _ = pointer_inside.try_set(false);
                    }
                    if untracked(|| player_visible.try_get()) == Some(true) {
                        let _ = player_visible.try_set(false);
                    }
                    if untracked(|| mounted.try_get()).flatten().is_some() {
                        let _ = mounted.try_set(None);
                    }
                });
            }
        });
    }

    let last_env = Rc::new(RefCell::new(
        None::<(
            bool,
            Option<KubaiVariant>,
            Option<(KubaiLineVariant, LineShape)>,
        )>,
    ));
    effect(move || {
        if !tile_owner.is_live() {
            return;
        }
        let Some(active_item) = mounted.try_get().flatten() else {
            *last_env.borrow_mut() = None;
            return;
        };
        let kind = active_item.library.kind();
        let kubai_env = (kind == CollectionKind::KubaiLayered).then(|| state.variant.get());
        let line_env = (kind == CollectionKind::KubaiLine)
            .then(|| (state.line_variant.get(), state.grid_line_shape.get()));
        let cur_env = (dark(), kubai_env, line_env);
        if !tile_owner.is_live() {
            return;
        }
        let changed = {
            let mut prev = last_env.borrow_mut();
            let diff = prev.as_ref().is_some_and(|p| *p != cur_env);
            *prev = Some(cur_env);
            diff
        };
        if !changed {
            return;
        }
        // Theme or Kubai Line style flips rebuild `catalog_image`'s dynamic player; clear `mounted`
        // when the pointer already left so an interrupted settle never leaves an inactive player mounted.
        if untracked(|| pointer_inside.try_get()) != Some(true)
            && (untracked(|| mounted.try_get()).flatten().is_some()
                || untracked(|| player_visible.try_get()) == Some(true))
        {
            batch(|| {
                if untracked(|| player_visible.try_get()) == Some(true) {
                    let _ = player_visible.try_set(false);
                }
                if untracked(|| mounted.try_get()).flatten().is_some() {
                    let _ = mounted.try_set(None);
                }
            });
        }
    });

    {
        let cancel_hover_timer = cancel_hover_timer.clone();
        let trigger_hover = trigger_hover.clone();
        let hover_timer_check = Rc::clone(&hover_timer);
        effect(move || {
            if !tile_owner.is_live() {
                return;
            }
            let current = live_item();
            if !tile_owner.is_live() || current == last_item.get() {
                return;
            }
            last_item.set(current);
            if hover_timer_check.borrow().is_some() {
                cancel_hover_timer();
            }
            let vis = untracked(|| player_visible.try_get()) == Some(true);
            let mnt = untracked(|| mounted.try_get()).flatten().is_some();
            if vis || mnt {
                batch(|| {
                    if vis {
                        let _ = player_visible.try_set(false);
                    }
                    if mnt {
                        let _ = mounted.try_set(None);
                    }
                });
            }
            if untracked(|| pointer_inside.try_get()) == Some(true) {
                if let Some(it) = current.filter(|c| c.supports_motion()) {
                    trigger_hover(it);
                }
            }
        });
    }

    effect(move || {
        if !tile_owner.is_live() || player_settled.try_get().unwrap_or(0) == 0 {
            return;
        }
        if untracked(|| pointer_inside.try_get()) != Some(true)
            && untracked(|| mounted.try_get()).flatten().is_some()
        {
            batch(|| {
                if untracked(|| player_visible.try_get()) == Some(true) {
                    let _ = player_visible.try_set(false);
                }
                let _ = mounted.try_set(None);
            });
        }
    });

    let animation_item = computed(move || {
        if !tile_owner.is_live() {
            return None;
        }
        let mounted_it = mounted.try_get().flatten()?;
        let current = live_item().filter(|c| c.supports_motion())?;
        if !tile_owner.is_live() || reduce_motion() || modal.get() || mounted_it != current {
            return None;
        }
        Some(current)
    });
    let animation_active = computed(move || {
        if !tile_owner.is_live() {
            return false;
        }
        let Some(current) = animation_item.try_get().flatten() else {
            return false;
        };
        tile_owner.is_live()
            && pointer_inside.try_get() == Some(true)
            && live_item() == Some(current)
    });
    let tile_selected = computed(move || selection.get().is_some_and(|it| live_item() == Some(it)));

    view()
        .test_id("catalog-cell")
        .w_full()
        .bind_translate_x(&placement.x)
        .bind_translate_y(&placement.y)
        .on_mouse_enter({
            let cancel_hover_timer = cancel_hover_timer.clone();
            move |_: &MouseEvent| {
                if !tile_owner.is_live() {
                    return;
                }
                let Some(it) = live_item_untracked().filter(|c| c.supports_motion()) else {
                    cancel_hover_timer();
                    let _ = pointer_inside.try_set(true);
                    return;
                };
                trigger_hover(it);
            }
        })
        .on_mouse_leave(move |_: &MouseEvent| {
            if !tile_owner.is_live() {
                return;
            }
            cancel_hover_timer();
            if untracked(|| pointer_inside.try_get()) == Some(true) {
                let _ = pointer_inside.try_set(false);
            }
            // Cancel mount only if payload/motion chunks had not finished downloading yet;
            // once ready, keep the player mounted until it finishes playing to the static pose.
            if let Some(it) = untracked(|| mounted.try_get()).flatten() {
                if !it.is_preview_ready(state.store, true) {
                    let _ = mounted.try_set(None);
                }
            }
        })
        .child(
            ui::catalog_tile(
                move || live_item().map_or_else(String::new, Item::name),
                move || tile_owner.is_live() && tile_selected.try_get().unwrap_or(false),
                ui::catalog_image(state, item, source, animation_item, animation_active, hooks)
                    .into_element(),
            )
            .tooltip(ui::text_tooltip_reactive(
                move || match live_item() {
                    Some(current) => format!(
                        "{}  ·  {}",
                        current.name(),
                        model::category_label(&current.category())
                    ),
                    None => String::new(),
                },
                Placement::Bottom,
            ))
            .disabled(move || live_item().is_none())
            .on_press(move |_: &()| {
                if let Some(current) = live_item_untracked() {
                    state.select(current);
                }
            })
            .accessibility_label(move || {
                live_item().map(|current| {
                    let lib = current.library().name();
                    let name = current.name();
                    SharedString::from(i18n::tr_args(
                        "grid.icon_a11y",
                        &[("library", &lib), ("name", &name)],
                    ))
                })
            }),
        )
        .into_element()
}

fn empty_state(state: SiteState, empty_seen: Stored<bool>) -> AnyElement {
    let first = !empty_seen.with(|seen| *seen);
    empty_seen.replace(true);
    let reveal = animated_value(if first && !reduce_motion() { 0.0 } else { 1.0 });
    if first && !reduce_motion() {
        request_animation_frame(move |_| {
            reveal.timing(1.0, ui::motion::EMPTY_MS, Easing::EaseOut);
        });
    }
    let query = move || state.query.get();
    let category = move || state.category.get();
    let has_query = move || !query().trim().is_empty();
    let has_category = move || category().is_some();
    let title = move || {
        if has_query() {
            let trimmed = query();
            let needle = trimmed.trim();
            i18n::tr_args("empty.no_query_match", &[("query", &needle)])
        } else if let Some(category) = category() {
            let cat_label = model::category_label(&category);
            i18n::tr_args("empty.no_category_match", &[("category", &cat_label)])
        } else {
            i18n::tr("empty.no_icons_in_set")
        }
    };
    let best_other_set = computed(move || {
        let current = state.library.get();
        state.search_set_matches.with(|matches| {
            matches
                .iter()
                .copied()
                .find(|entry| entry.library != current)
        })
    });
    let description = move || {
        if has_query() {
            if let Some(other) = best_other_set.get() {
                let current_name = state.library.get().name();
                let other_name = other.library.name();
                if let Some(n) = other.icon_matches.filter(|&n| n > 0) {
                    let count = model::count(n);
                    return i18n::tr_args(
                        "empty.other_set_matches",
                        &[
                            ("current", &current_name),
                            ("other", &other_name),
                            ("count", &count),
                        ],
                    );
                }
                let q = query();
                let needle = q.trim();
                return i18n::tr_args(
                    "empty.other_set_open",
                    &[
                        ("query", &needle),
                        ("current", &current_name),
                        ("other", &other_name),
                    ],
                );
            }
        }
        match (has_query(), has_category()) {
            (true, true) => i18n::tr("empty.hint_query_category"),
            (true, false) => i18n::tr("empty.hint_query"),
            (false, true) => i18n::tr("empty.hint_category"),
            (false, false) => i18n::tr("empty.hint_empty"),
        }
    };
    view()
        .test_id("empty-state")
        .bind_opacity(&reveal)
        .w_full()
        .py(px(48.0))
        .px(px(24.0))
        .items_center()
        .justify_center()
        .child(
            view()
                .w_full()
                .max_w(px(520.0))
                .items_center()
                .gap(px(16.0))
                .rounded(px(16.0))
                .border_1()
                .border_color(theme::line())
                .bg(theme::sheet())
                .p(px(32.0))
                .child(
                    view()
                        .size(px(56.0))
                        .rounded(px(16.0))
                        .bg(theme::accent_soft())
                        .items_center()
                        .justify_center()
                        .child(ui::glyph(Lucide::SearchX, 24.0, theme::accent_ink)),
                )
                .child(
                    text(title)
                        .role(AccessibilityRole::Header)
                        .w_full()
                        .number_of_lines(2)
                        .text_center()
                        .font_family(theme::sans())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(18.0))
                        .line_height(px(24.0))
                        .letter_spacing(px(-0.25))
                        .text_color(theme::ink()),
                )
                .child(
                    text(description)
                        .w_full()
                        .max_w(px(380.0))
                        .text_center()
                        .font_family(theme::sans())
                        .text_size(px(13.0))
                        .line_height(px(21.0))
                        .letter_spacing(theme::type_scale::ui_tracking())
                        .text_color(theme::quiet()),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .justify_center()
                        .gap(px(8.0))
                        .child(dynamic(move || {
                            let _lang = i18n::active_locale();
                            let Some(other) = best_other_set.get() else {
                                return view().into_element();
                            };
                            let other_name = other.library.name();
                            let action_label =
                                if let Some(n) = other.icon_matches.filter(|&n| n > 0) {
                                    let count = model::count(n);
                                    i18n::tr_args(
                                        "empty.view_in_other",
                                        &[("count", &count), ("other", &other_name)],
                                    )
                                } else {
                                    i18n::tr_args("empty.open_other", &[("other", &other_name)])
                                };
                            ui::primary_action(action_label, Lucide::ArrowUpRight)
                                .on_press(move |_: &()| {
                                    state.set_library_from_search(
                                        other.library,
                                        other.icon_matches,
                                        other.name_matched,
                                    );
                                })
                                .into_element()
                        }))
                        .child(when(has_query, move || {
                            if best_other_set.get().is_some() {
                                ui::action_reactive(|| i18n::tr("empty.clear_search")).on_press(
                                    move |_: &()| state.clear_filters_with_undo(ClearScope::Search),
                                )
                            } else {
                                ui::primary_action_reactive(
                                    || i18n::tr("empty.clear_search"),
                                    Lucide::X,
                                )
                                .on_press(move |_: &()| {
                                    state.clear_filters_with_undo(ClearScope::Search)
                                })
                            }
                        }))
                        .child(when(
                            move || has_query() && has_category(),
                            move || {
                                ui::action_reactive(|| i18n::tr("empty.clear_category")).on_press(
                                    move |_: &()| {
                                        state.clear_filters_with_undo(ClearScope::Category)
                                    },
                                )
                            },
                        ))
                        .child(when(
                            move || !has_query() && has_category(),
                            move || {
                                ui::primary_action_reactive(
                                    || i18n::tr("empty.clear_category"),
                                    Lucide::ListFilter,
                                )
                                .on_press(move |_: &()| {
                                    state.clear_filters_with_undo(ClearScope::Category)
                                })
                            },
                        ))
                        .child(when(
                            move || !has_query() && !has_category(),
                            move || {
                                ui::action_reactive(|| i18n::tr("empty.clear_filters")).on_press(
                                    move |_: &()| state.clear_filters_with_undo(ClearScope::All),
                                )
                            },
                        )),
                ),
        )
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priority_orders_visible_rows_before_below_and_above_overscan() {
        let (vis_start, vis_end) = catalog_visible_index_range(240.0, 1152.0, 720.0);
        // scroll_y = 240 -> first_row = 2, cols = 9 -> vis_start = 18, vis_end = 81
        assert_eq!(vis_start, 18);
        assert_eq!(vis_end, 81);

        let mut indices = vec![0, 17, 18, 25, 80, 81, 100];
        indices.sort_by_key(|&idx| tile_priority_key(idx, vis_start, vis_end));
        assert_eq!(indices, vec![18, 25, 80, 81, 100, 17, 0]);
    }

    #[test]
    fn loaded_slots_tracks_two_variants_without_evicting_active() {
        let mut slots = LoadedSlots::new();
        let item = Item {
            library: Library::default_library(),
            index: 0,
        };
        let color_src = ImageSrc::from("data:image/svg+xml,%3Csvg%20id='c'/%3E");
        let soft_src = ImageSrc::from("data:image/svg+xml,%3Csvg%20id='s'/%3E");
        let third_src = ImageSrc::from("data:image/svg+xml,%3Csvg%20id='t'/%3E");
        let color_thumb = Thumbnail {
            source: color_src.clone(),
            fixed_paint: false,
            white_paint: false,
            supersample: true,
            ready: true,
        };
        let soft_thumb = Thumbnail {
            source: soft_src.clone(),
            fixed_paint: false,
            white_paint: false,
            supersample: true,
            ready: true,
        };

        slots.record(item, color_src.clone(), None, false);
        assert!(slots.contains(item, &color_src));
        assert!(!slots.contains(item, &soft_src));

        slots.record(item, soft_src.clone(), Some(&(item, color_thumb)), true);
        assert!(slots.contains(item, &color_src));
        assert!(slots.contains(item, &soft_src));

        // Recording a third source while Soft is active replaces Color and keeps Soft.
        slots.record(
            item,
            third_src.clone(),
            Some(&(item, soft_thumb.clone())),
            true,
        );
        assert!(!slots.contains(item, &color_src));
        assert!(slots.contains(item, &soft_src));
        assert!(slots.contains(item, &third_src));

        // Idle recycle to another item overwrites the active slot (`third_src`), keeping `soft_src`.
        let other = Item {
            library: Library::default_library(),
            index: 1,
        };
        let other_src = ImageSrc::from("data:image/svg+xml,%3Csvg%20id='o'/%3E");
        let third_thumb = Thumbnail {
            source: third_src.clone(),
            fixed_paint: false,
            white_paint: false,
            supersample: true,
            ready: true,
        };
        slots.record(other, other_src.clone(), Some(&(item, third_thumb)), false);
        assert!(slots.contains(other, &other_src));
        assert!(slots.contains(item, &soft_src));
        assert!(!slots.contains(item, &third_src));
    }
}
