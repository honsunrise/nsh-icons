//! Interactive "NSH Studio" mini-GUI embedded in the Standard Icons showcase.
//! Every icon rendered inside the workbench is an `AnimatedSemanticIcon` (guaranteed
//! present in all 22 static sets and all 5 animated sets) so switching packs or tuning
//! Kubai Line's Style Engine transforms the entire live GUI in place.

use std::{cell::RefCell, rc::Rc, time::Duration};

use nsh_core::prelude::*;
use nsh_icons_semantic::{AnimatedIconSet, AnimatedSemanticIcon, IconSet as SemanticSet};

use super::components as ui;
use super::semantic::{
    SemanticFrameBudget, SemanticGlyphCache, hover_ms, press_scale, reactive_live_semantic_glyph,
};
use crate::{i18n, state::SiteState, theme};

#[derive(Clone, Copy, PartialEq, Eq)]
enum DemoTab {
    Studio,
    Files,
    Inbox,
    Store,
}

impl DemoTab {
    fn label(self) -> &'static str {
        match self {
            Self::Studio => "Studio",
            Self::Files => "Files",
            Self::Inbox => "Inbox",
            Self::Store => "Store",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Studio => 0,
            Self::Files => 1,
            Self::Inbox => 2,
            Self::Store => 3,
        }
    }
}

fn demo_motion_ms(ms: f32) -> f32 {
    if reduce_motion() { 0.0 } else { ms }
}

struct LayoutAnimGuard {
    owner: Owner,
    demo: DemoState,
}

impl LayoutAnimGuard {
    fn acquire(owner: Owner, demo: DemoState) -> Self {
        demo.layout_anim_active.with(|c| *c += 1);
        demo.layout_anim_seq.with(|s| *s = s.wrapping_add(1));
        let _ = demo.layout_animating.try_set(true);
        Self { owner, demo }
    }
}

impl Drop for LayoutAnimGuard {
    fn drop(&mut self) {
        let remaining = self.demo.layout_anim_active.with(|c| {
            *c = c.saturating_sub(1);
            *c
        });
        if remaining == 0 {
            let seq = self.demo.layout_anim_seq.with(|s| {
                *s = s.wrapping_add(1);
                *s
            });
            let owner = self.owner;
            let demo = self.demo;
            if owner.is_live() {
                owner.run(|| {
                    set_timeout(Duration::from_millis(120), move || {
                        if owner.is_live()
                            && demo.layout_anim_active.with(|c| *c) == 0
                            && demo.layout_anim_seq.with(|s| *s) == seq
                        {
                            let _ = demo.layout_animating.try_set(false);
                        }
                    });
                });
            }
        }
    }
}

/// Smoothly interpolates a Taffy layout dimension (`w` / `max_h`) using cubic ease-out
/// while keeping `layout_animating` reference-counted so concurrent or rapidly toggled
/// panels keep GPU icon layers promoted without races or leaked promotion state.
fn animate_layout_px(
    owner: Owner,
    dim: Signal<f32>,
    demo: DemoState,
    active_task: &Rc<RefCell<Option<Spawned<()>>>>,
    target: f32,
    duration_ms: f32,
) {
    if let Some(prev) = active_task.borrow_mut().take() {
        prev.cancel();
    }
    if reduce_motion() || duration_ms <= 0.0 {
        let _ = dim.try_set(target);
        return;
    }
    let from = untracked(|| dim.try_get()).unwrap_or(target);
    if (target - from).abs() < 0.5 {
        let _ = dim.try_set(target);
        return;
    }
    let guard = LayoutAnimGuard::acquire(owner, demo);
    let span_secs = (duration_ms / 1000.0).max(0.05);
    let handle = owner.run(|| {
        spawn(async move {
            let _guard = guard;
            // Yield one frame so scoped GPU icon layer promotion takes effect before resizing.
            let start = next_frame().await;
            if !owner.is_live() {
                return;
            }
            loop {
                let now = next_frame().await;
                if !owner.is_live() {
                    break;
                }
                let elapsed = now.saturating_duration_since(start).as_secs_f32();
                let t = (elapsed / span_secs).min(1.0);
                let eased = 1.0 - (1.0 - t).powi(3);
                let next = from + (target - from) * eased;
                if !dim.try_set(next) || t >= 1.0 {
                    let _ = dim.try_set(target);
                    break;
                }
            }
        })
    });
    *active_task.borrow_mut() = Some(handle);
}

const TRACKS: &[(AnimatedSemanticIcon, &str, &str)] = &[
    (AnimatedSemanticIcon::Music, "Synth Pulse", "02:48"),
    (AnimatedSemanticIcon::Radio, "Studio FM", "LIVE"),
    (AnimatedSemanticIcon::Film, "Motion Reel", "01:15"),
    (AnimatedSemanticIcon::Video, "Live Cut", "04:02"),
    (AnimatedSemanticIcon::Tv, "Stage Feed", "HD"),
];

const DEVICES: &[(AnimatedSemanticIcon, &str)] = &[
    (AnimatedSemanticIcon::Monitor, "Desktop"),
    (AnimatedSemanticIcon::Tablet, "Tablet"),
    (AnimatedSemanticIcon::Smartphone, "Mobile"),
];

const SHIP_STEPS: &[&str] = &["Packed", "In transit", "Delivered"];

#[derive(Clone, Copy)]
struct DemoState {
    tab: Signal<DemoTab>,
    sidebar_open: Signal<bool>,
    layout_animating: Signal<bool>,
    layout_anim_active: Stored<usize>,
    layout_anim_seq: Stored<u64>,
    tools_open: Signal<bool>,
    bell_mode: Signal<u8>,
    locked: Signal<bool>,
    private_mode: Signal<bool>,
    focus_tint: Signal<bool>,
    bookmarked: Signal<bool>,
    filter_mode: Signal<u8>,
    undo_step: Signal<u16>,
    sync_count: Signal<u16>,
    deploy_patch: Signal<u16>,
    bugs_left: Signal<u8>,
    turbo: Signal<bool>,
    zoom_pct: Signal<u16>,
    trophies: Signal<u16>,
    task_done_mask: Signal<u8>,
    star_mask: Signal<u8>,
    heart_mask: Signal<u8>,
    flag_mask: Signal<u8>,
    folder_open: Signal<bool>,
    extra_files: Signal<u8>,
    sort_desc: Signal<bool>,
    unread_mask: Signal<u8>,
    sent_count: Signal<u16>,
    cart_qty: Signal<[u8; 3]>,
    ship_step: Signal<u8>,
    playing: Signal<bool>,
    track_idx: Signal<usize>,
    muted: Signal<bool>,
    mic_on: Signal<bool>,
    device_idx: Signal<usize>,
    status: Signal<String>,
}

impl DemoState {
    fn new() -> Self {
        Self {
            tab: signal(DemoTab::Studio),
            sidebar_open: signal(true),
            layout_animating: signal(false),
            layout_anim_active: stored(0usize),
            layout_anim_seq: stored(0u64),
            tools_open: signal(false),
            bell_mode: signal(0),
            locked: signal(false),
            private_mode: signal(false),
            focus_tint: signal(false),
            bookmarked: signal(false),
            filter_mode: signal(0),
            undo_step: signal(4),
            sync_count: signal(1),
            deploy_patch: signal(1),
            bugs_left: signal(3),
            turbo: signal(false),
            zoom_pct: signal(100),
            trophies: signal(12),
            task_done_mask: signal(0b001),
            star_mask: signal(0b0001_0010),
            heart_mask: signal(0b0000_0101),
            flag_mask: signal(0b0000_0100),
            folder_open: signal(true),
            extra_files: signal(0),
            sort_desc: signal(false),
            unread_mask: signal(0b111),
            sent_count: signal(0),
            cart_qty: signal([1, 1, 0]),
            ship_step: signal(1),
            playing: signal(false),
            track_idx: signal(0),
            muted: signal(false),
            mic_on: signal(false),
            device_idx: signal(0),
            status: signal("Ready · click any icon to interact & compare".to_owned()),
        }
    }

    fn reset(self) {
        self.tab.set(DemoTab::Studio);
        self.sidebar_open.set(true);
        self.tools_open.set(false);
        self.bell_mode.set(0);
        self.locked.set(false);
        self.private_mode.set(false);
        self.focus_tint.set(false);
        self.bookmarked.set(false);
        self.filter_mode.set(0);
        self.undo_step.set(4);
        self.sync_count.set(1);
        self.deploy_patch.set(1);
        self.bugs_left.set(3);
        self.turbo.set(false);
        self.zoom_pct.set(100);
        self.trophies.set(12);
        self.task_done_mask.set(0b001);
        self.star_mask.set(0b0001_0010);
        self.heart_mask.set(0b0000_0101);
        self.flag_mask.set(0b0000_0100);
        self.folder_open.set(true);
        self.extra_files.set(0);
        self.sort_desc.set(false);
        self.unread_mask.set(0b111);
        self.sent_count.set(0);
        self.cart_qty.set([1, 1, 0]);
        self.ship_step.set(1);
        self.playing.set(false);
        self.track_idx.set(0);
        self.muted.set(false);
        self.mic_on.set(false);
        self.device_idx.set(0);
        self.status.set("Workspace reset".to_owned());
    }

    fn set_status(self, msg: impl Into<String>) {
        self.status.set(msg.into());
    }
}

#[derive(Clone)]
struct DemoCtx {
    site: SiteState,
    demo: DemoState,
    cache: Rc<RefCell<SemanticGlyphCache>>,
    budget: SemanticFrameBudget,
}

impl DemoCtx {
    fn select(&self, icon: AnimatedSemanticIcon) {
        if self.site.semantic_animated_mode.get_untracked() {
            self.site.select_animated_semantic_icon(icon);
        } else {
            self.site.select_semantic_icon(icon.as_semantic());
        }
    }

