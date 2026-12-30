//! Catalog data and selection bindings for the application's continuous grid.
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
use nsh_core::prelude::*;
use nsh_icons_kubai::line::LineShape;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

const STYLE_FRAME_BUDGET: Duration = Duration::from_micros(3000);
const MAX_COLD_KUBAI_LINE_PER_FRAME: usize = 4;
const MAX_COLD_KUBAI_LAYERED_PER_FRAME: usize = 10;
const MAX_WARM_STYLE_SWAPS_PER_FRAME: usize = 16;

struct StyleFramePacer {
    owner: Owner,
    tick: Signal<u64>,
    yield_first_frame: Cell<bool>,
    frame_start: Cell<Option<nsh_core::time::Instant>>,
    cold_count: Cell<usize>,
    warm_count: Cell<usize>,
    raf_armed: Cell<bool>,
}

impl StyleFramePacer {
    fn new(owner: Owner) -> Rc<Self> {
        Rc::new(Self {
            owner,
            tick: signal(0_u64),
            yield_first_frame: Cell::new(false),
            frame_start: Cell::new(None),
            cold_count: Cell::new(0),
            warm_count: Cell::new(0),
            raf_armed: Cell::new(false),
        })
    }

    fn on_style_change(&self) {
        self.yield_first_frame.set(true);
        self.frame_start.set(None);
        self.cold_count.set(0);
        self.warm_count.set(0);
    }

    fn defer_to_next_frame(self: &Rc<Self>) {
        let _ = self.tick.get();
        if !self.raf_armed.replace(true) {
            let pacer = Rc::clone(self);
            self.owner.run(|| {
                request_animation_frame(move |_| {
                    pacer.raf_armed.set(false);
                    pacer.yield_first_frame.set(false);
                    pacer.frame_start.set(None);
                    pacer.cold_count.set(0);
                    pacer.warm_count.set(0);
                    if let Some(cur) = untracked(|| pacer.tick.try_get()) {
                        let _ = pacer.tick.try_set(cur.wrapping_add(1));
                    }
                });
            });
        }
    }

    fn dom_cost(&self) -> usize {
        self.cold_count.get() * 3 + self.warm_count.get()
    }

    fn budget_exceeded(&self) -> bool {
        self.frame_start.get().is_some_and(|t| {
            nsh_core::time::now().saturating_duration_since(t) >= STYLE_FRAME_BUDGET
        })
    }

    fn claim_warm_swap(self: &Rc<Self>) -> bool {
        if self.yield_first_frame.get() {
            self.defer_to_next_frame();
            return false;
        }
        let cost = self.dom_cost();
        if cost >= MAX_WARM_STYLE_SWAPS_PER_FRAME || (cost > 0 && self.budget_exceeded()) {
            self.defer_to_next_frame();
            return false;
        }
        if self.frame_start.get().is_none() {
            self.frame_start.set(Some(nsh_core::time::now()));
        }
        self.warm_count.set(self.warm_count.get() + 1);
        true
    }

    fn claim_cold_slot(self: &Rc<Self>, is_kubai_line: bool) -> bool {
        if self.yield_first_frame.get() {
            self.defer_to_next_frame();
            return false;
        }
        let cold = self.cold_count.get();
        let max_cold = if is_kubai_line {
            MAX_COLD_KUBAI_LINE_PER_FRAME
        } else {
            MAX_COLD_KUBAI_LAYERED_PER_FRAME
        };
        if cold >= max_cold
            || (cold > 0
                && (self.dom_cost() >= MAX_WARM_STYLE_SWAPS_PER_FRAME || self.budget_exceeded()))
        {
            self.defer_to_next_frame();
            return false;
        }
        if self.frame_start.get().is_none() {
            self.frame_start.set(Some(nsh_core::time::now()));
        }
        self.cold_count.set(cold + 1);
        true
    }
}