    fn mapped_name(&self, icon: AnimatedSemanticIcon) -> &'static str {
        if self.site.semantic_animated_mode.get() {
            icon.name_in(self.site.semantic_animated_set.get())
        } else {
            icon.as_semantic().name_in(self.site.semantic_set.get())
        }
    }

    fn glyph(
        &self,
        icon: AnimatedSemanticIcon,
        size: f32,
        hovered: Signal<bool>,
        loop_all: bool,
    ) -> AnyElement {
        self.dynamic_glyph(move || icon, size, hovered, loop_all)
    }

    fn dynamic_glyph(
        &self,
        icon_fn: impl Fn() -> AnimatedSemanticIcon + Copy + 'static,
        size: f32,
        hovered: Signal<bool>,
        loop_all: bool,
    ) -> AnyElement {
        reactive_live_semantic_glyph(
            self.site,
            Rc::clone(&self.cache),
            icon_fn,
            size,
            hovered,
            loop_all,
            self.budget.clone(),
        )
    }

    fn icon_btn(
        &self,
        icon: AnimatedSemanticIcon,
        size: f32,
        btn_size: f32,
        loop_all: bool,
        tid: Option<&'static str>,
        active: impl Fn() -> bool + Copy + 'static,
        on_action: impl Fn(DemoState) + 'static,
    ) -> AnyElement {
        let hovered = signal(false);
        let sem = icon.as_semantic();
        let ctx = self.clone();
        let ctx_tip = self.clone();
        let ctx_a11y = self.clone();
        let mut btn = nsh_base::button()
            .size(px(btn_size))
            .rounded(px(ui::RADIUS_MD))
            .border_1()
            .style_with(move |s| {
                if ctx.site.semantic_selected.get() == sem {
                    s.border_color(theme::ink()).bg(theme::inset())
                } else if active() {
                    s.border_color(theme::line_strong())
                        .bg(theme::accent_soft())
                } else {
                    s.border_color(theme::line()).bg(theme::sheet())
                }
            })
            .transition()
            .duration(hover_ms())
            .ease_out()
            .hover(|s| {
                s.border_color(theme::line_strong())
                    .bg(theme::inset())
                    .translate_y(px(-1.0))
            })
            .active(|s| s.scale(press_scale()))
            .items_center()
            .justify_center()
            .tooltip(ui::text_tooltip_reactive(
                move || format!("{} -> {}", sem.key(), ctx_tip.mapped_name(icon)),
                Placement::Bottom,
            ))
            .accessibility_label(move || {
                SharedString::from(format!("{} ({})", sem.key(), ctx_a11y.mapped_name(icon)))
            })
            .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
            .on_mouse_leave(move |_: &MouseEvent| hovered.set(false))
            .on_press({
                let ctx = self.clone();
                move |_: &()| {
                    ctx.select(icon);
                    on_action(ctx.demo);
                }
            })
            .child(self.glyph(icon, size, hovered, loop_all));
        if let Some(id) = tid {
            btn = btn.test_id(id);
        }
        btn.into_element()
    }

    fn swap_icon_btn(
        &self,
        icon_fn: impl Fn() -> AnimatedSemanticIcon + Copy + 'static,
        size: f32,
        btn_size: f32,
        loop_all: bool,
        tid: Option<&'static str>,
        active: impl Fn() -> bool + Copy + 'static,
        on_action: impl Fn(DemoState) -> AnimatedSemanticIcon + 'static,
    ) -> AnyElement {
        let hovered = signal(false);
        let ctx_style = self.clone();
        let ctx_tip = self.clone();
        let ctx_a11y = self.clone();
        let mut btn = nsh_base::button()
            .size(px(btn_size))
            .rounded(px(ui::RADIUS_MD))
            .border_1()
            .style_with(move |s| {
                let cur = icon_fn().as_semantic();
                if ctx_style.site.semantic_selected.get() == cur {
                    s.border_color(theme::ink()).bg(theme::inset())
                } else if active() {
                    s.border_color(theme::line_strong())
                        .bg(theme::accent_soft())
                } else {
                    s.border_color(theme::line()).bg(theme::sheet())
                }
            })
            .transition()
            .duration(hover_ms())
            .ease_out()
            .hover(|s| {
                s.border_color(theme::line_strong())
                    .bg(theme::inset())
                    .translate_y(px(-1.0))
            })
            .active(|s| s.scale(press_scale()))
            .items_center()
            .justify_center()
            .tooltip(ui::text_tooltip_reactive(
                move || {
                    let cur = icon_fn();
                    format!("{} -> {}", cur.key(), ctx_tip.mapped_name(cur))
                },
                Placement::Bottom,
            ))
            .accessibility_label(move || {
                let cur = icon_fn();
                SharedString::from(format!("{} ({})", cur.key(), ctx_a11y.mapped_name(cur)))
            })
            .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
            .on_mouse_leave(move |_: &MouseEvent| hovered.set(false))
            .on_press({
                let ctx = self.clone();
                move |_: &()| {
                    let next = on_action(ctx.demo);
                    ctx.select(next);
                }
            })
            .child(self.dynamic_glyph(icon_fn, size, hovered, loop_all));
        if let Some(id) = tid {
            btn = btn.test_id(id);
        }
        btn.into_element()
    }
}

pub(super) fn live_demo_card(
    state: SiteState,
    cache: Rc<RefCell<SemanticGlyphCache>>,
    budget: SemanticFrameBudget,
    measured_width: Signal<f32>,
) -> AnyElement {
    let demo = DemoState::new();
    let compact_window = computed(move || measured_width.get() < 740.0);

    view()
        .test_id("semantic-live-demo")
        .w_full()
        .rounded(px(14.0))
        .border_1()
        .border_color(theme::line())
        .bg(theme::sheet())
        .p(px(16.0))
        .flex_col()
        .gap(px(12.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            text(move || i18n::tr("semantic.demo_title"))
                                .role(AccessibilityRole::Header)
                                .font_family(theme::sans())
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(14.0))
                                .line_height(px(20.0))
                                .letter_spacing(theme::type_scale::heading_tracking())
                                .text_color(theme::ink()),
                        )
                        .child(
                            text(move || {
                                if state.semantic_animated_mode.get() {
                                    state.semantic_animated_set.get().name().to_owned()
                                } else {
                                    state.semantic_set.get().name().to_owned()
                                }
                            })
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded(px(999.0))
                            .bg(theme::inset())
                            .font_family(theme::mono())
                            .text_size(px(11.0))
                            .line_height(px(15.0))
                            .text_color(theme::secondary_ink()),
                        ),
                )
                .child(
                    text(move || {
                        if state.semantic_animated_mode.get() {
                            i18n::tr("semantic.animated_demo_hint")
                        } else {
                            let sets = crate::model::count(SemanticSet::COUNT);
                            i18n::tr_args("semantic.demo_hint", &[("sets", &sets)])
                        }
                    })
                    .font_family(theme::sans())
                    .text_size(px(11.0))
                    .line_height(px(16.0))
                    .text_color(theme::quiet()),
                ),
        )
        .child(dynamic(move || {
            let compact = compact_window.get();
            let ctx = DemoCtx {
                site: state,
                demo,
                cache: Rc::clone(&cache),
                budget: budget.clone(),
            };

            let win_owner = Owner::current();
            let dock_mounted = signal(false);
            win_owner.run(|| {
                request_animation_frame(move |_| {
                    if !win_owner.is_live() {
                        return;
                    }
                    win_owner.run(|| {
                        request_animation_frame(move |_| {
                            if win_owner.is_live() {
                                let _ = dock_mounted.try_set(true);
                            }
                        });
                    });
                });
            });
            let ctx_dock = ctx.clone();
            view()
                .test_id("demo-studio-window")
                .relative()
                .w_full()
                .rounded(px(12.0))
                .border_1()
                .border_color(theme::line_strong())
                .bg(theme::background())
                .overflow_hidden()
                .child(when(
                    move || win_owner.is_live() && demo.layout_animating.try_get() == Some(true),
                    || {
                        view()
                            .test_id("demo-animating")
                            .size(px(0.0))
                            .absolute()
                            .pointer_events(PointerEvents::None)
                            .accessible(false)
                    },
                ))
                .flex_col()
                .child(titlebar_and_toolbar(&ctx))
                .child(quick_tools_drawer(&ctx))
                .child(main_body(&ctx, compact))
                .child(when(
                    move || dock_mounted.get(),
                    move || media_and_status_dock(&ctx_dock, compact),
                ))
                .into_element()
        }))
        .into_element()
}

fn titlebar_and_toolbar(ctx: &DemoCtx) -> AnyElement {
    let demo = ctx.demo;
    let brand_hover = signal(false);
    let layers_hover = signal(false);
    let crumb_hover = signal(false);

    let traffic_dot = |bg_color: Rgba, tip: &'static str, on_click: Box<dyn Fn()>| {
        nsh_base::button()
            .size(px(10.0))
            .rounded(px(999.0))
            .bg(bg_color)
            .transition()
            .duration(hover_ms())
            .ease_out()
            .hover(|s| s.opacity(0.75))
            .active(|s| s.scale(0.9))
            .tooltip(ui::text_tooltip(tip, Placement::Bottom))
            .on_press(move |_: &()| on_click())
    };

    let left_chrome = view()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .pr(px(4.0))
                .child(traffic_dot(
                    rgb(0xef4444),
                    "Reset workspace",
                    Box::new(move || demo.reset()),
                ))
                .child(traffic_dot(
                    rgb(0xf59e0b),
                    "Toggle sidebar",
                    Box::new(move || {
                        let next = !demo.sidebar_open.get_untracked();
                        demo.sidebar_open.set(next);
                        demo.set_status(if next {
                            "Sidebar shown"
                        } else {
                            "Sidebar hidden"
                        });
                    }),
                ))
                .child(traffic_dot(
                    rgb(0x22c55e),
                    "Toggle quick tools",
                    Box::new(move || {
                        let next = !demo.tools_open.get_untracked();
                        demo.tools_open.set(next);
                        demo.set_status(if next {
                            "Tool palette expanded"
                        } else {
                            "Tool palette collapsed"
                        });
                    }),
                )),
        )
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::Sidebar,
            15.0,
            26.0,
            false,
            Some("demo-toggle-sidebar"),
            move || demo.sidebar_open.get(),
            |d| {
                let next = !d.sidebar_open.get_untracked();
                d.sidebar_open.set(next);
                d.set_status(if next {
                    "Sidebar shown"
                } else {
                    "Sidebar hidden"
                });
            },
        ))
        .child(
            nsh_base::button()
                .h(px(26.0))
                .px(px(8.0))
                .rounded(px(ui::RADIUS_MD))
                .bg(theme::raised())
                .transition()
                .duration(hover_ms())
                .ease_out()
                .hover(|s| s.bg(theme::inset()))
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .on_mouse_enter(move |_: &MouseEvent| brand_hover.set(true))
                .on_mouse_leave(move |_: &MouseEvent| brand_hover.set(false))
                .on_press({
                    let ctx = ctx.clone();
                    move |_: &()| {
                        ctx.select(AnimatedSemanticIcon::Sparkles);
                        demo.set_status("NSH Studio · live semantic preview");
                    }
                })
                .child(ctx.glyph(AnimatedSemanticIcon::Sparkles, 14.0, brand_hover, true))
                .child(
                    text("NSH Studio")
                        .font_family(theme::sans())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .text_color(theme::ink()),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(
                    nsh_base::button()
                        .h(px(24.0))
                        .px(px(6.0))
                        .rounded(px(ui::RADIUS_SM))
                        .hover(|s| s.bg(theme::inset()))
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .on_mouse_enter(move |_: &MouseEvent| layers_hover.set(true))
                        .on_mouse_leave(move |_: &MouseEvent| layers_hover.set(false))
                        .on_press({
                            let ctx = ctx.clone();
                            move |_: &()| {
                                ctx.select(AnimatedSemanticIcon::Layers);
                                demo.set_status("Layer stack active");
                            }
                        })
                        .child(ctx.glyph(AnimatedSemanticIcon::Layers, 13.0, layers_hover, false))
                        .child(
                            text("main")
                                .font_family(theme::mono())
                                .text_size(px(10.5))
                                .line_height(px(14.0))
                                .text_color(theme::quiet()),
                        ),
                )
                .child(
                    nsh_base::button()
                        .size(px(20.0))
                        .rounded(px(4.0))
                        .items_center()
                        .justify_center()
                        .on_mouse_enter(move |_: &MouseEvent| crumb_hover.set(true))
                        .on_mouse_leave(move |_: &MouseEvent| crumb_hover.set(false))
                        .on_press({
                            let ctx = ctx.clone();
                            move |_: &()| {
                                ctx.select(AnimatedSemanticIcon::CornerDownRight);
                                demo.set_status("Navigated workspace path");
                            }
                        })
                        .child(ctx.glyph(
                            AnimatedSemanticIcon::CornerDownRight,
                            12.0,
                            crumb_hover,
                            false,
                        )),
                )
                .child(
                    text(move || demo.tab.get().label())
                        .font_family(theme::mono())
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(11.0))
                        .line_height(px(15.0))
                        .text_color(theme::ink()),
                ),
        );

    let center_actions = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(4.0))
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::Search,
            15.0,
            28.0,
            true,
            None,
            move || demo.filter_mode.get() == 1,
            |d| {
                let next = (d.filter_mode.get_untracked() + 1) % 3;
                d.filter_mode.set(next);
                let label = match next {
                    1 => "Quick filter: Pinned",
                    2 => "Quick filter: Alerts",
                    _ => "Quick filter: All items",
                };
                d.set_status(label);
            },
        ))
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::Undo,
            15.0,
            28.0,
            false,
            None,
            || false,
            |d| {
                let cur = d.undo_step.get_untracked().saturating_sub(1);
                d.undo_step.set(cur);
                d.set_status(format!("Undo · history step #{cur}"));
            },
        ))
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::Redo,
            15.0,
            28.0,
            false,
            None,
            || false,
            |d| {
                let cur = d.undo_step.get_untracked().saturating_add(1);
                d.undo_step.set(cur);
                d.set_status(format!("Redo · history step #{cur}"));
            },
        ))
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::Copy,
            15.0,
            28.0,
            false,
            None,
            || false,
            |d| d.set_status("Copied selection to clipboard"),
        ))
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::Clipboard,
            15.0,
            28.0,
            false,
            None,
            || false,
            |d| d.set_status("Pasted from clipboard"),
        ))
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::Scissors,
            15.0,
            28.0,
            false,
            None,
            || false,
            |d| d.set_status("Cut active snippet"),
        ))
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::Filter,
            15.0,
            28.0,
            false,
            None,
            move || demo.filter_mode.get() > 0,
            |d| {
                let next = if d.filter_mode.get_untracked() == 0 {
                    1
                } else {
                    0
                };
                d.filter_mode.set(next);
                d.set_status(if next > 0 {
                    "Filter active"
                } else {
                    "Filter cleared"
                });
            },
        ))
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::Sliders,
            15.0,
            28.0,
            false,
            None,
            move || demo.tools_open.get(),
            |d| {
                let next = !d.tools_open.get_untracked();
                d.tools_open.set(next);
                d.set_status(if next {
                    "Tool controls opened"
                } else {
                    "Tool controls closed"
                });
            },
        ))
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::Refresh,
            15.0,
            28.0,
            true,
            None,
            || false,
            |d| {
                let n = d.sync_count.get_untracked().saturating_add(1);
                d.sync_count.set(n);
                d.set_status(format!("Synced workspace #{n}"));
            },
        ))
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::Send,
            15.0,
            28.0,
            true,
            Some("demo-deploy-btn"),
            || false,
            |d| {
                if d.locked.get_untracked() {
                    d.set_status("Workspace is locked · unlock to deploy");
                    return;
                }
                let next = d.deploy_patch.get_untracked().saturating_add(1);
                d.deploy_patch.set(next);
                d.set_status(format!("Deployed release v2.4.{next}"));
            },
        ));

    let right_toggles = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(4.0))
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::Bookmark,
            15.0,
            28.0,
            false,
            None,
            move || demo.bookmarked.get(),
            |d| {
                let next = !d.bookmarked.get_untracked();
                d.bookmarked.set(next);
                d.set_status(if next {
                    "Bookmarked workspace"
                } else {
                    "Bookmark removed"
                });
            },
        ))
        .child(ctx.swap_icon_btn(
            move || match demo.bell_mode.get() {
                1 => AnimatedSemanticIcon::BellRing,
                2 => AnimatedSemanticIcon::BellOff,
                _ => AnimatedSemanticIcon::Bell,
            },
            15.0,
            28.0,
            true,
            Some("demo-toggle-bell"),
            move || demo.bell_mode.get() == 1,
            |d| {
                let next = (d.bell_mode.get_untracked() + 1) % 3;
                d.bell_mode.set(next);
                match next {
                    1 => {
                        d.set_status("Alerts: Priority ring");
                        AnimatedSemanticIcon::BellRing
                    }
                    2 => {
                        d.set_status("Alerts: Silenced");
                        AnimatedSemanticIcon::BellOff
                    }
                    _ => {
                        d.set_status("Alerts: Normal");
                        AnimatedSemanticIcon::Bell
                    }
                }
            },
        ))
        .child(ctx.swap_icon_btn(
            move || {
                if demo.locked.get() {
                    AnimatedSemanticIcon::Lock
                } else {
                    AnimatedSemanticIcon::Unlock
                }
            },
            15.0,
            28.0,
            true,
            Some("demo-toggle-lock"),
            move || demo.locked.get(),
            |d| {
                let next = !d.locked.get_untracked();
                d.locked.set(next);
                if next {
                    d.set_status("Workspace locked (read-only)");
                    AnimatedSemanticIcon::Lock
                } else {
                    d.set_status("Workspace unlocked");
                    AnimatedSemanticIcon::Unlock
                }
            },
        ))
        .child(ctx.swap_icon_btn(
            move || {
                if demo.private_mode.get() {
                    AnimatedSemanticIcon::EyeOff
                } else {
                    AnimatedSemanticIcon::Eye
                }
            },
            15.0,
            28.0,
            false,
            Some("demo-toggle-privacy"),
            move || demo.private_mode.get(),
            |d| {
                let next = !d.private_mode.get_untracked();
                d.private_mode.set(next);
                if next {
                    d.set_status("Privacy mask ON · numbers hidden");
                    AnimatedSemanticIcon::EyeOff
                } else {
                    d.set_status("Privacy mask OFF");
                    AnimatedSemanticIcon::Eye
                }
            },
        ))
        .child(ctx.swap_icon_btn(
            move || {
                if demo.focus_tint.get() {
                    AnimatedSemanticIcon::Moon
                } else {
                    AnimatedSemanticIcon::Sun
                }
            },
            15.0,
            28.0,
            false,
            Some("demo-toggle-focus"),
            move || demo.focus_tint.get(),
            |d| {
                let next = !d.focus_tint.get_untracked();
                d.focus_tint.set(next);
                if next {
                    d.set_status("Focus surface: Tinted");
                    AnimatedSemanticIcon::Moon
                } else {
                    d.set_status("Focus surface: Clean");
                    AnimatedSemanticIcon::Sun
                }
            },
        ))
        .child(ctx.swap_icon_btn(
            move || {
                if demo.tools_open.get() {
                    AnimatedSemanticIcon::Minimize
                } else {
                    AnimatedSemanticIcon::Maximize
                }
            },
            15.0,
            28.0,
            false,
            Some("demo-toggle-expand"),
            move || demo.tools_open.get(),
            |d| {
                let next = !d.tools_open.get_untracked();
                d.tools_open.set(next);
                if next {
                    d.set_status("Expanded quick tool palette");
                    AnimatedSemanticIcon::Minimize
                } else {
                    d.set_status("Collapsed quick tool palette");
                    AnimatedSemanticIcon::Maximize
                }
            },
        ));

    view()
        .w_full()
        .px(px(12.0))
        .py(px(8.0))
        .bg(theme::sidebar())
        .border_b_1()
        .border_color(theme::line())
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(left_chrome)
        .child(center_actions)
        .child(right_toggles)
        .into_element()
}

fn quick_tools_drawer(ctx: &DemoCtx) -> AnyElement {
    let demo = ctx.demo;
    let drawer_owner = Owner::current();
    let initial_open = demo.tools_open.get_untracked();
    let tools_mounted = signal(initial_open);
    let drawer_max_h = signal(if initial_open { 84.0_f32 } else { 0.0_f32 });
    let drawer_task: Rc<RefCell<Option<Spawned<()>>>> = Rc::new(RefCell::new(None));
    let reveal = animated_value(if initial_open { 1.0 } else { 0.0 });
    let shift = animated_value(if initial_open { 0.0 } else { -6.0 });
    let seen = stored(false);
    {
        let drawer_task = Rc::clone(&drawer_task);
        effect(move || {
            let open = demo.tools_open.get();
            if open && !tools_mounted.get_untracked() {
                tools_mounted.set(true);
            }
            let changed = seen.with(|s| {
                let prev = *s;
                *s = true;
                prev
            });
            if !changed {
                return;
            }
            let target_h = if open { 84.0 } else { 0.0 };
            animate_layout_px(
                drawer_owner,
                drawer_max_h,
                demo,
                &drawer_task,
                target_h,
                200.0,
            );
            let target_op = if open { 1.0 } else { 0.0 };
            let target_y = if open { 0.0 } else { -6.0 };
            if reduce_motion() {
                reveal.set(target_op);
                shift.set(target_y);
            } else {
                request_animation_frame(move |_| {
                    reveal.timing(target_op, 180.0, Easing::EaseOut);
                    shift.timing(target_y, 200.0, Easing::EaseOut);
                });
            }
        });
    }

    let ctx_strip = ctx.clone();
    view()
        .w_full()
        .overflow_hidden()
        .style_with(move |s| s.max_h(px(drawer_max_h.get())))
        .child(when(
            move || tools_mounted.get(),
            move || {
                let tools: &[(AnimatedSemanticIcon, &str)] = &[
                    (AnimatedSemanticIcon::Cloud, "Fetched pack"),
                    (AnimatedSemanticIcon::EyeDropper, "Sampled #171717"),
                    (AnimatedSemanticIcon::Printer, "Queued print job"),
                    (AnimatedSemanticIcon::Link, "Copied deep link"),
                    (AnimatedSemanticIcon::ExternalLink, "Opened preview tab"),
                    (AnimatedSemanticIcon::ArrowLeftRight, "Swapped split view"),
                    (AnimatedSemanticIcon::ArrowUpDown, "Toggled sort order"),
                    (AnimatedSemanticIcon::Window, "Snapped window grid"),
                    (AnimatedSemanticIcon::Wrench, "Diagnostics ready"),
                    (AnimatedSemanticIcon::Power, "Sleep mode standby"),
                ];

                let mut strip = view()
                    .test_id("demo-quick-tools")
                    .w_full()
                    .px(px(12.0))
                    .py(px(7.0))
                    .bg(theme::raised())
                    .border_b_1()
                    .border_color(theme::line())
                    .bind_opacity(&reveal)
                    .bind_translate_y(&shift)
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        text("Tools")
                            .font_family(theme::mono())
                            .text_size(px(10.5))
                            .line_height(px(14.0))
                            .text_color(theme::quiet()),
                    )
                    .child(ctx_strip.icon_btn(
                        AnimatedSemanticIcon::ZoomOut,
                        14.0,
                        26.0,
                        false,
                        None,
                        || false,
                        |d| {
                            let next = d.zoom_pct.get_untracked().saturating_sub(25).max(50);
                            d.zoom_pct.set(next);
                            d.set_status(format!("Canvas zoom {next}%"));
                        },
                    ))
                    .child(
                        text(move || format!("{}%", demo.zoom_pct.get()))
                            .font_family(theme::mono())
                            .tabular_nums()
                            .text_size(px(10.5))
                            .line_height(px(14.0))
                            .text_color(theme::ink()),
                    )
                    .child(ctx_strip.icon_btn(
                        AnimatedSemanticIcon::ZoomIn,
                        14.0,
                        26.0,
                        false,
                        None,
                        || false,
                        |d| {
                            let next = (d.zoom_pct.get_untracked() + 25).min(200);
                            d.zoom_pct.set(next);
                            d.set_status(format!("Canvas zoom {next}%"));
                        },
                    ));

                for &(icon, msg) in tools {
                    strip = strip.child(ctx_strip.icon_btn(
                        icon,
                        14.0,
                        26.0,
                        false,
                        None,
                        || false,
                        move |d| {
                            d.set_status(msg);
                        },
                    ));
                }
                strip
            },
        ))
        .into_element()
}