pub fn grid(state: SiteState, thumbnails: Rc<RefCell<Thumbnails>>) -> AnyElement {
    let grid_owner = Owner::current();
    let catalog = element_ref();
    let empty_seen = stored(false);
    let fast_scrolling = signal(false);
    let last_scroll_y = stored(0.0_f32);
    let scroll_settle_seq = stored(0_u64);
    let ink = computed(move || {
        let _appearance = dark();
        let rgb = color(theme::ink()).to_rgb();
        let byte = |channel: f32| (channel.clamp(0.0, 1.0) * 255.0).round() as u8;
        [byte(rgb.r), byte(rgb.g), byte(rgb.b)]
    });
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
        next
    });

    let style_pacer = StyleFramePacer::new(grid_owner);
    let style_epoch_seen = Cell::new(false);
    let pacer_for_epoch = Rc::clone(&style_pacer);
    let style_epoch = computed(move || {
        let env = (
            dark(),
            state.variant.get(),
            state.line_variant.get(),
            state.grid_line_shape.get(),
        );
        if style_epoch_seen.replace(true) {
            pacer_for_epoch.on_style_change();
        }
        env
    });

    // Filter changes reset the list; opening/closing detail does not touch it.
    effect(move || {
        let _filters = (
            state.library.get(),
            state.category.get(),
            state.motion_filter.get(),
        );
        state.query.with(|_| {});
        last_scroll_y.replace(0.0);
        if fast_scrolling.get_untracked() {
            fast_scrolling.set(false);
        }
        catalog.scroll_to(point(px(0.0), px(0.0)), false);
    });
    effect(move || {
        if state.filtered.with(Vec::len) > 0 {
            empty_seen.replace(false);
        }
    });
    // Undo restores the filters and then the offset that belonged to them.
    // The short delay lets the virtual list rebuild before it scrolls.
    effect(move || {
        if let Some(offset) = state.pending_scroll.get() {
            set_timeout(Duration::from_millis(16), move || {
                last_scroll_y.replace(offset.y.0);
                catalog.scroll_to(offset, false);
                state.pending_scroll.set(None);
            });
        }
    });
    view()
        .test_id("grid-panel")
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .flex_col()
        .child(
            ui::catalog_flow(
                move || state.filtered.with(Vec::len),
                move |at| {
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
                    let last_ready = Rc::new(RefCell::new(None::<(Item, Thumbnail)>));
                    let source = computed(move || {
                        if !row_owner.is_live() {
                            return Thumbnail::pending();
                        }
                        let Some(current) = item.try_get().flatten() else {
                            *last_ready.borrow_mut() = None;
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
                        // Cache hits skip fast-scroll deferral and avoid subscribing to `chunk_rev`.
                        if let Some(cached) = thumbnails.borrow_mut().get_cached(
                            current,
                            ink_rgb,
                            dark_mode,
                            kubai_variant,
                            line_variant,
                            line_shape,
                        ) {
                            if (is_kubai_line || is_kubai_layered)
                                && let Some(prev_thumb) = prev_same
                                && prev_thumb.source != cached.source
                                && !style_pacer.claim_warm_swap()
                            {
                                return prev_thumb;
                            }
                            *last_ready.borrow_mut() = Some((current, cached.clone()));
                            return cached;
                        }
                        if fast_scrolling.get() {
                            return prev_same.unwrap_or_else(Thumbnail::pending);
                        }
                        // Pace cold in-place style transitions by wall-clock budget (4.5ms) and
                        // tile cap while yielding Frame 0 so tab indicator transitions stay at 60fps.
                        if (is_kubai_line || is_kubai_layered)
                            && let Some(prev_thumb) = prev_same
                            && !style_pacer.claim_cold_slot(is_kubai_line)
                        {
                            return prev_thumb;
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
                            *last_ready.borrow_mut() = Some((current, rendered.clone()));
                        }
                        rendered
                    });
                    tile(state, row_owner, item, source)
                },
            )
            .test_id("icon-grid")
            .element_ref(&catalog)
            .on_scroll(move |event: &ScrollEvent| {
                state.catalog_scroll.replace(event.offset);
                let prev_y = last_scroll_y.with(|y| {
                    let prev = *y;
                    *y = event.offset.y.0;
                    prev
                });
                let delta = (event.offset.y.0 - prev_y).abs();
                if delta > 180.0 {
                    if !fast_scrolling.get_untracked() {
                        fast_scrolling.set(true);
                    }
                }
                if fast_scrolling.get_untracked() {
                    let seq = scroll_settle_seq.with(|s| {
                        *s = s.wrapping_add(1);
                        *s
                    });
                    set_timeout(Duration::from_millis(75), move || {
                        if scroll_settle_seq.with(|s| *s) == seq {
                            fast_scrolling.set(false);
                        }
                    });
                }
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
                Some(library) => loading_state(library).into_element(),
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
        .right(px(8.0))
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

fn loading_state(library: Library) -> AnyElement {
    let columns = if crate::state::wide() { 8 } else { 3 };
    let mut rows = view().w_full().flex_col().gap(px(8.0));
    for _ in 0..4 {
        let mut row = view().w_full().flex_row().gap(px(8.0));
        for _ in 0..columns {
            row = row.child(
                view()
                    .flex_1()
                    .h(px(112.0))
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(10.0))
                    .rounded(px(10.0))
                    .child(
                        view()
                            .size(px(40.0))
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
        .bg(theme::background())
        .flex_col()
        .gap(px(20.0))
        .child(
            view()
                .w_full()
                .gap(px(4.0))
                .child(
                    text(move || i18n::tr_args("grid.loading_title", &[("name", &library.name())]))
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
        .child(rows)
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
            let modal_inspect = state.inspect.get() && !crate::state::docked_inspector();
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
        let modal_inspect = state.inspect.get() && !crate::state::docked_inspector();
        if !tile_owner.is_live() || reduce_motion() || modal_inspect || mounted_it != current {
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
    let tile_selected = computed(move || {
        state.inspect.get() && live_item().is_some_and(|current| state.current() == Some(current))
    });

    view()
        .test_id("catalog-cell")
        .w_full()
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
                        .w_full()
                        .number_of_lines(2)
                        .text_center()
                        .font_family(theme::sans())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(18.0))
                        .line_height(px(24.0))
                        .text_color(theme::ink()),
                )
                .child(
                    text(description)
                        .w_full()
                        .max_w(px(380.0))
                        .text_center()
                        .font_family(theme::sans())
                        .text_size(px(13.0))
                        .line_height(px(19.0))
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