fn main_body(ctx: &DemoCtx, compact: bool) -> AnyElement {
    const RAIL_WIDTH: f32 = 164.0;
    let demo = ctx.demo;
    let body_owner = Owner::current();
    let initial_open = demo.sidebar_open.get_untracked();
    let open_extent = if compact { 150.0_f32 } else { RAIL_WIDTH };
    let rail_extent = signal(if initial_open { open_extent } else { 0.0_f32 });
    let rail_task: Rc<RefCell<Option<Spawned<()>>>> = Rc::new(RefCell::new(None));
    let rail_opacity = animated_value(if initial_open { 1.0 } else { 0.0 });
    let rail_shift = animated_value(if initial_open { 0.0 } else { -12.0 });
    let rail_seen = stored(false);
    {
        let rail_task = Rc::clone(&rail_task);
        effect(move || {
            let open = demo.sidebar_open.get();
            let changed = rail_seen.with(|s| {
                let prev = *s;
                *s = true;
                prev
            });
            if !changed {
                return;
            }
            let target_extent = if open { open_extent } else { 0.0 };
            animate_layout_px(
                body_owner,
                rail_extent,
                demo,
                &rail_task,
                target_extent,
                220.0,
            );
            let target_op = if open { 1.0 } else { 0.0 };
            let target_shift = if open { 0.0 } else { -12.0 };
            if reduce_motion() {
                rail_opacity.set(target_op);
                rail_shift.set(0.0);
            } else {
                request_animation_frame(move |_| {
                    rail_opacity.timing(target_op, 190.0, Easing::EaseOut);
                    rail_shift.timing(target_shift, 220.0, Easing::EaseOut);
                });
            }
        });
    }

    let rail = if compact {
        view()
            .test_id("demo-sidebar-shell")
            .w_full()
            .overflow_hidden()
            .style_with(move |s| s.max_h(px(rail_extent.get())))
            .child(
                view()
                    .w_full()
                    .bind_opacity(&rail_opacity)
                    .bind_translate_y(&rail_shift)
                    .child(navigation_rail(ctx, true)),
            )
    } else {
        view()
            .test_id("demo-sidebar-shell")
            .flex_shrink_0()
            .overflow_hidden()
            .style_with(move |s| s.w(px(rail_extent.get())))
            .child(
                view()
                    .w(px(RAIL_WIDTH))
                    .h_full()
                    .bind_opacity(&rail_opacity)
                    .bind_translate_x(&rail_shift)
                    .child(navigation_rail(ctx, false)),
            )
    };

    let pane_mounted = signal(false);
    body_owner.run(|| {
        request_animation_frame(move |_| {
            if body_owner.is_live() {
                let _ = pane_mounted.try_set(true);
            }
        });
    });

    let pane = {
        let ctx = ctx.clone();
        view()
            .test_id("demo-pane-shell")
            .flex_1()
            .min_w(px(0.0))
            .min_h(px(280.0))
            .p(px(14.0))
            .style_with(move |s| {
                if demo.focus_tint.get() {
                    s.bg(theme::sidebar())
                } else {
                    s.bg(theme::background())
                }
            })
            .child(dynamic(move || {
                if !pane_mounted.get() {
                    return view().w_full().min_h(px(252.0)).into_element();
                }
                let reveal = animated_value(if reduce_motion() { 1.0 } else { 0.72 });
                let shift = animated_value(if reduce_motion() { 0.0 } else { 3.0 });
                if !reduce_motion() {
                    request_animation_frame(move |_| {
                        reveal.timing(1.0, 120.0, Easing::EaseOut);
                        shift.timing(0.0, 120.0, Easing::EaseOut);
                    });
                }
                let content = match demo.tab.get() {
                    DemoTab::Studio => studio_pane(&ctx, compact),
                    DemoTab::Files => files_pane(&ctx),
                    DemoTab::Inbox => inbox_pane(&ctx),
                    DemoTab::Store => store_pane(&ctx),
                };
                view()
                    .w_full()
                    .bind_opacity(&reveal)
                    .bind_translate_y(&shift)
                    .child(content)
                    .into_element()
            }))
    };

    if compact {
        view()
            .w_full()
            .flex_col()
            .child(rail)
            .child(pane)
            .into_element()
    } else {
        view()
            .w_full()
            .flex_row()
            .items_stretch()
            .child(rail)
            .child(pane)
            .into_element()
    }
}

fn navigation_rail(ctx: &DemoCtx, compact: bool) -> AnyElement {
    let demo = ctx.demo;
    const TAB_ROW_STRIDE: f32 = 33.0;
    let pill_y = animated_value(demo.tab.get_untracked().index() as f32 * TAB_ROW_STRIDE);
    if !compact {
        let pill_seen = stored(false);
        effect(move || {
            let target_y = demo.tab.get().index() as f32 * TAB_ROW_STRIDE;
            let changed = pill_seen.with(|s| {
                let prev = *s;
                *s = true;
                prev
            });
            if !changed {
                return;
            }
            if reduce_motion() {
                pill_y.set(target_y);
            } else {
                pill_y.timing(target_y, 180.0, Easing::EaseOut);
            }
        });
    }

    let tab_btn = |tab: DemoTab,
                   tid: &'static str,
                   icon_fn: fn(DemoState) -> AnimatedSemanticIcon,
                   badge_fn: fn(DemoState) -> Option<String>| {
        let hovered = signal(false);
        let ctx = ctx.clone();
        nsh_base::button()
            .test_id(tid)
            .h(px(30.0))
            .px(px(9.0))
            .rounded(px(ui::RADIUS_MD))
            .border_1()
            .style_with(move |s| {
                if compact && demo.tab.get() == tab {
                    s.border_color(theme::line_strong())
                        .bg(theme::accent_soft())
                } else {
                    s.border_color(rgba(0x00000000)).bg(rgba(0x00000000))
                }
            })
            .transition()
            .duration(hover_ms())
            .ease_out()
            .hover(|s| s.bg(theme::inset()))
            .active(|s| s.scale(press_scale()))
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
            .on_mouse_leave(move |_: &MouseEvent| hovered.set(false))
            .on_press({
                let ctx = ctx.clone();
                move |_: &()| {
                    let icon = icon_fn(demo);
                    demo.tab.set(tab);
                    ctx.select(icon);
                    demo.set_status(format!("Switched to {}", tab.label()));
                }
            })
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(7.0))
                    .child(ctx.dynamic_glyph(move || icon_fn(demo), 15.0, hovered, true))
                    .child(
                        text(tab.label())
                            .font_family(theme::sans())
                            .font_weight(FontWeight::MEDIUM)
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .text_color(theme::ink()),
                    ),
            )
            .child(
                text(move || badge_fn(demo).unwrap_or_default())
                    .px(px(5.0))
                    .py(px(1.0))
                    .rounded(px(999.0))
                    .style_with(move |s| {
                        if badge_fn(demo).is_some() {
                            s.bg(theme::sheet())
                        } else {
                            s.bg(rgba(0x00000000))
                        }
                    })
                    .font_family(theme::mono())
                    .tabular_nums()
                    .text_size(px(10.0))
                    .line_height(px(14.0))
                    .text_color(theme::quiet()),
            )
    };

    let mut tabs_group = view().relative().style_with(move |s| {
        if compact {
            s.w_full().flex_row().flex_wrap().gap(px(4.0))
        } else {
            s.w_full().flex_col().gap(px(3.0))
        }
    });
    if !compact {
        tabs_group = tabs_group.child(
            view()
                .test_id("demo-tab-indicator")
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .h(px(30.0))
                .rounded(px(ui::RADIUS_MD))
                .border_1()
                .border_color(theme::line_strong())
                .bg(theme::accent_soft())
                .pointer_events(PointerEvents::None)
                .accessible(false)
                .bind_translate_y(&pill_y)
                .flex_row()
                .items_center()
                .child(
                    view()
                        .ml(px(2.0))
                        .w(px(2.5))
                        .h(px(14.0))
                        .rounded(px(999.0))
                        .bg(theme::primary()),
                ),
        );
    }
    let tabs_group = tabs_group
        .child(tab_btn(
            DemoTab::Studio,
            "demo-tab-studio",
            |_| AnimatedSemanticIcon::LayoutDashboard,
            |d| {
                let b = d.bugs_left.get();
                (b > 0).then(|| b.to_string())
            },
        ))
        .child(tab_btn(
            DemoTab::Files,
            "demo-tab-files",
            |d| {
                if d.folder_open.get() {
                    AnimatedSemanticIcon::FolderOpen
                } else {
                    AnimatedSemanticIcon::Folder
                }
            },
            |d| Some((4 + usize::from(d.extra_files.get())).to_string()),
        ))
        .child(tab_btn(
            DemoTab::Inbox,
            "demo-tab-inbox",
            |_| AnimatedSemanticIcon::Inbox,
            |d| {
                let u = d.unread_mask.get().count_ones();
                (u > 0).then(|| u.to_string())
            },
        ))
        .child(tab_btn(
            DemoTab::Store,
            "demo-tab-store",
            |_| AnimatedSemanticIcon::ShoppingBag,
            |d| {
                let total: u8 = d.cart_qty.get().into_iter().sum();
                (total > 0).then(|| total.to_string())
            },
        ));

    let shortcuts: &[(AnimatedSemanticIcon, &str)] = &[
        (AnimatedSemanticIcon::Home, "Home overview"),
        (AnimatedSemanticIcon::Calendar, "Sprint schedule"),
        (AnimatedSemanticIcon::Users, "Team online (6)"),
        (AnimatedSemanticIcon::Terminal, "Shell session ready"),
        (AnimatedSemanticIcon::Settings, "Preferences synced"),
        (AnimatedSemanticIcon::HelpCircle, "Docs & shortcuts"),
    ];
    let mut shortcut_grid = view().flex_row().flex_wrap().gap(px(5.0));
    for &(icon, msg) in shortcuts {
        shortcut_grid = shortcut_grid.child(ctx.icon_btn(
            icon,
            14.0,
            28.0,
            false,
            None,
            || false,
            move |d| {
                d.set_status(msg);
            },
        ));
    }

    if compact {
        view()
            .w_full()
            .px(px(10.0))
            .py(px(8.0))
            .bg(theme::sidebar())
            .border_b_1()
            .border_color(theme::line())
            .flex_col()
            .gap(px(8.0))
            .child(tabs_group)
            .child(shortcut_grid)
            .into_element()
    } else {
        view()
            .w(px(164.0))
            .flex_shrink_0()
            .p(px(10.0))
            .bg(theme::sidebar())
            .border_r_1()
            .border_color(theme::line())
            .flex_col()
            .justify_between()
            .gap(px(12.0))
            .child(tabs_group)
            .child(
                view()
                    .w_full()
                    .pt(px(10.0))
                    .border_t_1()
                    .border_color(theme::line())
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        text("SHORTCUTS")
                            .font_family(theme::mono())
                            .text_size(px(9.5))
                            .line_height(px(13.0))
                            .text_color(theme::quiet()),
                    )
                    .child(shortcut_grid),
            )
            .into_element()
    }
}

fn studio_pane(ctx: &DemoCtx, compact: bool) -> AnyElement {
    let demo = ctx.demo;

    // Row 1: 3 interactive KPI / system cards
    let deploy_card = {
        let up_hover = signal(false);
        view()
            .flex_1()
            .min_w(px(180.0))
            .p(px(11.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(theme::line())
            .bg(theme::sheet())
            .flex_col()
            .gap(px(8.0))
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(ctx.icon_btn(
                                AnimatedSemanticIcon::Rocket,
                                15.0,
                                28.0,
                                true,
                                Some("demo-studio-rocket"),
                                || false,
                                |d| {
                                    if d.locked.get_untracked() {
                                        d.set_status("Locked · unlock to ship build");
                                        return;
                                    }
                                    let p = d.deploy_patch.get_untracked().saturating_add(1);
                                    d.deploy_patch.set(p);
                                    d.set_status(format!("Shipped v2.4.{p} to edge"));
                                },
                            ))
                            .child(
                                text("Release")
                                    .font_family(theme::sans())
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_size(px(12.0))
                                    .line_height(px(16.0))
                                    .text_color(theme::ink()),
                            ),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .child(ctx.icon_btn(
                                AnimatedSemanticIcon::Zap,
                                14.0,
                                24.0,
                                true,
                                None,
                                || false,
                                |d| d.set_status("Edge cache warmed in 18ms"),
                            ))
                            .child(ctx.icon_btn(
                                AnimatedSemanticIcon::CheckCircle,
                                14.0,
                                24.0,
                                false,
                                None,
                                || false,
                                |d| d.set_status("All 12 sets verified"),
                            )),
                    ),
            )
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        text(move || {
                            if demo.private_mode.get() {
                                "v•.•.•".to_owned()
                            } else {
                                format!("v2.4.{}", demo.deploy_patch.get())
                            }
                        })
                        .test_id("demo-release-version")
                        .font_family(theme::mono())
                        .font_weight(FontWeight::SEMIBOLD)
                        .tabular_nums()
                        .text_size(px(16.0))
                        .line_height(px(20.0))
                        .text_color(theme::ink()),
                    )
                    .child(
                        nsh_base::button()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(999.0))
                            .bg(theme::raised())
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .on_mouse_enter(move |_: &MouseEvent| up_hover.set(true))
                            .on_mouse_leave(move |_: &MouseEvent| up_hover.set(false))
                            .on_press({
                                let ctx = ctx.clone();
                                move |_: &()| {
                                    ctx.select(AnimatedSemanticIcon::TrendingUp);
                                    demo.set_status("Pack hit rate +24.8%");
                                }
                            })
                            .child(ctx.glyph(
                                AnimatedSemanticIcon::TrendingUp,
                                13.0,
                                up_hover,
                                false,
                            ))
                            .child(
                                text(move || {
                                    if demo.private_mode.get() {
                                        "•••"
                                    } else {
                                        "+24.8%"
                                    }
                                })
                                .font_family(theme::mono())
                                .text_size(px(10.5))
                                .line_height(px(14.0))
                                .text_color(theme::secondary_ink()),
                            ),
                    ),
            )
    };

    let cluster_card = view()
        .flex_1()
        .min_w(px(180.0))
        .p(px(11.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(theme::line())
        .bg(theme::sheet())
        .flex_col()
        .gap(px(8.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(ctx.icon_btn(
                            AnimatedSemanticIcon::Cpu,
                            15.0,
                            28.0,
                            false,
                            None,
                            move || demo.turbo.get(),
                            |d| {
                                let next = !d.turbo.get_untracked();
                                d.turbo.set(next);
                                d.set_status(if next {
                                    "Turbo mode ON · 86% compute"
                                } else {
                                    "Normal profile · 38% compute"
                                });
                            },
                        ))
                        .child(
                            text("Cluster")
                                .font_family(theme::sans())
                                .font_weight(FontWeight::MEDIUM)
                                .text_size(px(12.0))
                                .line_height(px(16.0))
                                .text_color(theme::ink()),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(ctx.icon_btn(
                            AnimatedSemanticIcon::Server,
                            14.0,
                            24.0,
                            false,
                            None,
                            || false,
                            |d| d.set_status("3 edge nodes healthy"),
                        ))
                        .child(ctx.icon_btn(
                            AnimatedSemanticIcon::Database,
                            14.0,
                            24.0,
                            false,
                            None,
                            || false,
                            |d| d.set_status("Pack v2 Zstd · 952 KB"),
                        ))
                        .child(ctx.icon_btn(
                            AnimatedSemanticIcon::Flame,
                            14.0,
                            24.0,
                            true,
                            Some("demo-studio-turbo"),
                            move || demo.turbo.get(),
                            |d| {
                                let next = !d.turbo.get_untracked();
                                d.turbo.set(next);
                                d.set_status(if next {
                                    "Turbo boost engaged"
                                } else {
                                    "Turbo boost cooled down"
                                });
                            },
                        )),
                ),
        )
        .child(
            view()
                .w_full()
                .flex_col()
                .gap(px(5.0))
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            text(move || {
                                if demo.private_mode.get() {
                                    "••%".to_owned()
                                } else if demo.turbo.get() {
                                    "86% TURBO".to_owned()
                                } else {
                                    "38% LOAD".to_owned()
                                }
                            })
                            .font_family(theme::mono())
                            .font_weight(FontWeight::SEMIBOLD)
                            .tabular_nums()
                            .text_size(px(13.0))
                            .line_height(px(17.0))
                            .text_color(theme::ink()),
                        )
                        .child(
                            text(move || format!("sync #{}", demo.sync_count.get()))
                                .font_family(theme::mono())
                                .text_size(px(10.0))
                                .line_height(px(14.0))
                                .text_color(theme::quiet()),
                        ),
                )
                .child(
                    view()
                        .w_full()
                        .h(px(4.0))
                        .rounded(px(999.0))
                        .bg(theme::raised())
                        .overflow_hidden()
                        .child(
                            view()
                                .h_full()
                                .rounded(px(999.0))
                                .bg(theme::ink())
                                .transition()
                                .duration(220.0)
                                .ease_out()
                                .style_with(move |s| {
                                    s.w(px(if demo.turbo.get() { 138.0 } else { 62.0 }))
                                }),
                        ),
                ),
        );

    let quality_card = view()
        .flex_1()
        .min_w(px(180.0))
        .p(px(11.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(theme::line())
        .bg(theme::sheet())
        .flex_col()
        .gap(px(8.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(ctx.icon_btn(
                            AnimatedSemanticIcon::Bug,
                            15.0,
                            28.0,
                            true,
                            Some("demo-studio-bug"),
                            move || demo.bugs_left.get() > 0,
                            |d| {
                                let cur = d.bugs_left.get_untracked();
                                if cur > 0 {
                                    let next = cur - 1;
                                    d.bugs_left.set(next);
                                    if next == 0 {
                                        d.set_status("Zero bugs · suite green!");
                                    } else {
                                        d.set_status(format!("Squashed bug · {next} left"));
                                    }
                                } else {
                                    d.bugs_left.set(3);
                                    d.set_status("Spawned 3 regression checks");
                                }
                            },
                        ))
                        .child(
                            text("Quality")
                                .font_family(theme::sans())
                                .font_weight(FontWeight::MEDIUM)
                                .text_size(px(12.0))
                                .line_height(px(16.0))
                                .text_color(theme::ink()),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(ctx.icon_btn(
                            AnimatedSemanticIcon::Flask,
                            14.0,
                            24.0,
                            false,
                            None,
                            || false,
                            |d| d.set_status("35 integration tests passed"),
                        ))
                        .child(ctx.icon_btn(
                            AnimatedSemanticIcon::Code,
                            14.0,
                            24.0,
                            false,
                            None,
                            || false,
                            |d| d.set_status("WASM build clean · 0 warnings"),
                        ))
                        .child(ctx.swap_icon_btn(
                            move || {
                                if demo.bugs_left.get() == 0 {
                                    AnimatedSemanticIcon::CheckCircle
                                } else {
                                    AnimatedSemanticIcon::AlertTriangle
                                }
                            },
                            14.0,
                            24.0,
                            true,
                            None,
                            move || demo.bugs_left.get() > 0,
                            |d| {
                                if d.bugs_left.get_untracked() == 0 {
                                    d.set_status("All checks passing");
                                    AnimatedSemanticIcon::CheckCircle
                                } else {
                                    d.set_status("Click Bug to squash open issues");
                                    AnimatedSemanticIcon::AlertTriangle
                                }
                            },
                        )),
                ),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text(move || {
                        let b = demo.bugs_left.get();
                        if b == 0 {
                            "0 open · Clean".to_owned()
                        } else {
                            format!("{b} open issues")
                        }
                    })
                    .test_id("demo-bugs-count")
                    .font_family(theme::mono())
                    .font_weight(FontWeight::SEMIBOLD)
                    .tabular_nums()
                    .text_size(px(13.0))
                    .line_height(px(17.0))
                    .text_color(theme::ink()),
                )
                .child(
                    text("click bug")
                        .font_family(theme::mono())
                        .text_size(px(10.0))
                        .line_height(px(14.0))
                        .text_color(theme::quiet()),
                ),
        );

    let kpi_row = view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .gap(px(10.0))
        .child(deploy_card)
        .child(cluster_card)
        .child(quality_card);

    // Row 2 Left: Interactive Sprint Checklist
    let tasks: &[(u8, AnimatedSemanticIcon, &str, AnimatedSemanticIcon)] = &[
        (
            0,
            AnimatedSemanticIcon::Package,
            "Solid Zstd pack v2",
            AnimatedSemanticIcon::Star,
        ),
        (
            1,
            AnimatedSemanticIcon::Globe,
            "12-locale i18n parity",
            AnimatedSemanticIcon::Heart,
        ),
        (
            2,
            AnimatedSemanticIcon::Fingerprint,
            "Deterministic hash URLs",
            AnimatedSemanticIcon::Flag,
        ),
    ];

    let mut checklist = view()
        .flex_1()
        .min_w(px(220.0))
        .p(px(11.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(theme::line())
        .bg(theme::sheet())
        .flex_col()
        .gap(px(7.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(ctx.icon_btn(
                            AnimatedSemanticIcon::ListChecks,
                            14.0,
                            24.0,
                            false,
                            None,
                            || false,
                            |d| d.set_status("Sprint checklist"),
                        ))
                        .child(
                            text("Sprint tasks")
                                .font_family(theme::sans())
                                .font_weight(FontWeight::MEDIUM)
                                .text_size(px(12.0))
                                .line_height(px(16.0))
                                .text_color(theme::ink()),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            text(move || {
                                format!("{}/3 done", demo.task_done_mask.get().count_ones())
                            })
                            .font_family(theme::mono())
                            .tabular_nums()
                            .text_size(px(10.5))
                            .line_height(px(14.0))
                            .text_color(theme::quiet()),
                        )
                        .child(ctx.icon_btn(
                            AnimatedSemanticIcon::Key,
                            13.0,
                            22.0,
                            false,
                            None,
                            || false,
                            |d| d.set_status("Access keys verified"),
                        ))
                        .child(ctx.icon_btn(
                            AnimatedSemanticIcon::PlusCircle,
                            13.0,
                            22.0,
                            false,
                            None,
                            || false,
                            |d| {
                                d.task_done_mask.set(0b111);
                                d.set_status("All sprint tasks marked done");
                            },
                        ))
                        .child(ctx.icon_btn(
                            AnimatedSemanticIcon::MinusCircle,
                            13.0,
                            22.0,
                            false,
                            None,
                            || false,
                            |d| {
                                d.task_done_mask.set(0);
                                d.set_status("Sprint tasks reset");
                            },
                        )),
                ),
        );

    for &(bit, lead_icon, title, react_icon) in tasks {
        let mask = 1u8 << bit;
        let react_mask = 1u8 << bit;
        let row_is_active = move || match react_icon {
            AnimatedSemanticIcon::Star => (demo.star_mask.get() & react_mask) != 0,
            AnimatedSemanticIcon::Heart => (demo.heart_mask.get() & react_mask) != 0,
            _ => (demo.flag_mask.get() & react_mask) != 0,
        };
        checklist = checklist.child(
            view()
                .w_full()
                .px(px(8.0))
                .py(px(6.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(theme::line())
                .bg(theme::background())
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(7.0))
                        .child(ctx.swap_icon_btn(
                            move || {
                                if (demo.task_done_mask.get() & mask) != 0 {
                                    AnimatedSemanticIcon::CheckCircle
                                } else if bit == 2 {
                                    AnimatedSemanticIcon::AlertCircle
                                } else {
                                    AnimatedSemanticIcon::Clock
                                }
                            },
                            14.0,
                            24.0,
                            false,
                            None,
                            move || (demo.task_done_mask.get() & mask) != 0,
                            move |d| {
                                let cur = d.task_done_mask.get_untracked() ^ mask;
                                d.task_done_mask.set(cur);
                                if (cur & mask) != 0 {
                                    d.set_status(format!("Completed: {title}"));
                                    AnimatedSemanticIcon::CheckCircle
                                } else {
                                    d.set_status(format!("Reopened: {title}"));
                                    if bit == 2 {
                                        AnimatedSemanticIcon::AlertCircle
                                    } else {
                                        AnimatedSemanticIcon::Clock
                                    }
                                }
                            },
                        ))
                        .child(ctx.icon_btn(
                            lead_icon,
                            14.0,
                            24.0,
                            false,
                            None,
                            || false,
                            move |d| d.set_status(title),
                        ))
                        .child(
                            text(title)
                                .font_family(theme::sans())
                                .text_size(px(11.5))
                                .line_height(px(16.0))
                                .style_with(move |s| {
                                    if (demo.task_done_mask.get() & mask) != 0 {
                                        s.text_color(theme::quiet())
                                    } else {
                                        s.text_color(theme::ink())
                                    }
                                }),
                        ),
                )
                .child(ctx.icon_btn(
                    react_icon,
                    14.0,
                    24.0,
                    true,
                    None,
                    row_is_active,
                    move |d| {
                        let sig = match react_icon {
                            AnimatedSemanticIcon::Star => d.star_mask,
                            AnimatedSemanticIcon::Heart => d.heart_mask,
                            _ => d.flag_mask,
                        };
                        let next = sig.get_untracked() ^ react_mask;
                        sig.set(next);
                        d.set_status(if (next & react_mask) != 0 {
                            format!("Marked {} on {title}", react_icon.key())
                        } else {
                            format!("Unmarked {} on {title}", react_icon.key())
                        });
                    },
                )),
        );
    }

    // Row 2 Right: Studio Launchpad (12 icons)
    let launchpad_items: &[(AnimatedSemanticIcon, &str)] = &[
        (AnimatedSemanticIcon::BarChart, "Metrics: 60 FPS steady"),
        (AnimatedSemanticIcon::PieChart, "Bundle split: 17 packs"),
        (AnimatedSemanticIcon::Table, "Grid columns balanced"),
        (AnimatedSemanticIcon::Presentation, "Deck preview ready"),
        (
            AnimatedSemanticIcon::Lightbulb,
            "Tip: try Kubai Line slider",
        ),
        (AnimatedSemanticIcon::Trophy, "Milestone unlocked"),
        (AnimatedSemanticIcon::Share, "Share link ready"),
        (AnimatedSemanticIcon::Download, "Exported SVG asset"),
        (AnimatedSemanticIcon::Edit, "Inline edit mode"),
        (AnimatedSemanticIcon::Menu, "Context menu ready"),
        (AnimatedSemanticIcon::CloseCircle, "Cleared transient alert"),
        (AnimatedSemanticIcon::Archive, "Archived snapshot"),
    ];

    let mut launch_grid = view().w_full().flex_row().flex_wrap().gap(px(6.0));
    for &(icon, msg) in launchpad_items {
        launch_grid = launch_grid.child(ctx.icon_btn(
            icon,
            16.0,
            34.0,
            matches!(
                icon,
                AnimatedSemanticIcon::Trophy
                    | AnimatedSemanticIcon::Lightbulb
                    | AnimatedSemanticIcon::Download
            ),
            None,
            || false,
            move |d| {
                if icon == AnimatedSemanticIcon::Trophy {
                    let n = d.trophies.get_untracked().saturating_add(1);
                    d.trophies.set(n);
                    d.set_status(format!("Trophy #{n} unlocked"));
                } else {
                    d.set_status(msg);
                }
            },
        ));
    }

    let launchpad_card = view()
        .flex_1()
        .min_w(px(220.0))
        .p(px(11.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(theme::line())
        .bg(theme::sheet())
        .flex_col()
        .gap(px(8.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(ctx.icon_btn(
                            AnimatedSemanticIcon::Component,
                            14.0,
                            24.0,
                            false,
                            None,
                            || false,
                            |d| d.set_status("Component tokens linked"),
                        ))
                        .child(
                            text("Quick launchpad")
                                .font_family(theme::sans())
                                .font_weight(FontWeight::MEDIUM)
                                .text_size(px(12.0))
                                .line_height(px(16.0))
                                .text_color(theme::ink()),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .child(
                            text(move || format!("★ {}", demo.trophies.get()))
                                .font_family(theme::mono())
                                .tabular_nums()
                                .text_size(px(10.5))
                                .line_height(px(14.0))
                                .text_color(theme::quiet()),
                        )
                        .child(ctx.icon_btn(
                            AnimatedSemanticIcon::Grid,
                            13.0,
                            22.0,
                            false,
                            None,
                            || false,
                            |d| d.set_status("Grid layout active"),
                        )),
                ),
        )
        .child(launch_grid);

    let lower_row = if compact {
        view()
            .w_full()
            .flex_col()
            .gap(px(10.0))
            .child(checklist)
            .child(launchpad_card)
    } else {
        view()
            .w_full()
            .flex_row()
            .items_stretch()
            .gap(px(10.0))
            .child(checklist)
            .child(launchpad_card)
    };

    view()
        .test_id("demo-pane-studio")
        .w_full()
        .flex_col()
        .gap(px(10.0))
        .child(kpi_row)
        .child(lower_row)
        .into_element()
}

fn files_pane(ctx: &DemoCtx) -> AnyElement {
    let demo = ctx.demo;

    let toolbar = view()
        .w_full()
        .px(px(10.0))
        .py(px(7.0))
        .rounded(px(9.0))
        .border_1()
        .border_color(theme::line())
        .bg(theme::sheet())
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(ctx.swap_icon_btn(
                    move || {
                        if demo.folder_open.get() {
                            AnimatedSemanticIcon::FolderOpen
                        } else {
                            AnimatedSemanticIcon::Folder
                        }
                    },
                    15.0,
                    28.0,
                    true,
                    Some("demo-files-folder"),
                    move || demo.folder_open.get(),
                    |d| {
                        let next = !d.folder_open.get_untracked();
                        d.folder_open.set(next);
                        if next {
                            d.set_status("Opened /workspace/assets");
                            AnimatedSemanticIcon::FolderOpen
                        } else {
                            d.set_status("Collapsed /workspace/assets");
                            AnimatedSemanticIcon::Folder
                        }
                    },
                ))
                .child(
                    text(move || {
                        format!(
                            "/workspace/assets · {} files",
                            4 + usize::from(demo.extra_files.get())
                        )
                    })
                    .font_family(theme::mono())
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .text_color(theme::ink()),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::FilePlus,
                    14.0,
                    26.0,
                    false,
                    Some("demo-files-add"),
                    || false,
                    |d| {
                        let next = d.extra_files.get_untracked().saturating_add(1).min(9);
                        d.extra_files.set(next);
                        d.set_status(format!("Created draft-{next}.rs"));
                    },
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::FolderPlus,
                    14.0,
                    26.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Created folder /exports"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::ArrowUpDown,
                    14.0,
                    26.0,
                    false,
                    None,
                    move || demo.sort_desc.get(),
                    |d| {
                        let next = !d.sort_desc.get_untracked();
                        d.sort_desc.set(next);
                        d.set_status(if next {
                            "Sorted files Z -> A"
                        } else {
                            "Sorted files A -> Z"
                        });
                    },
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::Archive,
                    14.0,
                    26.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Bundled archive.tar.zst"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::Trash,
                    14.0,
                    26.0,
                    true,
                    None,
                    || false,
                    |d| {
                        d.extra_files.set(0);
                        d.set_status("Cleared temporary drafts");
                    },
                )),
        );

    let files: &[(
        u8,
        AnimatedSemanticIcon,
        &str,
        AnimatedSemanticIcon,
        &str,
        AnimatedSemanticIcon,
    )] = &[
        (
            3,
            AnimatedSemanticIcon::FileText,
            "semantic-map.rs",
            AnimatedSemanticIcon::Code,
            "42 KB",
            AnimatedSemanticIcon::Edit,
        ),
        (
            4,
            AnimatedSemanticIcon::Package,
            "packs-v2.zstd",
            AnimatedSemanticIcon::Database,
            "952 KB",
            AnimatedSemanticIcon::Download,
        ),
        (
            5,
            AnimatedSemanticIcon::Image,
            "hero-render.png",
            AnimatedSemanticIcon::Camera,
            "1.8 MB",
            AnimatedSemanticIcon::Share,
        ),
        (
            6,
            AnimatedSemanticIcon::BookOpen,
            "design-guide.md",
            AnimatedSemanticIcon::Tag,
            "14 KB",
            AnimatedSemanticIcon::Link,
        ),
    ];

    let mut list = view().w_full().flex_col().gap(px(6.0));
    for &(bit, icon, name, meta_icon, size_lbl, action_icon) in files {
        let star_bit = 1u8 << bit;
        list = list.child(
            view()
                .w_full()
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(9.0))
                .border_1()
                .border_color(theme::line())
                .bg(theme::sheet())
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(ctx.icon_btn(
                            icon,
                            15.0,
                            26.0,
                            false,
                            None,
                            || false,
                            move |d| {
                                d.set_status(format!("Opened {name}"));
                            },
                        ))
                        .child(
                            text(name)
                                .font_family(theme::mono())
                                .text_size(px(11.5))
                                .line_height(px(16.0))
                                .text_color(theme::ink()),
                        )
                        .child(ctx.icon_btn(
                            meta_icon,
                            13.0,
                            22.0,
                            false,
                            None,
                            || false,
                            move |d| d.set_status(format!("{name} · {size_lbl}")),
                        ))
                        .child(
                            text(size_lbl)
                                .font_family(theme::mono())
                                .text_size(px(10.0))
                                .line_height(px(14.0))
                                .text_color(theme::quiet()),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(ctx.icon_btn(
                            AnimatedSemanticIcon::Star,
                            14.0,
                            24.0,
                            true,
                            None,
                            move || (demo.star_mask.get() & star_bit) != 0,
                            move |d| {
                                let next = d.star_mask.get_untracked() ^ star_bit;
                                d.star_mask.set(next);
                                d.set_status(if (next & star_bit) != 0 {
                                    format!("Starred {name}")
                                } else {
                                    format!("Unstarred {name}")
                                });
                            },
                        ))
                        .child(ctx.icon_btn(
                            action_icon,
                            14.0,
                            24.0,
                            false,
                            None,
                            || false,
                            move |d| d.set_status(format!("{} · {name}", action_icon.key())),
                        )),
                ),
        );
    }

    let footer = view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::Cloud,
                    14.0,
                    24.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Cloud sync up to date"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::File,
                    14.0,
                    24.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("243 canonical static assets"),
                ))
                .child(
                    text("Synced · 304 MB Zstd pack")
                        .font_family(theme::mono())
                        .text_size(px(10.5))
                        .line_height(px(14.0))
                        .text_color(theme::quiet()),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::Printer,
                    14.0,
                    24.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Printed specimen sheet"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::ExternalLink,
                    14.0,
                    24.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Opened repository"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::MoreHorizontal,
                    14.0,
                    24.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("More file actions"),
                )),
        );

    view()
        .test_id("demo-pane-files")
        .w_full()
        .flex_col()
        .gap(px(10.0))
        .child(toolbar)
        .child(list)
        .child(footer)
        .into_element()
}

fn inbox_pane(ctx: &DemoCtx) -> AnyElement {
    let demo = ctx.demo;

    let threads: &[(
        u8,
        AnimatedSemanticIcon,
        &str,
        &str,
        AnimatedSemanticIcon,
        &str,
    )] = &[
        (
            0,
            AnimatedSemanticIcon::Mail,
            "Release 0.2.1 signed",
            "CI green across all 12 static & 5 animated sets",
            AnimatedSemanticIcon::Users,
            "2m",
        ),
        (
            1,
            AnimatedSemanticIcon::Messages,
            "Kubai Line curve feedback",
            "Continuous 0-100 shape slider feels smooth",
            AnimatedSemanticIcon::AtSign,
            "18m",
        ),
        (
            2,
            AnimatedSemanticIcon::Megaphone,
            "Pack v2 cut DB by 33%",
            "456 MB -> 304 MB with solid Zstd chunks",
            AnimatedSemanticIcon::Rss,
            "1h",
        ),
    ];

    let mut list = view().w_full().flex_col().gap(px(7.0));
    for &(bit, icon, subject, snippet, tag_icon, ago) in threads {
        let mask = 1u8 << bit;
        list = list.child(
            view()
                .w_full()
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(9.0))
                .border_1()
                .style_with(move |s| {
                    if (demo.unread_mask.get() & mask) != 0 {
                        s.border_color(theme::line_strong()).bg(theme::sheet())
                    } else {
                        s.border_color(theme::line()).bg(theme::background())
                    }
                })
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(ctx.icon_btn(
                            icon,
                            15.0,
                            28.0,
                            true,
                            None,
                            move || (demo.unread_mask.get() & mask) != 0,
                            move |d| {
                                let next = d.unread_mask.get_untracked() & !mask;
                                d.unread_mask.set(next);
                                d.set_status(format!("Read: {subject}"));
                            },
                        ))
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    text(subject)
                                        .number_of_lines(1)
                                        .font_family(theme::sans())
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_size(px(12.0))
                                        .line_height(px(16.0))
                                        .text_color(theme::ink()),
                                )
                                .child(
                                    text(snippet)
                                        .number_of_lines(1)
                                        .font_family(theme::sans())
                                        .text_size(px(11.0))
                                        .line_height(px(15.0))
                                        .text_color(theme::quiet()),
                                ),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .child(ctx.icon_btn(
                            tag_icon,
                            13.0,
                            24.0,
                            false,
                            None,
                            || false,
                            move |d| d.set_status(format!("Channel: {}", tag_icon.key())),
                        ))
                        .child(
                            text(ago)
                                .font_family(theme::mono())
                                .text_size(px(10.0))
                                .line_height(px(14.0))
                                .text_color(theme::quiet()),
                        ),
                ),
        );
    }

    let reply_bar = view()
        .w_full()
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(9.0))
        .border_1()
        .border_color(theme::line())
        .bg(theme::sheet())
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(5.0))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::Message,
                    14.0,
                    26.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Quick reply draft ready"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::Phone,
                    14.0,
                    26.0,
                    true,
                    None,
                    || false,
                    |d| d.set_status("Started voice huddle"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::Contact,
                    14.0,
                    26.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Opened directory"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::User,
                    14.0,
                    26.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Assigned to you"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::UserMinus,
                    14.0,
                    26.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Removed guest reviewer"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::CalendarDays,
                    14.0,
                    26.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Scheduled sync · Thu 10:00"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::MapPin,
                    14.0,
                    26.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Shared studio location"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::Map,
                    14.0,
                    26.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Opened regional map"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::TrendingDown,
                    14.0,
                    26.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Latency down 41%"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::LogIn,
                    14.0,
                    26.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Signed in as maintainer"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::LogOut,
                    14.0,
                    26.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Signed out secondary session"),
                )),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    text(move || {
                        let s = demo.sent_count.get();
                        if s == 0 {
                            "Reply".to_owned()
                        } else {
                            format!("Sent #{s}")
                        }
                    })
                    .font_family(theme::mono())
                    .text_size(px(10.5))
                    .line_height(px(14.0))
                    .text_color(theme::quiet()),
                )
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::Send,
                    15.0,
                    28.0,
                    true,
                    Some("demo-inbox-send"),
                    || false,
                    |d| {
                        let n = d.sent_count.get_untracked().saturating_add(1);
                        d.sent_count.set(n);
                        d.unread_mask.set(0);
                        d.set_status(format!("Sent reply #{n} · inbox zero"));
                    },
                )),
        );

    view()
        .test_id("demo-pane-inbox")
        .w_full()
        .flex_col()
        .gap(px(10.0))
        .child(list)
        .child(reply_bar)
        .into_element()
}

fn store_pane(ctx: &DemoCtx) -> AnyElement {
    let demo = ctx.demo;

    let items: &[(usize, AnimatedSemanticIcon, &str, AnimatedSemanticIcon, u16)] = &[
        (
            0,
            AnimatedSemanticIcon::Gift,
            "Pro Icon Kit",
            AnimatedSemanticIcon::Tag,
            39,
        ),
        (
            1,
            AnimatedSemanticIcon::Ticket,
            "Design Conf Pass",
            AnimatedSemanticIcon::Calendar,
            29,
        ),
        (
            2,
            AnimatedSemanticIcon::Briefcase,
            "Studio Merch Pack",
            AnimatedSemanticIcon::Building,
            16,
        ),
    ];

    let cart_header = view()
        .w_full()
        .px(px(10.0))
        .py(px(7.0))
        .rounded(px(9.0))
        .border_1()
        .border_color(theme::line())
        .bg(theme::sheet())
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(7.0))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::ShoppingCart,
                    15.0,
                    28.0,
                    true,
                    None,
                    move || demo.cart_qty.get().into_iter().sum::<u8>() > 0,
                    |d| d.set_status("Reviewed active cart"),
                ))
                .child(
                    text(move || {
                        let q = demo.cart_qty.get();
                        let count: u16 = q.into_iter().map(u16::from).sum();
                        let total: u16 =
                            u16::from(q[0]) * 39 + u16::from(q[1]) * 29 + u16::from(q[2]) * 16;
                        if demo.private_mode.get() {
                            format!("{count} items · $•••")
                        } else {
                            format!("{count} items · ${total}")
                        }
                    })
                    .test_id("demo-cart-total")
                    .font_family(theme::mono())
                    .font_weight(FontWeight::SEMIBOLD)
                    .tabular_nums()
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .text_color(theme::ink()),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::CreditCard,
                    14.0,
                    26.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Paid with studio card"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::Wallet,
                    14.0,
                    26.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Paid with wallet"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::Banknote,
                    14.0,
                    26.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Applied studio credit"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::Receipt,
                    14.0,
                    26.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Generated PDF receipt"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::Ban,
                    14.0,
                    26.0,
                    false,
                    None,
                    || false,
                    |d| {
                        d.cart_qty.set([0, 0, 0]);
                        d.set_status("Cleared shopping cart");
                    },
                )),
        );

    let mut product_list = view().w_full().flex_col().gap(px(6.0));
    for &(idx, icon, title, badge_icon, price) in items {
        product_list = product_list.child(
            view()
                .w_full()
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(9.0))
                .border_1()
                .border_color(theme::line())
                .bg(theme::sheet())
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(ctx.icon_btn(
                            icon,
                            15.0,
                            26.0,
                            false,
                            None,
                            || false,
                            move |d| {
                                d.set_status(format!("Inspected {title}"));
                            },
                        ))
                        .child(
                            text(title)
                                .font_family(theme::sans())
                                .font_weight(FontWeight::MEDIUM)
                                .text_size(px(12.0))
                                .line_height(px(16.0))
                                .text_color(theme::ink()),
                        )
                        .child(ctx.icon_btn(
                            badge_icon,
                            13.0,
                            22.0,
                            false,
                            None,
                            || false,
                            move |d| d.set_status(format!("{title} · ${price}")),
                        ))
                        .child(
                            text(move || {
                                if demo.private_mode.get() {
                                    "$••".to_owned()
                                } else {
                                    format!("${price}")
                                }
                            })
                            .font_family(theme::mono())
                            .text_size(px(11.0))
                            .line_height(px(15.0))
                            .text_color(theme::quiet()),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(ctx.icon_btn(
                            AnimatedSemanticIcon::MinusCircle,
                            14.0,
                            24.0,
                            false,
                            None,
                            || false,
                            move |d| {
                                let mut q = d.cart_qty.get_untracked();
                                q[idx] = q[idx].saturating_sub(1);
                                d.cart_qty.set(q);
                                d.set_status(format!("Updated {title} qty: {}", q[idx]));
                            },
                        ))
                        .child(
                            text(move || demo.cart_qty.get()[idx].to_string())
                                .w(px(14.0))
                                .text_center()
                                .font_family(theme::mono())
                                .tabular_nums()
                                .text_size(px(11.5))
                                .line_height(px(15.0))
                                .text_color(theme::ink()),
                        )
                        .child(ctx.icon_btn(
                            AnimatedSemanticIcon::PlusCircle,
                            14.0,
                            24.0,
                            false,
                            (idx == 0).then_some("demo-store-add"),
                            || false,
                            move |d| {
                                let mut q = d.cart_qty.get_untracked();
                                q[idx] = q[idx].saturating_add(1).min(9);
                                d.cart_qty.set(q);
                                d.set_status(format!("Added {title} (qty {})", q[idx]));
                            },
                        )),
                ),
        );
    }

    let shipping_bar = view()
        .w_full()
        .px(px(10.0))
        .py(px(7.0))
        .rounded(px(9.0))
        .border_1()
        .border_color(theme::line())
        .bg(theme::sheet())
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::Truck,
                    15.0,
                    26.0,
                    true,
                    Some("demo-store-ship"),
                    || false,
                    |d| {
                        let next = (d.ship_step.get_untracked() + 1) % (SHIP_STEPS.len() as u8);
                        d.ship_step.set(next);
                        d.set_status(format!(
                            "Shipment status: {}",
                            SHIP_STEPS[usize::from(next)]
                        ));
                    },
                ))
                .child(
                    text(move || {
                        format!(
                            "Shipment · {}",
                            SHIP_STEPS[usize::from(demo.ship_step.get()) % SHIP_STEPS.len()]
                        )
                    })
                    .font_family(theme::mono())
                    .text_size(px(11.0))
                    .line_height(px(15.0))
                    .text_color(theme::ink()),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::Store,
                    14.0,
                    24.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Warehouse: Tokyo Hub"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::GraduationCap,
                    14.0,
                    24.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Student discount available"),
                ))
                .child(ctx.icon_btn(
                    AnimatedSemanticIcon::CheckCircle,
                    14.0,
                    24.0,
                    false,
                    None,
                    || false,
                    |d| d.set_status("Order verified"),
                )),
        );

    view()
        .test_id("demo-pane-store")
        .w_full()
        .flex_col()
        .gap(px(10.0))
        .child(cart_header)
        .child(product_list)
        .child(shipping_bar)
        .into_element()
}

fn media_and_status_dock(ctx: &DemoCtx, compact: bool) -> AnyElement {
    let demo = ctx.demo;
    let dock_owner = Owner::current();
    let track_hover = signal(false);
    let ticker_hover = signal(false);

    // Subtle ticker micro-entrance whenever a demo action updates status.
    let ticker_opacity = animated_value(1.0);
    let ticker_shift = animated_value(0.0);
    let ticker_seen = stored(false);
    effect(move || {
        let _status = demo.status.get();
        let changed = ticker_seen.with(|s| {
            let prev = *s;
            *s = true;
            prev
        });
        if changed && !reduce_motion() {
            ticker_opacity.set(0.45);
            ticker_shift.set(4.0);
            request_animation_frame(move |_| {
                ticker_opacity.timing(1.0, 140.0, Easing::EaseOut);
                ticker_shift.timing(0.0, 140.0, Easing::EaseOut);
            });
        }
    });

    // Lightweight 3-bar equalizer pulse that ONLY ticks while Standard Icons & media playback are active.
    let site = ctx.site;
    let eq_phase = signal(0u8);
    let eq_task: Rc<RefCell<Option<Spawned<()>>>> = Rc::new(RefCell::new(None));
    {
        let eq_task = Rc::clone(&eq_task);
        effect(move || {
            if let Some(prev) = eq_task.borrow_mut().take() {
                prev.cancel();
            }
            if !site.semantic_open.get() || !demo.playing.get() || reduce_motion() {
                return;
            }
            let handle = dock_owner.run(|| {
                set_interval(Duration::from_millis(180), move || {
                    if !dock_owner.is_live()
                        || !site.semantic_open.get_untracked()
                        || !demo.playing.get_untracked()
                    {
                        return;
                    }
                    if let Some(cur) = untracked(|| eq_phase.try_get()) {
                        let _ = eq_phase.try_set(cur.wrapping_add(1) % 6);
                    }
                })
            });
            *eq_task.borrow_mut() = Some(handle);
        });
    }

    let eq_bar = |heights: [f32; 6]| {
        view()
            .w(px(2.5))
            .rounded(px(999.0))
            .bg(theme::primary())
            .transition()
            .duration(demo_motion_ms(160.0))
            .ease_out()
            .style_with(move |s| {
                let h = if demo.playing.get() && !demo.muted.get() {
                    heights[usize::from(eq_phase.get()) % heights.len()]
                } else {
                    3.0
                };
                s.h(px(h))
            })
    };
    let eq_bars = view()
        .test_id("demo-media-eq")
        .h(px(12.0))
        .flex_row()
        .items_end()
        .gap(px(2.0))
        .accessible(false)
        .child(eq_bar([4.0, 11.0, 6.0, 10.0, 5.0, 9.0]))
        .child(eq_bar([10.0, 5.0, 12.0, 6.0, 11.0, 4.0]))
        .child(eq_bar([6.0, 9.0, 4.0, 11.0, 7.0, 10.0]));

    let media_deck = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(6.0))
        .child(
            nsh_base::button()
                .h(px(28.0))
                .px(px(8.0))
                .rounded(px(ui::RADIUS_MD))
                .border_1()
                .border_color(theme::line())
                .bg(theme::sheet())
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .on_mouse_enter(move |_: &MouseEvent| track_hover.set(true))
                .on_mouse_leave(move |_: &MouseEvent| track_hover.set(false))
                .on_press({
                    let ctx = ctx.clone();
                    move |_: &()| {
                        let (icon, title, _) =
                            TRACKS[demo.track_idx.get_untracked() % TRACKS.len()];
                        ctx.select(icon);
                        demo.set_status(format!("Track: {title}"));
                    }
                })
                .child(ctx.dynamic_glyph(
                    move || TRACKS[demo.track_idx.get() % TRACKS.len()].0,
                    14.0,
                    track_hover,
                    true,
                ))
                .child(
                    text(move || TRACKS[demo.track_idx.get() % TRACKS.len()].1)
                        .font_family(theme::sans())
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(11.0))
                        .line_height(px(15.0))
                        .text_color(theme::ink()),
                )
                .child(
                    text(move || TRACKS[demo.track_idx.get() % TRACKS.len()].2)
                        .font_family(theme::mono())
                        .text_size(px(9.5))
                        .line_height(px(13.0))
                        .text_color(theme::quiet()),
                ),
        )
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::Rewind,
            14.0,
            26.0,
            false,
            Some("demo-media-prev"),
            || false,
            |d| {
                let len = TRACKS.len();
                let next = (d.track_idx.get_untracked() + len - 1) % len;
                d.track_idx.set(next);
                d.set_status(format!("Previous: {}", TRACKS[next].1));
            },
        ))
        .child(ctx.swap_icon_btn(
            move || {
                if demo.playing.get() {
                    AnimatedSemanticIcon::Pause
                } else {
                    AnimatedSemanticIcon::Play
                }
            },
            14.0,
            28.0,
            true,
            Some("demo-media-play"),
            move || demo.playing.get(),
            |d| {
                let next = !d.playing.get_untracked();
                d.playing.set(next);
                let title = TRACKS[d.track_idx.get_untracked() % TRACKS.len()].1;
                if next {
                    d.set_status(format!("Playing · {title}"));
                    AnimatedSemanticIcon::Pause
                } else {
                    d.set_status(format!("Paused · {title}"));
                    AnimatedSemanticIcon::Play
                }
            },
        ))
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::Stop,
            14.0,
            26.0,
            false,
            Some("demo-media-stop"),
            || false,
            |d| {
                d.playing.set(false);
                d.set_status("Stopped playback");
            },
        ))
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::FastForward,
            14.0,
            26.0,
            false,
            Some("demo-media-next"),
            || false,
            |d| {
                let next = (d.track_idx.get_untracked() + 1) % TRACKS.len();
                d.track_idx.set(next);
                d.set_status(format!("Next: {}", TRACKS[next].1));
            },
        ))
        .child(eq_bars)
        .child(
            view()
                .w(px(46.0))
                .h(px(4.0))
                .rounded(px(999.0))
                .bg(theme::raised())
                .overflow_hidden()
                .child(
                    view()
                        .h_full()
                        .rounded(px(999.0))
                        .bg(theme::ink())
                        .transition()
                        .duration(demo_motion_ms(260.0))
                        .ease_out()
                        .style_with(move |s| s.w(px(if demo.playing.get() { 36.0 } else { 14.0 }))),
                ),
        )
        .child(ctx.swap_icon_btn(
            move || {
                if demo.muted.get() {
                    AnimatedSemanticIcon::VolumeMute
                } else {
                    AnimatedSemanticIcon::Volume
                }
            },
            14.0,
            26.0,
            true,
            Some("demo-media-mute"),
            move || demo.muted.get(),
            |d| {
                let next = !d.muted.get_untracked();
                d.muted.set(next);
                if next {
                    d.set_status("Audio muted");
                    AnimatedSemanticIcon::VolumeMute
                } else {
                    d.set_status("Audio unmuted");
                    AnimatedSemanticIcon::Volume
                }
            },
        ))
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::Mic,
            14.0,
            26.0,
            false,
            Some("demo-media-mic"),
            move || demo.mic_on.get(),
            |d| {
                let next = !d.mic_on.get_untracked();
                d.mic_on.set(next);
                d.set_status(if next {
                    "Microphone live"
                } else {
                    "Microphone off"
                });
            },
        ));

    let event_ticker = nsh_base::button()
        .h(px(26.0))
        .px(px(8.0))
        .rounded(px(999.0))
        .bg(theme::raised())
        .bind_opacity(&ticker_opacity)
        .bind_translate_y(&ticker_shift)
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .on_mouse_enter(move |_: &MouseEvent| ticker_hover.set(true))
        .on_mouse_leave(move |_: &MouseEvent| ticker_hover.set(false))
        .on_press({
            let ctx = ctx.clone();
            move |_: &()| ctx.select(AnimatedSemanticIcon::MousePointer)
        })
        .child(ctx.glyph(
            AnimatedSemanticIcon::MousePointer,
            12.0,
            ticker_hover,
            false,
        ))
        .child(
            text(move || demo.status.get())
                .test_id("demo-status-ticker")
                .number_of_lines(1)
                .font_family(theme::mono())
                .text_size(px(10.5))
                .line_height(px(14.0))
                .text_color(theme::secondary_ink()),
        );

    let system_tray = view()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .child(ctx.swap_icon_btn(
            move || DEVICES[demo.device_idx.get() % DEVICES.len()].0,
            14.0,
            26.0,
            false,
            Some("demo-device-cycle"),
            || false,
            |d| {
                let next = (d.device_idx.get_untracked() + 1) % DEVICES.len();
                d.device_idx.set(next);
                let (icon, label) = DEVICES[next];
                d.set_status(format!("Target viewport: {label}"));
                icon
            },
        ))
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::Wifi,
            14.0,
            26.0,
            false,
            None,
            || false,
            |d| d.set_status("Wi-Fi connected · 12ms"),
        ))
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::Signal,
            14.0,
            26.0,
            false,
            None,
            || false,
            |d| d.set_status("Signal strong · 5G"),
        ))
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::BatteryLow,
            14.0,
            26.0,
            false,
            None,
            || false,
            |d| d.set_status("Power saver: 24%"),
        ))
        .child(ctx.icon_btn(
            AnimatedSemanticIcon::Info,
            14.0,
            26.0,
            false,
            None,
            || false,
            |d| {
                d.set_status(format!(
                    "{} static sets · {} animated sets",
                    SemanticSet::COUNT,
                    AnimatedIconSet::COUNT
                ))
            },
        ));

    view()
        .w_full()
        .px(px(12.0))
        .py(px(8.0))
        .bg(theme::sidebar())
        .border_t_1()
        .border_color(theme::line())
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(media_deck)
        .child(
            view()
                .style_with(move |s| if compact { s.w_full() } else { s })
                .child(event_ticker),
        )
        .child(system_tray)
        .into_element()
}
