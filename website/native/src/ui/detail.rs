//! Specimen inspector sheet: 1:1 archival light-table preview, style controls,
//! TSX / Rust / Install nshm snippets, and license provenance.

use super::chrome_icons::Lucide;
use super::components::{self as ui, label_reactive};
use crate::{
    i18n,
    model::{
        self, InkColor, Item, KubaiLineVariant, KubaiVariant, Options, PreviewStyle, SnippetKind,
    },
    state::SiteState,
    store::CollectionKind,
    theme,
};
use nsh_base::{ColorChannel, ColorFormat, ColorPickerEvent, ColorSpace, SliderValue};
use nsh_core::{
    element::{BoxShadow, ImageSrc, layout_rtl},
    prelude::*,
};
use nsh_icons_core::animation::{AnimationSpec, PlaybackHooks, RepeatMode};
use nsh_icons_kubai::line::{LineCap, LinePreset, LineShape};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Preview,
    Style,
    Playback,
    Sections,
    Complete,
}

fn reveal_stages(inspect: Signal<bool>, dock_animating: Signal<bool>) -> Signal<Stage> {
    let stage = signal(Stage::Preview);
    let task = std::cell::RefCell::new(None::<Spawned<()>>);
    effect(move || {
        if let Some(previous) = task.take() {
            previous.cancel();
        }
        if !inspect.get() || stage.get_untracked() == Stage::Complete {
            return;
        }
        if reduce_motion() {
            stage.set(Stage::Complete);
            return;
        }
        let docked = crate::state::docked_inspector();
        task.replace(Some(spawn(async move {
            for next in [
                Stage::Style,
                Stage::Playback,
                Stage::Sections,
                Stage::Complete,
            ] {
                if stage.get_untracked() >= next {
                    continue;
                }
                if !docked && next == Stage::Sections {
                    timer(std::time::Duration::from_millis(175)).await;
                }
                next_frame().await;
                while dock_animating.get_untracked() {
                    next_frame().await;
                }
                stage.set(next);
            }
        })));
    });
    stage
}

pub fn detail(state: SiteState, dock_animating: Signal<bool>) -> AnyElement {
    let content_stage = reveal_stages(state.inspect, dock_animating);
    let motion_armed = computed(move || content_stage.get() == Stage::Complete);
    let detail_scroll = element_ref();
    let last_item = stored(None::<Item>);
    effect(move || {
        let current = state.current();
        let changed = last_item.with(|prev| {
            let differs = *prev != current;
            *prev = current;
            differs
        });
        if changed && current.is_some() {
            detail_scroll.scroll_to(point(px(0.0), px(0.0)), false);
        }
    });
    let current_item = computed(move || state.current());
    let content_mounted = computed(move || content_stage.get() >= Stage::Preview);
    let layout_key = computed(move || {
        current_item.get().map(|item| InspectorLayoutKey {
            kind: item.library.kind(),
            supports_stroke: item.library.supports_stroke_width(),
            supports_color: state.supports_color.get(),
            supports_motion: item.supports_motion(),
        })
    });
    let position = computed(move || state.current_position());
    let has_prev = computed(move || match position.get() {
        Some((index, _)) => index > 0,
        None => state.filtered.with(|items| !items.is_empty()),
    });
    let has_next = computed(move || match position.get() {
        Some((index, total)) => index + 1 < total,
        None => state.filtered.with(|items| !items.is_empty()),
    });
    view()
        .test_id("detail")
        .size_full()
        .flex_col()
        .child(
            view()
                .h(px(56.0))
                .flex_shrink_0()
                .px(px(ui::PANEL_PAD))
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
                        .child(label_reactive(|| i18n::tr("inspector.title")))
                        .child(when(
                            move || position.get().is_some(),
                            move || {
                                text(move || match position.get() {
                                    Some((index, total)) => {
                                        format!(
                                            "{} / {}",
                                            model::count(index + 1),
                                            model::count(total)
                                        )
                                    }
                                    None => String::new(),
                                })
                                .test_id("inspector-position")
                                .font_family(theme::mono())
                                .tabular_nums()
                                .text_size(px(11.0))
                                .line_height(px(16.0))
                                .number_of_lines(1)
                                .text_color(theme::quiet())
                            },
                        )),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            view()
                                .tooltip(ui::text_tooltip_reactive(
                                    move || state.current_route().to_hash(),
                                    Placement::Bottom,
                                ))
                                .child(
                                    nsh_base::button()
                                        .test_id("inspector-copy-link")
                                        .size(px(28.0))
                                        .rounded(px(ui::RADIUS_SM))
                                        .bg(transparent_black())
                                        .hover(|s| s.bg(theme::inset()))
                                        .active(|s| s.opacity(0.8))
                                        .items_center()
                                        .justify_center()
                                        .accessibility_label(move || {
                                            SharedString::from(format!(
                                                "{}: {}",
                                                i18n::tr("inspector.copy"),
                                                state.current_route().to_hash()
                                            ))
                                        })
                                        .on_press(move |_: &()| state.copy_current_link())
                                        .child(dynamic(move || {
                                            let copied = state.link_copied.get();
                                            ui::glyph(
                                                if copied { Lucide::Check } else { Lucide::Link },
                                                14.0,
                                                if copied {
                                                    theme::ink
                                                } else {
                                                    theme::secondary_ink
                                                },
                                            )
                                        })),
                                ),
                        )
                        .child(
                            view()
                                .tooltip(ui::text_tooltip_reactive(
                                    || i18n::tr("inspector.prev_tooltip"),
                                    Placement::Bottom,
                                ))
                                .child(
                                    ui::small_icon_button_reactive(Lucide::ChevronLeft, || {
                                        i18n::tr("inspector.prev_a11y")
                                    })
                                    .test_id("inspector-prev")
                                    .rounded(px(ui::RADIUS_SM))
                                    .disabled(move || !has_prev.get())
                                    .on_press(move |_: &()| state.step_selection(-1)),
                                ),
                        )
                        .child(
                            view()
                                .tooltip(ui::text_tooltip_reactive(
                                    || i18n::tr("inspector.next_tooltip"),
                                    Placement::Bottom,
                                ))
                                .child(
                                    ui::small_icon_button_reactive(Lucide::ChevronRight, || {
                                        i18n::tr("inspector.next_a11y")
                                    })
                                    .test_id("inspector-next")
                                    .rounded(px(ui::RADIUS_SM))
                                    .disabled(move || !has_next.get())
                                    .on_press(move |_: &()| state.step_selection(1)),
                                ),
                        )
                        .child(
                            view()
                                .tooltip(ui::text_tooltip_reactive(
                                    || i18n::tr("inspector.close_tooltip"),
                                    Placement::Bottom,
                                ))
                                .child(
                                    ui::small_icon_button_reactive(Lucide::X, || {
                                        i18n::tr("inspector.close_a11y")
                                    })
                                    .rounded(px(ui::RADIUS_SM))
                                    .on_press(move |_: &()| state.browse()),
                                ),
                        ),
                ),
        )
        .child(
            scroll()
                .element_ref(&detail_scroll)
                .flex_1()
                .min_h(px(0.0))
                .child(view().child(dynamic(move || {
                    if !content_mounted.get() {
                        return view().into_element();
                    }
                    match layout_key.get() {
                        Some(layout) => {
                            content(state, current_item, layout, content_stage, motion_armed)
                        }
                        None => view().into_element(),
                    }
                }))),
        )
        .child(
            view()
                .px(px(ui::PANEL_PAD))
                .py(px(14.0))
                .flex_shrink_0()
                .border_t_1()
                .border_color(theme::line())
                .bg(theme::sheet())
                .child(when(
                    move || {
                        state.copy_result.with(|result| {
                            result
                                .as_ref()
                                .is_some_and(|(text, _)| *text == state.snippet.get())
                        })
                    },
                    move || {
                        text(
                            move || match state.copy_result.get().map(|(_, outcome)| outcome) {
                                Some(crate::clipboard::Outcome::Copied) => {
                                    i18n::tr("inspector.copied")
                                }
                                _ => i18n::tr("inspector.copy_requested"),
                            },
                        )
                        .test_id("copy-feedback")
                        .font_family(theme::sans())
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(theme::success())
                        .pb(px(10.0))
                    },
                ))
                .child(
                    ui::primary_action_reactive(
                        move || state.snippet_kind.get().localized_copy_label(),
                        Lucide::Copy,
                    )
                    .on_press(move |_: &()| state.copy_snippet())
                    .w_full()
                    .accessibility_label(move || {
                        SharedString::from(i18n::tr("inspector.copy_active_a11y"))
                    }),
                ),
        )
        .into_element()
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct InspectorLayoutKey {
    kind: CollectionKind,
    supports_stroke: bool,
    supports_color: bool,
    supports_motion: bool,
}

fn content(
    state: SiteState,
    current_item: Memo<Option<Item>>,
    layout: InspectorLayoutKey,
    content_stage: Signal<Stage>,
    motion_armed: Memo<bool>,
) -> AnyElement {
    let kind = layout.kind;
    let supports_motion = layout.supports_motion;
    let static_ready = computed(move || {
        let _chk = state.store.chunk_rev.get();
        current_item
            .get()
            .is_some_and(|item| item.is_static_ready(state.store))
    });
    let preview_ready = computed(move || {
        let _chk = state.store.chunk_rev.get();
        current_item
            .get()
            .is_some_and(|item| item.is_preview_ready(state.store, state.motion.get()))
    });
    let anim_spec = computed(move || {
        let _chk = state.store.chunk_rev.get();
        if supports_motion {
            current_item
                .get()
                .and_then(|item| item.animation_spec(state.store))
        } else {
            None
        }
    });
    let frame_count = computed(move || anim_spec.get().map_or(36, |s| s.frame_count));

    view()
        .w_full()
        .px(px(ui::PANEL_PAD))
        .pt(px(8.0))
        .pb(px(24.0))
        .gap(px(20.0))
        .child(identity_header(current_item))
        .child(light_table(
            state,
            current_item,
            layout,
            static_ready,
            preview_ready,
            anim_spec,
            frame_count,
            motion_armed,
        ))
        .child(when(
            move || content_stage.get() >= Stage::Style,
            move || {
                let mut params = view().w_full().gap(px(12.0)).child(size_control(state));
                if layout.supports_stroke {
                    params = params.child(stroke_control(state));
                }
                if layout.supports_color {
                    params = params.child(color_control(state));
                }
                if kind == CollectionKind::KubaiLayered {
                    params = params.child(variant_control(state));
                }
                if kind == CollectionKind::KubaiLine {
                    params = params
                        .child(line_variant_control(state))
                        .child(line_shape_control(state));
                }
                if supports_motion {
                    params = params.child(when(
                        move || content_stage.get() >= Stage::Playback,
                        move || {
                            motion_control(
                                state,
                                anim_spec,
                                frame_count,
                                kind == CollectionKind::Publisher,
                            )
                        },
                    ));
                }
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(20.0))
                    .child(params)
                    .child(when(
                        move || content_stage.get() >= Stage::Sections,
                        move || {
                            view()
                                .w_full()
                                .flex_col()
                                .gap(px(20.0))
                                .child(install_section(state))
                                .child(code_section(state))
                                .child(license_info(state, current_item))
                        },
                    ))
            },
        ))
        .into_element()
}

fn identity_header(current_item: Memo<Option<Item>>) -> AnyElement {
    view()
        .w_full()
        .gap(px(4.0))
        .child(
            text(move || {
                current_item
                    .get()
                    .map(|item| item.name().to_owned())
                    .unwrap_or_default()
            })
            .test_id("detail-name")
            .role(AccessibilityRole::Header)
            .w_full()
            .number_of_lines(2)
            .font_family(theme::sans())
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(22.0))
            .line_height(px(26.0))
            .letter_spacing(theme::type_scale::title_tracking())
            .text_color(theme::ink()),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    text(move || {
                        current_item
                            .get()
                            .map(|item| item.library().name().to_owned())
                            .unwrap_or_default()
                    })
                    .number_of_lines(1)
                    .font_family(theme::sans())
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(12.0))
                    .line_height(px(18.0))
                    .text_color(theme::secondary_ink()),
                )
                .child(
                    text(move || {
                        current_item
                            .get()
                            .map(|item| model::category_label(&item.category()))
                            .unwrap_or_default()
                    })
                    .flex_1()
                    .min_w(px(0.0))
                    .number_of_lines(1)
                    .font_family(theme::sans())
                    .text_size(px(12.0))
                    .line_height(px(18.0))
                    .text_color(theme::quiet()),
                ),
        )
        .into_element()
}

fn preview_render_size(size: f32) -> (f32, f32) {
    let clamped = model::normalize_size(size);
    let rendered = (clamped * 2.5).min(128.0).round();
    let zoom = rendered / clamped;
    (rendered, zoom)
}

fn format_zoom_badge(zoom: f32) -> String {
    if (zoom - zoom.round()).abs() < 0.05 {
        format!("{}×", zoom.round() as u32)
    } else {
        format!("{zoom:.1}×")
    }
}

fn light_table(
    state: SiteState,
    current_item: Memo<Option<Item>>,
    layout: InspectorLayoutKey,
    static_ready: Memo<bool>,
    preview_ready: Memo<bool>,
    anim_spec: Memo<Option<AnimationSpec>>,
    frame_count: Memo<usize>,
    motion_armed: Memo<bool>,
) -> AnyElement {
    let kind = layout.kind;
    let supports_motion = layout.supports_motion;
    let white_fixed_paint = computed(move || {
        let _chk = state.store.chunk_rev.get();
        if kind != CollectionKind::Publisher || state.supports_color.get() {
            return false;
        }
        current_item
            .get()
            .is_some_and(|item| item.is_white_only(state.store))
    });
    let stage_dark = computed(move || {
        white_fixed_paint.get()
            || model::preview_stage_is_dark(
                state.ink_color.get(),
                dark(),
                state.supports_color.get(),
            )
    });
    let stage = view()
        .test_id("preview")
        .relative()
        .w_full()
        .h(px(176.0))
        .bg(move || {
            let is_dark_stage = stage_dark.get();
            if is_dark_stage == dark() {
                color(theme::stage_bg())
            } else if is_dark_stage {
                theme::dark_stage().into()
            } else {
                theme::paper_stage().into()
            }
        })
        .rounded(px(ui::RADIUS_LG))
        .items_center()
        .justify_center()
        .child(when(
            move || supports_motion && state.motion.get(),
            move || {
                view()
                    .accessible(false)
                    .absolute()
                    .inset_0()
                    .rounded(px(ui::RADIUS_LG))
                    .cursor_pointer()
                    .on_press_up(move || state.toggle_playback())
            },
        ))
        .child(
            view()
                .absolute()
                .top(px(10.0))
                .right(px(12.0))
                .pointer_events(nsh_core::PointerEvents::None)
                .child(
                    text(move || {
                        let (_, zoom) = preview_render_size(state.size.get());
                        format_zoom_badge(zoom)
                    })
                    .font_family(theme::mono())
                    .tabular_nums()
                    .text_size(px(11.0))
                    .line_height(px(14.0))
                    .text_color(move || {
                        if stage_dark.get() {
                            rgba(0xa1a1aab8)
                        } else {
                            rgba(0x71717ab8)
                        }
                    }),
                ),
        )
        .child(
            view()
                .absolute()
                .bottom(px(10.0))
                .left(px(12.0))
                .pointer_events(nsh_core::PointerEvents::None)
                .child(
                    text(move || {
                        let size = model::format_size_display(state.size.get());
                        if layout.supports_stroke {
                            format!(
                                "{size} × {size}  {}px",
                                model::format_stroke_display(state.stroke_width.get())
                            )
                        } else {
                            format!("{size} × {size}")
                        }
                    })
                    .font_family(theme::mono())
                    .tabular_nums()
                    .text_size(px(11.0))
                    .line_height(px(14.0))
                    .text_color(move || {
                        if stage_dark.get() {
                            rgba(0xa1a1aab8)
                        } else {
                            rgba(0x71717ab8)
                        }
                    }),
                ),
        )
        .child({
            let preview_style = computed(move || {
                let is_dark_stage = stage_dark.get();
                let options = Options {
                    size: 32.0,
                    color: state.ink_color.get(),
                    stroke_width: state.stroke_width.get(),
                    variant: state.variant.get(),
                    line_variant: state.line_variant.get(),
                    line_shape: state.line_shape.get(),
                    motion: false,
                    playback: nsh_icons_core::PlaybackOptions::default(),
                };
                let mut style = PreviewStyle::inspector_on(options, is_dark_stage);
                if !state.supports_color.get() {
                    style.ink = None;
                }
                style
            });
            let anim_visible = signal(false);
            let wanted_style_rev = signal(0_u64);
            let bank_style_rev = signal(0_u64);
            let min_display_style_rev = signal(0_u64);
            let show_anim = computed(move || {
                anim_visible.get() && bank_style_rev.get() >= min_display_style_rev.get()
            });
            let anim_settled = signal(0_u64);
            let anim_hooks = PlaybackHooks {
                visible: anim_visible,
                settled: anim_settled,
            };
            let static_style = signal(preview_style.get_untracked());
            let static_preview = computed(move || {
                let _ready = static_ready.get();
                let item = current_item.get()?;
                let style = static_style.get();
                item.render_static(state.store, style).map(|(markup, _)| {
                    let raster = nsh_icons_core::needs_raster_supersample(&markup);
                    (nsh_icons_core::svg_image_src(&markup), raster)
                })
            });
            let bank_rev = signal(0_u64);
            let line_remount = computed(move || {
                let ready = preview_ready.get();
                let item = current_item.get()?;
                (kind == CollectionKind::KubaiLine).then(|| {
                    kubai_line_remount_token(item, state.store, ready, preview_style.get())
                })
            });
            let mounted_remount_token =
                std::rc::Rc::new(std::cell::Cell::new(None::<KubaiLineRemountToken>));
            attach_style_refresh_scheduler(
                state,
                kind,
                supports_motion,
                preview_ready,
                preview_style,
                static_style,
                anim_visible,
                wanted_style_rev,
                bank_style_rev,
                min_display_style_rev,
                bank_rev,
                line_remount,
                std::rc::Rc::clone(&mounted_remount_token),
            );
            view()
                .relative()
                .style_with(move |s| {
                    let (rendered, _) = preview_render_size(state.size.get());
                    let display = if kind == CollectionKind::KubaiLayered {
                        nsh_icons_kubai::layered_bleed_bounds(rendered).0
                    } else {
                        rendered
                    };
                    let sz = px(display);
                    s.w(sz).h(sz)
                })
                .items_center()
                .justify_center()
                .pointer_events(nsh_core::PointerEvents::None)
                .child(static_preview_layer(
                    current_item,
                    static_preview,
                    show_anim,
                ))
                .child(dynamic(move || {
                    let motion = state.motion.get();
                    if !(motion && supports_motion && motion_armed.get()) {
                        if anim_visible.get_untracked() {
                            anim_visible.set(false);
                        }
                        mounted_remount_token.set(None);
                        return view().into_element();
                    }
                    if anim_visible.get_untracked() {
                        anim_visible.set(false);
                    }
                    let cur_wanted = wanted_style_rev.get_untracked();
                    if min_display_style_rev.get_untracked() != cur_wanted {
                        min_display_style_rev.set(cur_wanted);
                    }
                    let Some(item) = current_item.get() else {
                        mounted_remount_token.set(None);
                        return view().into_element();
                    };
                    let ready = preview_ready.get();
                    // Memoized remount token ensures Web (`wasm32`) `Outline` / `LineDuo` / `SolidTint`
                    // switches and all Style Engine edits refresh in-place via `bank_rev` without remounting,
                    // while Native (`not(wasm32)`) tracks async chunk readiness + per-style `<mask>` changes.
                    let remount_token = line_remount.get();
                    if !ready {
                        mounted_remount_token.set(None);
                        return view().into_element();
                    }
                    let sample_style = move || {
                        let rev = wanted_style_rev.get_untracked();
                        if bank_style_rev.get_untracked() != rev {
                            bank_style_rev.set(rev);
                        }
                        preview_style.get_untracked()
                    };
                    let Some(animated) = item.inspector_scrub_view(
                        state.store,
                        sample_style,
                        bank_rev,
                        state.playing,
                        state.current_frame,
                        move || state.playback_options(),
                        state.play_seq,
                        anim_hooks,
                    ) else {
                        mounted_remount_token.set(None);
                        return view().into_element();
                    };
                    mounted_remount_token.set(remount_token);
                    animated
                        .absolute()
                        .inset_0()
                        .size_full()
                        .style_with(move |s| s.opacity(if show_anim.get() { 1.0 } else { 0.0 }))
                        .into_element()
                }))
        });

    view()
        .w_full()
        .gap(px(8.0))
        .child(stage)
        .child(when(
            move || supports_motion && state.motion.get(),
            move || timeline_scrubber_bar(state, anim_spec, frame_count),
        ))
        .into_element()
}

/// Remount token for Kubai Line Inspector animations.
///
/// On Web (`wasm32`), all SVGs use unified 4× vector supersampling and only `Fill` alters
/// `record_duration_ms`, so `Outline` / `LineDuo` / `SolidTint` transitions and all Style Engine
/// presets, sliders, and `LineCap` switches update in-place via `bank_rev` without remounting.
#[cfg(target_arch = "wasm32")]
type KubaiLineRemountToken = bool;

#[cfg(not(target_arch = "wasm32"))]
type KubaiLineRemountToken = (bool, bool);

#[cfg(target_arch = "wasm32")]
fn kubai_line_remount_token(
    _item: Item,
    _store: crate::store::StoreSignals,
    _ready: bool,
    style: PreviewStyle,
) -> KubaiLineRemountToken {
    style.line_variant == KubaiLineVariant::Fill
}

#[cfg(not(target_arch = "wasm32"))]
fn kubai_line_remount_token(
    item: Item,
    store: crate::store::StoreSignals,
    ready: bool,
    style: PreviewStyle,
) -> KubaiLineRemountToken {
    (
        style.line_variant == KubaiLineVariant::Fill,
        ready && item.kubai_line_uses_mask(store, style),
    )
}

/// Coordinates live style updates between the static specimen layer and the in-place
/// animated frame bank using a component-owner-scoped 90 ms leading+trailing throttle.
#[allow(clippy::too_many_arguments)]
fn attach_style_refresh_scheduler(
    state: SiteState,
    kind: CollectionKind,
    supports_motion: bool,
    preview_ready: Memo<bool>,
    preview_style: Memo<PreviewStyle>,
    static_style: Signal<PreviewStyle>,
    anim_visible: Signal<bool>,
    wanted_style_rev: Signal<u64>,
    bank_style_rev: Signal<u64>,
    min_display_style_rev: Signal<u64>,
    bank_rev: Signal<u64>,
    line_remount: Memo<Option<KubaiLineRemountToken>>,
    mounted_remount_token: std::rc::Rc<std::cell::Cell<Option<KubaiLineRemountToken>>>,
) {
    if !supports_motion {
        effect(move || {
            let style = preview_style.get();
            if static_style.get_untracked() != style {
                static_style.set(style);
            }
        });
        return;
    }

    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        time::Duration,
    };
    const STATIC_REFRESH_THROTTLE_MS: u64 = 24;
    const ANIM_BANK_SETTLE_MS: u64 = 120;
    let owner = Owner::current();
    let last_style = Rc::new(RefCell::new(preview_style.get_untracked()));
    let last_static_bump = Rc::new(Cell::new(None::<nsh_core::time::Instant>));
    let last_bank_bump = Rc::new(Cell::new(None::<nsh_core::time::Instant>));
    let static_task: Rc<RefCell<Option<Spawned<()>>>> = Rc::new(RefCell::new(None));
    let trailing_task: Rc<RefCell<Option<Spawned<()>>>> = Rc::new(RefCell::new(None));

    // Whenever the effective animated layer hides or motion turns off, flush the latest static style.
    let trailing_for_hide = Rc::clone(&trailing_task);
    let static_for_hide = Rc::clone(&static_task);
    effect(move || {
        let motion_on = state.motion.get();
        let shown = anim_visible.get() && bank_style_rev.get() >= min_display_style_rev.get();
        if !motion_on {
            if let Some(prev) = trailing_for_hide.borrow_mut().take() {
                prev.cancel();
            }
        }
        if !shown {
            if let Some(prev) = static_for_hide.borrow_mut().take() {
                prev.cancel();
            }
            let latest = preview_style.get_untracked();
            if static_style.get_untracked() != latest {
                static_style.set(latest);
            }
        }
    });

    // If the user explicitly starts playback or manually scrubs while a style revision is
    // still waiting in `trailing_task`, flush `bank_rev` immediately; normal auto-playback
    // `current_frame` ticks do not subscribe here and keep the 120 ms settle coalesce intact.
    let trailing_for_transport = Rc::clone(&trailing_task);
    let bank_bump_for_transport = Rc::clone(&last_bank_bump);
    let static_bump_for_transport = Rc::clone(&last_static_bump);
    let style_for_transport = Rc::clone(&last_style);
    let prev_playing = Rc::new(Cell::new(state.playing.get_untracked()));
    let prev_seq = Rc::new(Cell::new(state.play_seq.get_untracked()));
    let prev_scrub = Rc::new(Cell::new(state.scrub_seq.get_untracked()));
    effect(move || {
        let is_playing = state.playing.get();
        let seq = state.play_seq.get();
        let scrub = state.scrub_seq.get();
        let was_playing = prev_playing.replace(is_playing);
        let old_seq = prev_seq.replace(seq);
        let old_scrub = prev_scrub.replace(scrub);
        let explicit_transport =
            (is_playing && !was_playing) || seq != old_seq || scrub != old_scrub;
        if !explicit_transport || trailing_for_transport.borrow().is_none() {
            return;
        }
        if bank_style_rev.get_untracked() >= wanted_style_rev.get_untracked() {
            return;
        }
        if let Some(prev) = trailing_for_transport.borrow_mut().take() {
            prev.cancel();
        }
        let t = nsh_core::time::now();
        bank_bump_for_transport.set(Some(t));
        static_bump_for_transport.set(Some(t));
        let latest = *style_for_transport.borrow();
        let was_shown = anim_visible.get_untracked()
            && bank_style_rev.get_untracked() >= min_display_style_rev.get_untracked();
        batch(|| {
            if !was_shown && anim_visible.get_untracked() {
                anim_visible.set(false);
            }
            if static_style.get_untracked() != latest {
                static_style.set(latest);
            }
            if bank_style_rev.get_untracked() < wanted_style_rev.get_untracked() {
                bank_rev.update(|v| *v = v.wrapping_add(1));
            }
        });
    });

    let schedule_static_refresh = {
        let last_static_bump = Rc::clone(&last_static_bump);
        let static_task = Rc::clone(&static_task);
        let last_style = Rc::clone(&last_style);
        move |now: nsh_core::time::Instant, style: PreviewStyle| {
            let static_throttle = Duration::from_millis(STATIC_REFRESH_THROTTLE_MS);
            let can_lead_static = last_static_bump
                .get()
                .is_none_or(|prev| now.saturating_duration_since(prev) >= static_throttle);
            if can_lead_static {
                if let Some(prev) = static_task.borrow_mut().take() {
                    prev.cancel();
                }
                last_static_bump.set(Some(now));
                if static_style.get_untracked() != style {
                    static_style.set(style);
                }
            } else if static_task.borrow().is_none() {
                let elapsed = last_static_bump
                    .get()
                    .map_or(Duration::ZERO, |prev| now.saturating_duration_since(prev));
                let rem = static_throttle
                    .saturating_sub(elapsed)
                    .max(Duration::from_millis(16));
                let bump_cb = Rc::clone(&last_static_bump);
                let style_cb = Rc::clone(&last_style);
                let st_task_cb = Rc::clone(&static_task);
                let handle = owner.run(|| {
                    set_timeout(rem, move || {
                        let _ = st_task_cb.borrow_mut().take();
                        bump_cb.set(Some(nsh_core::time::now()));
                        let latest = *style_cb.borrow();
                        if untracked(|| static_style.try_get()) != Some(latest) {
                            let _ = static_style.try_set(latest);
                        }
                    })
                });
                *static_task.borrow_mut() = Some(handle);
            }
        }
    };

    effect(move || {
        let style = preview_style.get();
        let prev_style = *last_style.borrow();
        if prev_style == style {
            return;
        }
        *last_style.borrow_mut() = style;
        let next_wanted = wanted_style_rev.get_untracked().wrapping_add(1);
        let anim_on_screen = anim_visible.get_untracked()
            && bank_style_rev.get_untracked() >= min_display_style_rev.get_untracked();
        batch(|| {
            wanted_style_rev.set(next_wanted);
            // When no valid animated frame is currently shown on screen, immediately require
            // any subsequently displayed animated frame to come from `>= next_wanted`; an idle
            // player that later builds lazily on scrub/play automatically stamps `next_wanted`
            // via `sample_style` and displays without waiting for `trailing_task`.
            if !anim_on_screen {
                min_display_style_rev.set(next_wanted);
                if anim_visible.get_untracked() {
                    anim_visible.set(false);
                }
            }
        });

        // Only remount-triggering Kubai Line transitions recreate the player via `dynamic`;
        // compare `line_remount` directly against the currently mounted player's token so async
        // chunk arrival and in-place `bank_rev` refreshes never desynchronize.
        if kind == CollectionKind::KubaiLine
            && mounted_remount_token
                .get()
                .is_some_and(|mounted| line_remount.get_untracked() != Some(mounted))
        {
            if let Some(prev) = trailing_task.borrow_mut().take() {
                prev.cancel();
            }
            if let Some(prev) = static_task.borrow_mut().take() {
                prev.cancel();
            }
            if static_style.get_untracked() != style {
                static_style.set(style);
            }
            return;
        }

        let now = nsh_core::time::now();
        let player_mounted = state.motion.get_untracked() && preview_ready.get_untracked();
        if !player_mounted {
            if let Some(prev) = trailing_task.borrow_mut().take() {
                prev.cancel();
            }
            schedule_static_refresh(now, style);
            return;
        }

        let settle = Duration::from_millis(ANIM_BANK_SETTLE_MS);
        let can_lead_bank = last_bank_bump
            .get()
            .is_none_or(|prev| now.saturating_duration_since(prev) >= settle);
        if let Some(prev) = trailing_task.borrow_mut().take() {
            prev.cancel();
        }
        if can_lead_bank {
            if let Some(prev) = static_task.borrow_mut().take() {
                prev.cancel();
            }
            last_bank_bump.set(Some(now));
            last_static_bump.set(Some(now));
            batch(|| {
                if static_style.get_untracked() != style {
                    static_style.set(style);
                }
                bank_rev.update(|v| *v = v.wrapping_add(1));
            });
        } else {
            if !anim_on_screen {
                schedule_static_refresh(now, style);
            }
            let last_bump_cb = Rc::clone(&last_bank_bump);
            let last_static_cb = Rc::clone(&last_static_bump);
            let last_style_cb = Rc::clone(&last_style);
            let task_cb = Rc::clone(&trailing_task);
            let handle = owner.run(|| {
                set_timeout(settle, move || {
                    let _ = task_cb.borrow_mut().take();
                    let t = nsh_core::time::now();
                    last_bump_cb.set(Some(t));
                    last_static_cb.set(Some(t));
                    let latest = *last_style_cb.borrow();
                    let cur_bank_rev = untracked(|| bank_style_rev.try_get()).unwrap_or(0);
                    let cur_wanted_rev = untracked(|| wanted_style_rev.try_get()).unwrap_or(0);
                    let cur_min_rev = untracked(|| min_display_style_rev.try_get()).unwrap_or(0);
                    let was_shown = untracked(|| anim_visible.try_get()) == Some(true)
                        && cur_bank_rev >= cur_min_rev;
                    batch(|| {
                        if !was_shown && untracked(|| anim_visible.try_get()) == Some(true) {
                            let _ = anim_visible.try_set(false);
                        }
                        if untracked(|| static_style.try_get()) != Some(latest) {
                            let _ = static_style.try_set(latest);
                        }
                        if cur_bank_rev < cur_wanted_rev
                            && let Some(cur) = untracked(|| bank_rev.try_get())
                        {
                            let _ = bank_rev.try_set(cur.wrapping_add(1));
                        }
                    });
                })
            });
            *trailing_task.borrow_mut() = Some(handle);
        }
    });
}

/// Persistent flicker-free static specimen layer backed by `nsh_icons_core::reactive_svg_view`.
///
/// The subtle placeholder is shown only while the icon's payload chunk is still downloading
/// (`source` is `None`), preventing gray-box flashes when stepping between already-loaded icons.
fn static_preview_layer(
    current_item: Memo<Option<Item>>,
    source: Memo<Option<(ImageSrc, bool)>>,
    hidden_by_anim: Memo<bool>,
) -> AnyElement {
    let static_src = computed(move || source.with(|s| s.as_ref().map(|(src, _)| src.clone())));
    let static_raster = computed(move || source.with(|s| s.as_ref().is_some_and(|(_, r)| *r)));
    let chunk_missing = computed(move || source.with(Option::is_none));
    let placeholder = view()
        .absolute()
        .inset_0()
        .size_full()
        .rounded(px(ui::RADIUS_SM))
        .bg(theme::raised())
        .style_with(move |s| {
            s.opacity(if chunk_missing.get() && !hidden_by_anim.get() {
                1.0
            } else {
                0.0
            })
        });
    view()
        .absolute()
        .inset_0()
        .size_full()
        .accessible(false)
        .child(placeholder)
        .child(
            nsh_icons_core::reactive_keyed_svg_view(
                current_item,
                static_src,
                static_raster,
                hidden_by_anim,
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
        .into_element()
}

fn timeline_scrubber_bar(
    state: SiteState,
    anim_spec: Memo<Option<AnimationSpec>>,
    frame_count: Memo<usize>,
) -> AnyElement {
    let last_frame = computed(move || frame_count.get().saturating_sub(1).max(1));
    let at_end = computed(move || {
        let count = frame_count.get();
        let (_, hi) = state.playback_options().frame_bounds(count);
        !state.playing.get() && state.current_frame.get() >= hi
    });
    let effective_loops = computed(move || {
        anim_spec
            .get()
            .is_some_and(|spec| state.playback_options().effective_loops(spec))
    });
    let action_label = move || {
        if state.playing.get() {
            i18n::tr("inspector.anim_pause")
        } else if !effective_loops.get() || at_end.get() {
            i18n::tr("inspector.anim_replay")
        } else {
            i18n::tr("inspector.anim_play")
        }
    };

    view()
        .test_id("preview-timeline")
        .w_full()
        .h(px(32.0))
        .px(px(2.0))
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .child(
            nsh_base::button()
                .test_id("preview-replay")
                .size(px(28.0))
                .flex_shrink_0()
                .rounded(px(ui::RADIUS_SM))
                .bg(transparent_black())
                .items_center()
                .justify_center()
                .hover(|s| s.bg(theme::inset()))
                .active(|s| s.opacity(0.76))
                .focus_visible(|s| {
                    s.z_index(2)
                        .outline(px(2.0))
                        .outline_color(theme::focus_ring())
                        .outline_offset(px(-2.0))
                })
                .tooltip(ui::text_tooltip_reactive(action_label, Placement::Top))
                .accessibility_label(move || SharedString::from(action_label()))
                .on_press(move |_: &()| state.toggle_playback())
                .child(dynamic(move || {
                    let glyph = if state.playing.get() {
                        Lucide::Pause
                    } else if !effective_loops.get() && at_end.get() {
                        Lucide::RotateCcw
                    } else {
                        Lucide::Play
                    };
                    ui::glyph(glyph, 14.0, theme::ink).into_element()
                })),
        )
        .child(
            view().flex_1().min_w(px(0.0)).px(px(6.0)).child(
                nsh_base::slider()
                    .test_id("preview-scrubber")
                    .w_full()
                    .min(0.0)
                    .max(move || last_frame.get() as f64)
                    .step(1.0)
                    .value(move || {
                        let max_idx = last_frame.get();
                        Some(SliderValue::Single(
                            state.current_frame.get().min(max_idx) as f64
                        ))
                    })
                    .accessibility_label(move || {
                        SharedString::from(i18n::tr("inspector.anim_progress_a11y"))
                    })
                    .track_style(|s| s.h(px(22.0)).justify_center())
                    .indicator_style(|s| s.h(px(3.0)).rounded_full().bg(theme::line_strong()))
                    .range_style(|s| s.rounded_full().bg(theme::ink()))
                    .thumb_style(|s| {
                        s.size(px(12.0))
                            .rounded_full()
                            .border_2()
                            .border_color(theme::ink())
                            .bg(theme::sheet())
                    })
                    .on_change(move |val: &SliderValue| {
                        state.scrub_to_frame(val.start().round().max(0.0) as usize);
                    }),
            ),
        )
        .child(
            text(move || {
                let max_idx = last_frame.get();
                let cur = state.current_frame.get().min(max_idx);
                format!("{cur}/{max_idx}")
            })
            .test_id("preview-frame-readout")
            .flex_shrink_0()
            .font_family(theme::mono())
            .tabular_nums()
            .text_size(px(11.0))
            .line_height(px(14.0))
            .text_color(theme::quiet()),
        )
        .into_element()
}

fn install_section(state: SiteState) -> AnyElement {
    let copied = computed(move || {
        let cmd = state.install_snippet.get();
        let copy = state.install_copy.get();
        crate::state::install_copy_outcome(copy.as_ref(), &cmd)
            == Some(crate::clipboard::Outcome::Copied)
    });
    view()
        .test_id("install-section")
        .w_full()
        .pt(px(16.0))
        .border_t_1()
        .border_color(theme::line())
        .gap(px(8.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(ui::field_label_reactive(|| i18n::tr("inspector.install")))
                .child(
                    nsh_base::button()
                        .test_id("copy-install-snippet")
                        .h(px(26.0))
                        .px(px(9.0))
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .rounded(px(ui::RADIUS_SM))
                        .bg(theme::raised())
                        .hover(|s| s.bg(theme::inset()))
                        .active(|s| s.opacity(0.82))
                        .accessibility_label(move || {
                            SharedString::from(i18n::tr("inspector.copy_install_a11y"))
                        })
                        .on_press(move |_: &()| state.copy_install_snippet())
                        .child(dynamic(move || {
                            if copied.get() {
                                ui::glyph(Lucide::Check, 12.0, theme::success).into_element()
                            } else {
                                ui::glyph(Lucide::Copy, 12.0, theme::quiet).into_element()
                            }
                        }))
                        .child(
                            text(move || {
                                if copied.get() {
                                    i18n::tr("inspector.copied_short")
                                } else {
                                    i18n::tr("inspector.copy")
                                }
                            })
                            .font_family(theme::sans())
                            .font_weight(FontWeight::MEDIUM)
                            .text_size(px(11.0))
                            .line_height(px(15.0))
                            .text_color(theme::ink()),
                        ),
                ),
        )
        .child(
            view()
                .test_id("install-snippet")
                .selectable(true)
                .w_full()
                .px(px(14.0))
                .py(px(10.0))
                .rounded(px(ui::RADIUS_MD))
                .bg(theme::raised())
                .child(
                    text(move || state.install_snippet.get())
                        .font_family(theme::mono())
                        .text_size(px(11.5))
                        .line_height(px(18.0))
                        .text_color(theme::ink()),
                ),
        )
        .into_element()
}

fn code_section(state: SiteState) -> AnyElement {
    let mut tabs = ui::compact_segmented_tabs();
    for kind in SnippetKind::ALL {
        tabs = tabs.child(
            ui::compact_option_tab(kind.label())
                .selected(move || state.snippet_kind.get() == kind)
                .on_press(move |_: &()| state.set_snippet_kind(kind))
                .accessibility_label(move || {
                    SharedString::from(i18n::tr_args(
                        "inspector.show_snippet_a11y",
                        &[("kind", &kind.label())],
                    ))
                }),
        );
    }
    view()
        .w_full()
        .gap(px(10.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(ui::field_label_reactive(|| i18n::tr("inspector.code")))
                .child(tabs),
        )
        .child(
            view()
                .test_id("snippet")
                .selectable(true)
                .w_full()
                .px(px(14.0))
                .py(px(12.0))
                .rounded(px(ui::RADIUS_MD))
                .bg(theme::raised())
                .child(
                    text(move || state.snippet.get())
                        .font_family(theme::mono())
                        .text_size(px(11.5))
                        .line_height(px(18.5))
                        .text_color(theme::ink()),
                ),
        )
        .into_element()
}

fn license_info(state: SiteState, current_item: Memo<Option<Item>>) -> AnyElement {
    let license_key = computed(move || {
        let lang = i18n::active_locale();
        current_item
            .get()
            .map(|item| (item.library, model::license_expression(item), lang))
    });
    dynamic(move || match license_key.get() {
        Some((library, license, _)) => license_info_inner(state, library, license),
        None => view().into_element(),
    })
    .into_element()
}

fn license_info_inner(
    state: SiteState,
    library: crate::model::Library,
    license: &'static str,
) -> AnyElement {
    let badge = model::short_license_str(license);
    let facts = model::license_facts(license);

    let license_button = view()
        .tooltip(ui::text_tooltip_reactive(
            || i18n::tr("inspector.license_tooltip"),
            Placement::Top,
        ))
        .child(
            nsh_base::button()
                .test_id("inspector-license")
                .h(px(26.0))
                .px(px(9.0))
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .rounded(px(ui::RADIUS_SM))
                .bg(theme::raised())
                .hover(|s| s.bg(theme::inset()))
                .active(|s| s.opacity(0.8))
                .focus_visible(|s| {
                    s.z_index(2)
                        .outline(px(2.0))
                        .outline_color(theme::focus_ring())
                        .outline_offset(px(-2.0))
                })
                .accessibility_label(move || SharedString::from(i18n::tr("inspector.license_a11y")))
                .on_press(move |_: &()| state.open_license(library))
                .child(ui::glyph(Lucide::Scale, 12.0, theme::quiet))
                .child(
                    text(badge.to_owned())
                        .font_family(theme::mono())
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(11.0))
                        .line_height(px(16.0))
                        .number_of_lines(1)
                        .text_color(theme::ink()),
                )
                .child(ui::glyph(Lucide::ChevronRight, 12.0, theme::quiet)),
        );

    let mut links = view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(16.0))
        .pt(px(4.0))
        .child(ui::inline_external_link(
            i18n::tr("inspector.link_license"),
            model::license(library),
        ));
    if !library.upstream_source().is_empty() {
        links = links.child(ui::inline_external_link(
            i18n::tr("inspector.link_upstream"),
            library.upstream_source(),
        ));
    }
    if let Some(source) = model::source_url(library) {
        links = links.child(ui::inline_external_link(
            i18n::tr("inspector.link_corresponding"),
            source,
        ));
    }

    view()
        .w_full()
        .pt(px(16.0))
        .border_t_1()
        .border_color(theme::line())
        .gap(px(12.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(ui::field_label(i18n::tr("inspector.provenance")))
                .child(license_button),
        )
        .child(
            view()
                .w_full()
                .gap(px(7.0))
                .child(provenance_row(
                    i18n::tr("inspector.author"),
                    text(model::author(library))
                        .w_full()
                        .font_family(theme::sans())
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .text_color(theme::ink())
                        .into_element(),
                ))
                .child(provenance_row(
                    i18n::tr("inspector.rights"),
                    rights_summary(facts),
                ))
                .child(provenance_row(
                    i18n::tr("inspector.scope"),
                    text(i18n::tr("inspector.scope_value"))
                        .w_full()
                        .font_family(theme::sans())
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .text_color(theme::quiet())
                        .into_element(),
                )),
        )
        .child(links)
        .into_element()
}

fn provenance_row(key: String, value: AnyElement) -> AnyElement {
    view()
        .w_full()
        .flex_row()
        .items_start()
        .gap(px(12.0))
        .child(
            text(key)
                .w(px(54.0))
                .flex_shrink_0()
                .font_family(theme::sans())
                .text_size(px(12.0))
                .line_height(px(17.0))
                .text_color(theme::quiet()),
        )
        .child(view().flex_1().min_w(px(0.0)).child(value))
        .into_element()
}

fn rights_summary(facts: model::LicenseFacts) -> AnyElement {
    let entries: [(String, bool); 4] = [
        (
            i18n::tr(if facts.commercial {
                "license.fact.commercial"
            } else {
                "license.fact.non_commercial"
            }),
            !facts.commercial,
        ),
        (
            i18n::tr(if facts.editable {
                "license.fact.editable"
            } else {
                "license.fact.no_derivatives"
            }),
            !facts.editable,
        ),
        (
            i18n::tr(if facts.copyleft {
                "license.fact.copyleft"
            } else {
                "license.fact.no_copyleft"
            }),
            facts.copyleft,
        ),
        (
            i18n::tr(if facts.attribution {
                "license.fact.attribution"
            } else {
                "license.fact.public_domain"
            }),
            false,
        ),
    ];

    let mut row = view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(10.0));
    for (title, caution) in entries {
        row = row.child(
            text(title)
                .font_family(theme::sans())
                .font_weight(if caution {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_size(px(12.0))
                .line_height(px(17.0))
                .text_color(if caution {
                    theme::ink()
                } else {
                    theme::secondary_ink()
                }),
        );
    }
    row.into_element()
}

fn parse_decimal(raw: &str) -> Option<f32> {
    let trimmed = raw.trim().replace(',', ".");
    let parsed = trimmed.parse::<f32>().ok()?;
    parsed.is_finite().then_some(parsed)
}

fn decimal_metric_input(
    container_id: &'static str,
    input_id: &'static str,
    draft: Signal<Option<String>>,
    formatted_value: impl Fn() -> String + Copy + 'static,
    in_range: impl Fn(f32) -> bool + Copy + 'static,
    commit: impl Fn(f32) + Copy + 'static,
    a11y_key: &'static str,
) -> AnyElement {
    view()
        .test_id(container_id)
        .w(px(74.0))
        .h(px(24.0))
        .px(px(7.0))
        .flex_row()
        .items_center()
        .gap(px(3.0))
        .rounded(px(ui::RADIUS_SM))
        .bg(theme::raised())
        .focus_within(|s| {
            s.bg(theme::sheet())
                .outline(px(2.0))
                .outline_color(theme::focus_ring())
                .outline_offset(px(0.0))
        })
        .child(
            nsh_base::input()
                .test_id(input_id)
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .font_family(theme::mono())
                .tabular_nums()
                .text_size(px(11.0))
                .text_color(theme::ink())
                .value(move || draft.get().unwrap_or_else(formatted_value))
                .caret_color(move || color(theme::ink()))
                .label(move || SharedString::from(i18n::tr(a11y_key)))
                .on_change(move |raw: &str| {
                    draft.set(Some(raw.to_owned()));
                    if let Some(v) = parse_decimal(raw)
                        && in_range(v)
                    {
                        commit(v);
                    }
                })
                .on_submit(move |raw: &str| {
                    if let Some(v) = parse_decimal(raw) {
                        commit(v);
                    }
                    draft.set(None);
                })
                .on_blur(move || {
                    if let Some(raw) = draft.get_untracked()
                        && let Some(v) = parse_decimal(&raw)
                    {
                        commit(v);
                    }
                    draft.set(None);
                }),
        )
        .child(
            text("px")
                .flex_shrink_0()
                .font_family(theme::mono())
                .text_size(px(10.0))
                .line_height(px(14.0))
                .text_color(theme::quiet()),
        )
        .into_element()
}

fn size_control(state: SiteState) -> AnyElement {
    let draft = signal(None::<String>);
    let mut tabs = ui::segmented_tabs();
    for size in model::SIZE_PRESETS {
        let title = model::format_size_display(size);
        let a11y_title = title.clone();
        tabs = tabs.child(
            ui::option_tab(title)
                .selected(move || (state.size.get() - size).abs() < 0.005)
                .on_press(move |_: &()| {
                    draft.set(None);
                    state.set_size(size);
                })
                .accessibility_label(move || {
                    SharedString::from(i18n::tr_args(
                        "inspector.size_a11y",
                        &[("size", &a11y_title)],
                    ))
                }),
        );
    }
    view()
        .gap(px(6.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(ui::field_label_reactive(|| i18n::tr("inspector.size")))
                .child(decimal_metric_input(
                    "size-readout",
                    "size-input",
                    draft,
                    move || model::format_size_display(state.size.get()),
                    |v| (model::SIZE_MIN..=model::SIZE_MAX).contains(&v),
                    move |v| state.set_size(v),
                    "inspector.size",
                )),
        )
        .child(tabs)
        .child(
            view().w_full().px(px(6.0)).child(
                nsh_base::slider()
                    .test_id("size-slider")
                    .w_full()
                    .min(model::SIZE_MIN as f64)
                    .max(model::SIZE_MAX as f64)
                    .step(0.0)
                    .value(move || Some(SliderValue::Single(state.size.get() as f64)))
                    .accessibility_label(move || SharedString::from(i18n::tr("inspector.size")))
                    .track_style(|s| s.h(px(20.0)).justify_center())
                    .indicator_style(|s| s.h(px(3.0)).rounded_full().bg(theme::line_strong()))
                    .range_style(|s| s.rounded_full().bg(theme::ink()))
                    .thumb_style(|s| {
                        s.size(px(12.0))
                            .rounded_full()
                            .border_2()
                            .border_color(theme::ink())
                            .bg(theme::sheet())
                    })
                    .on_change(move |val: &SliderValue| {
                        draft.set(None);
                        state.set_size(val.start() as f32);
                    }),
            ),
        )
        .into_element()
}

fn stroke_control(state: SiteState) -> AnyElement {
    let draft = signal(None::<String>);
    let mut tabs = ui::segmented_tabs();
    for width in model::STROKE_PRESETS {
        let title = model::format_stroke_display(width);
        let a11y_title = title.clone();
        tabs = tabs.child(
            ui::option_tab(title)
                .selected(move || (state.stroke_width.get() - width).abs() < 0.005)
                .on_press(move |_: &()| {
                    draft.set(None);
                    state.set_stroke_width(width);
                })
                .accessibility_label(move || {
                    SharedString::from(i18n::tr_args(
                        "inspector.stroke_a11y",
                        &[("width", &a11y_title)],
                    ))
                }),
        );
    }
    view()
        .gap(px(6.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(ui::field_label_reactive(|| {
                    i18n::tr("inspector.stroke_weight")
                }))
                .child(decimal_metric_input(
                    "stroke-readout",
                    "stroke-input",
                    draft,
                    move || model::format_stroke_display(state.stroke_width.get()),
                    |v| (model::STROKE_MIN..=model::STROKE_MAX).contains(&v),
                    move |v| state.set_stroke_width(v),
                    "inspector.stroke_weight",
                )),
        )
        .child(tabs)
        .child(
            view().w_full().px(px(6.0)).child(
                nsh_base::slider()
                    .test_id("stroke-slider")
                    .w_full()
                    .min(model::STROKE_MIN as f64)
                    .max(model::STROKE_MAX as f64)
                    .step(0.0)
                    .value(move || Some(SliderValue::Single(state.stroke_width.get() as f64)))
                    .accessibility_label(move || {
                        SharedString::from(i18n::tr("inspector.stroke_weight"))
                    })
                    .track_style(|s| s.h(px(20.0)).justify_center())
                    .indicator_style(|s| s.h(px(3.0)).rounded_full().bg(theme::line_strong()))
                    .range_style(|s| s.rounded_full().bg(theme::ink()))
                    .thumb_style(|s| {
                        s.size(px(12.0))
                            .rounded_full()
                            .border_2()
                            .border_color(theme::ink())
                            .bg(theme::sheet())
                    })
                    .on_change(move |val: &SliderValue| {
                        draft.set(None);
                        state.set_stroke_width(val.start() as f32);
                    }),
            ),
        )
        .into_element()
}

fn color_control(state: SiteState) -> AnyElement {
    let draft = signal(None::<String>);
    let group = model::ACCENTS.iter().fold(
        nsh_base::radio_group()
            .flex_row()
            .flex_wrap()
            .gap(px(4.0))
            .child(ui::original_color_option(
                move || state.ink_color.get().is_none(),
                move || {
                    draft.set(None);
                    state.set_ink_color(None);
                },
            )),
        |group, accent| {
            let preset = InkColor::from_rgb(accent.rgb);
            group.child(ui::color_option(
                accent.name_key,
                accent.hex,
                accent.rgb,
                move || state.ink_color.get() == Some(preset),
                move || {
                    draft.set(None);
                    state.set_ink_color(Some(preset));
                },
            ))
        },
    );

    let picker_trigger = view()
        .tooltip(ui::text_tooltip_reactive(
            || i18n::tr("inspector.color_picker_tooltip"),
            Placement::Top,
        ))
        .child(
            view()
                .test_id("custom-color-trigger")
                .h(px(34.0))
                .px(px(10.0))
                .flex_row()
                .items_center()
                .gap(px(7.0))
                .rounded(px(ui::RADIUS_MD))
                .border_1()
                .border_color(move || {
                    if state.ink_color.get().is_some_and(|c| c.preset().is_none()) {
                        theme::selection_line()
                    } else {
                        theme::raised()
                    }
                })
                .bg(move || {
                    if state.ink_color.get().is_some_and(|c| c.preset().is_none()) {
                        theme::accent_soft()
                    } else {
                        theme::raised()
                    }
                })
                .cursor_pointer()
                .hover(|s| s.bg(theme::inset()))
                .active(|s| s.opacity(0.84))
                .label(move || SharedString::from(i18n::tr("inspector.color_picker_a11y")))
                .child(
                    view()
                        .size(px(16.0))
                        .rounded_full()
                        .border_1()
                        .border_color(move || {
                            if dark() {
                                rgba(0xffffff38)
                            } else {
                                rgba(0x09090b22)
                            }
                        })
                        .bg(move || {
                            state
                                .ink_color
                                .get()
                                .map_or_else(theme::ink, |c| rgb(c.packed()).into())
                        }),
                )
                .child(ui::glyph(Lucide::Palette, 14.0, theme::quiet))
                .child(
                    text(move || i18n::tr("inspector.color_pick"))
                        .font_family(theme::sans())
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .text_color(theme::ink()),
                ),
        );

    let picker_popover = nsh_base::popover()
        .placement(move || {
            if layout_rtl() {
                Placement::Right
            } else {
                Placement::Left
            }
        })
        .align(Align::Center)
        .offset(px(10.0))
        .margin(px(12.0))
        .popup_style(|s| {
            s.w(px(264.0))
                .p(px(14.0))
                .rounded(px(ui::RADIUS_LG))
                .border_1()
                .border_color(theme::line())
                .bg(theme::popover())
                .shadow([BoxShadow {
                    offset_y: Points(10.0),
                    blur: Points(28.0),
                    spread: Points(-8.0),
                    color: rgba(0x09090b2e).into(),
                    ..BoxShadow::default()
                }])
        })
        .trigger(picker_trigger)
        .child(
            nsh_base::color_picker()
                .test_id("custom-color-picker")
                .value(move || Some(state.ink_color.get().unwrap_or_default().to_hsla()))
                .format(ColorFormat::Hex)
                .on_change(move |event: &ColorPickerEvent| {
                    if let ColorPickerEvent::Change(hsla, _) = event {
                        draft.set(None);
                        state.set_ink_color(Some(InkColor::from_hsla(*hsla)));
                    }
                })
                .child(
                    view()
                        .w_full()
                        .flex_col()
                        .gap(px(12.0))
                        .child(
                            nsh_base::color_area()
                                .w_full()
                                .h(px(152.0))
                                .accessibility_label(move || {
                                    SharedString::from(i18n::tr("inspector.color_sat_bright_a11y"))
                                })
                                .panel_style(|s| {
                                    s.rounded(px(ui::RADIUS_MD))
                                        .border_1()
                                        .border_color(theme::line())
                                })
                                .thumb_style(|s| {
                                    s.size(px(16.0))
                                        .rounded_full()
                                        .border_2()
                                        .border_color(rgb(0xffffff))
                                        .shadow([BoxShadow {
                                            offset_y: Points(1.0),
                                            blur: Points(4.0),
                                            spread: Points(0.0),
                                            color: rgba(0x09090b66).into(),
                                            ..BoxShadow::default()
                                        }])
                                })
                                .fill_thumb(true),
                        )
                        .child(
                            nsh_base::color_slider()
                                .color_space(ColorSpace::Hsb)
                                .channel(ColorChannel::Hue)
                                .w_full()
                                .h(px(20.0))
                                .accessibility_label(move || {
                                    SharedString::from(i18n::tr("inspector.color_hue_a11y"))
                                })
                                .track_style(|s| s.h(px(12.0)).rounded_full())
                                .thumb_style(|s| {
                                    s.size(px(18.0))
                                        .rounded_full()
                                        .border_2()
                                        .border_color(rgb(0xffffff))
                                        .shadow([BoxShadow {
                                            offset_y: Points(1.0),
                                            blur: Points(4.0),
                                            spread: Points(0.0),
                                            color: rgba(0x09090b66).into(),
                                            ..BoxShadow::default()
                                        }])
                                })
                                .fill_thumb(true),
                        )
                        .child(
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    view()
                                        .size(px(28.0))
                                        .flex_shrink_0()
                                        .rounded(px(ui::RADIUS_SM))
                                        .border_1()
                                        .border_color(theme::line())
                                        .bg(move || {
                                            state
                                                .ink_color
                                                .get()
                                                .map_or_else(theme::ink, |c| rgb(c.packed()).into())
                                        }),
                                )
                                .child(
                                    nsh_base::color_field()
                                        .test_id("popover-color-field")
                                        .format(ColorFormat::Hex)
                                        .placeholder(move || {
                                            Some(SharedString::from(i18n::tr(
                                                "inspector.color_value_placeholder",
                                            )))
                                        })
                                        .accessibility_label(move || {
                                            SharedString::from(i18n::tr(
                                                "inspector.color_value_a11y",
                                            ))
                                        })
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .h(px(32.0))
                                        .px(px(10.0))
                                        .rounded(px(ui::RADIUS_SM))
                                        .border_1()
                                        .border_color(theme::line())
                                        .bg(theme::sheet())
                                        .font_family(theme::mono())
                                        .text_size(px(12.0))
                                        .text_color(theme::ink()),
                                ),
                        ),
                ),
        );

    let hex_input = view()
        .flex_1()
        .min_w(px(0.0))
        .h(px(34.0))
        .px(px(10.0))
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .rounded(px(ui::RADIUS_MD))
        .bg(theme::raised())
        .focus_within(|s| {
            s.bg(theme::sheet())
                .outline(px(2.0))
                .outline_color(theme::focus_ring())
                .outline_offset(px(0.0))
        })
        .child(
            text("HEX")
                .font_family(theme::mono())
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(10.0))
                .text_color(theme::quiet()),
        )
        .child(
            nsh_base::input()
                .test_id("custom-color-input")
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .font_family(theme::mono())
                .text_size(px(12.0))
                .text_color(theme::ink())
                .value(move || {
                    draft.get().unwrap_or_else(|| {
                        state
                            .ink_color
                            .get()
                            .map_or_else(String::new, InkColor::hex)
                    })
                })
                .placeholder(move || i18n::tr("inspector.color_original"))
                .placeholder_color(move || color(theme::quiet()))
                .caret_color(move || color(theme::ink()))
                .label(move || SharedString::from(i18n::tr("inspector.color_hex_a11y")))
                .on_change(move |raw: &str| {
                    if raw.trim().is_empty() {
                        draft.set(Some(String::new()));
                        state.set_ink_color(None);
                    } else if let Some(parsed) = InkColor::parse_hex(raw) {
                        draft.set(Some(raw.to_owned()));
                        state.set_ink_color(Some(parsed));
                    } else if let Some(last_hash) = raw.rfind('#')
                        && last_hash > 0
                        && let Some(parsed) = InkColor::parse_hex(&raw[last_hash..])
                    {
                        draft.set(Some(parsed.hex()));
                        state.set_ink_color(Some(parsed));
                    } else {
                        draft.set(Some(raw.to_owned()));
                    }
                })
                .on_submit(move |raw: &str| {
                    if raw.trim().is_empty() {
                        state.set_ink_color(None);
                    } else if let Some(parsed) = InkColor::parse_hex(raw) {
                        state.set_ink_color(Some(parsed));
                    }
                    draft.set(None);
                })
                .on_blur(move || {
                    if let Some(raw) = draft.get_untracked() {
                        if raw.trim().is_empty() {
                            state.set_ink_color(None);
                        } else if let Some(parsed) = InkColor::parse_hex(&raw) {
                            state.set_ink_color(Some(parsed));
                        }
                    }
                    draft.set(None);
                }),
        );

    view()
        .test_id("color-control")
        .gap(px(8.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(ui::field_label_reactive(|| i18n::tr("inspector.ink_color")))
                .child(
                    text(move || match state.ink_color.get() {
                        Some(c) => format!("{}  {}", c.localized_name(), c.hex()),
                        None => i18n::tr("inspector.color_original_readout"),
                    })
                    .test_id("active-color-readout")
                    .font_family(theme::mono())
                    .tabular_nums()
                    .text_size(px(11.0))
                    .text_color(theme::quiet()),
                ),
        )
        .child(group)
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(picker_popover)
                .child(hex_input),
        )
        .into_element()
}

fn variant_control(state: SiteState) -> AnyElement {
    let mut tabs = ui::compact_segmented_tabs();
    for variant in [KubaiVariant::Color, KubaiVariant::Soft] {
        tabs = tabs.child(
            ui::compact_option_tab_reactive(move || variant.localized_label())
                .selected(move || state.variant.get() == variant)
                .on_press(move |_: &()| state.set_variant(variant)),
        );
    }
    view()
        .w_full()
        .min_h(px(34.0))
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(ui::field_label_reactive(|| {
            i18n::tr("inspector.palette_style")
        }))
        .child(tabs)
        .into_element()
}

fn line_variant_control(state: SiteState) -> AnyElement {
    let mut tabs = ui::compact_segmented_tabs();
    for variant in KubaiLineVariant::ALL {
        let tid = match variant {
            KubaiLineVariant::Outline => "detail-line-variant-outline",
            KubaiLineVariant::LineDuo => "detail-line-variant-duo",
            KubaiLineVariant::Fill => "detail-line-variant-fill",
            KubaiLineVariant::SolidTint => "detail-line-variant-tint",
        };
        tabs = tabs.child(
            ui::compact_option_tab_reactive(move || variant.localized_label())
                .test_id(tid)
                .selected(move || state.line_variant.get() == variant)
                .on_press(move |_: &()| state.set_line_variant(variant)),
        );
    }
    view()
        .w_full()
        .min_h(px(34.0))
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(ui::field_label_reactive(|| {
            i18n::tr("inspector.line_style")
        }))
        .child(tabs)
        .into_element()
}

fn line_shape_slider_value(shape: LineShape) -> f64 {
    shape.slider_point().map(f64::from).unwrap_or_else(|| {
        f64::from((1.0 - shape.corner) * 100.0)
            .round()
            .clamp(0.0, 100.0)
    })
}

fn line_axis_row(
    test_id: &'static str,
    label_key: &'static str,
    value_pct: impl Fn() -> f32 + Copy + 'static,
    on_change: impl Fn(f32) + Copy + 'static,
) -> AnyElement {
    view()
        .w_full()
        .gap(px(3.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    text(move || i18n::tr(label_key))
                        .font_family(theme::sans())
                        .text_size(px(11.0))
                        .line_height(px(15.0))
                        .text_color(theme::secondary_ink()),
                )
                .child(
                    text(move || format!("{:.0}%", value_pct().round()))
                        .font_family(theme::mono())
                        .tabular_nums()
                        .text_size(px(11.0))
                        .line_height(px(15.0))
                        .text_color(theme::quiet()),
                ),
        )
        .child(
            view().w_full().px(px(5.5)).child(
                nsh_base::slider()
                    .test_id(test_id)
                    .w_full()
                    .min(0.0)
                    .max(100.0)
                    .step(1.0)
                    .value(move || {
                        Some(SliderValue::Single(
                            f64::from(value_pct()).clamp(0.0, 100.0),
                        ))
                    })
                    .accessibility_label(move || SharedString::from(i18n::tr(label_key)))
                    .track_style(|s| s.h(px(18.0)).justify_center())
                    .indicator_style(|s| s.h(px(3.0)).rounded_full().bg(theme::line_strong()))
                    .range_style(|s| s.rounded_full().bg(theme::ink()))
                    .thumb_style(|s| {
                        s.size(px(11.0))
                            .rounded_full()
                            .border_2()
                            .border_color(theme::ink())
                            .bg(theme::sheet())
                    })
                    .on_change(move |val: &SliderValue| {
                        on_change(((val.start() / 100.0).clamp(0.0, 1.0)) as f32);
                    }),
            ),
        )
        .into_element()
}

fn line_shape_control(state: SiteState) -> AnyElement {
    let mut preset_tabs = ui::segmented_tabs();
    for (preset, tid) in [
        (LinePreset::Round, "line-preset-round"),
        (LinePreset::Neutral, "line-preset-neutral"),
        (LinePreset::Crisp, "line-preset-crisp"),
        (LinePreset::Sharp, "line-preset-sharp"),
    ] {
        preset_tabs = preset_tabs.child(
            ui::option_tab_reactive(move || model::localized_line_preset(preset))
                .test_id(tid)
                .selected(move || state.line_shape.get().preset() == Some(preset))
                .on_press(move |_: &()| state.set_line_shape_immediate(preset.shape())),
        );
    }

    let tune_btn = nsh_base::button()
        .test_id("line-shape-apart-toggle")
        .h(px(22.0))
        .px(px(7.0))
        .rounded(px(ui::RADIUS_SM))
        .bg(move || {
            if state.line_shape_apart.get() {
                theme::accent_soft()
            } else {
                theme::raised()
            }
        })
        .hover(|s| s.bg(theme::inset()))
        .active(|s| s.opacity(0.84))
        .focus_visible(|s| {
            s.outline(px(2.0))
                .outline_color(theme::focus_ring())
                .outline_offset(px(0.0))
        })
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .accessibility_label(move || SharedString::from(i18n::tr("inspector.shape_tune")))
        .on_press(move |_: &()| {
            state.line_shape_apart.update(|v| *v = !*v);
        })
        .child(
            text(move || i18n::tr("inspector.shape_tune"))
                .font_family(theme::sans())
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(11.0))
                .line_height(px(15.0))
                .text_color(theme::ink()),
        );

    view()
        .test_id("line-shape-control")
        .w_full()
        .gap(px(6.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(ui::field_label_reactive(|| {
                    i18n::tr("inspector.style_engine")
                }))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            text(move || model::format_line_shape_readout(state.line_shape.get()))
                                .test_id("line-shape-readout")
                                .font_family(theme::mono())
                                .tabular_nums()
                                .text_size(px(11.0))
                                .line_height(px(15.0))
                                .text_color(theme::quiet()),
                        )
                        .child(tune_btn),
                ),
        )
        .child(preset_tabs)
        .child(
            view().w_full().px(px(6.0)).child(
                nsh_base::slider()
                    .test_id("line-shape-slider")
                    .w_full()
                    .min(0.0)
                    .max(100.0)
                    .step(1.0)
                    .value(move || {
                        Some(SliderValue::Single(line_shape_slider_value(
                            state.line_shape.get(),
                        )))
                    })
                    .accessibility_label(move || {
                        SharedString::from(i18n::tr("inspector.shape_slider_a11y"))
                    })
                    .track_style(|s| s.h(px(20.0)).justify_center())
                    .indicator_style(|s| s.h(px(3.0)).rounded_full().bg(theme::line_strong()))
                    .range_style(|s| s.rounded_full().bg(theme::ink()))
                    .thumb_style(|s| {
                        s.size(px(12.0))
                            .rounded_full()
                            .border_2()
                            .border_color(theme::ink())
                            .bg(theme::sheet())
                    })
                    .on_change(move |val: &SliderValue| {
                        state.set_line_shape(LineShape::from_slider(val.start().round() as f32));
                    }),
            ),
        )
        .child(when(
            move || state.line_shape_apart.get(),
            move || {
                let mut cap_tabs = ui::compact_segmented_tabs();
                for (cap, key, tid) in [
                    (
                        LineCap::Round,
                        "inspector.shape_cap.round",
                        "line-axis-cap-round",
                    ),
                    (
                        LineCap::Flat,
                        "inspector.shape_cap.flat",
                        "line-axis-cap-flat",
                    ),
                ] {
                    cap_tabs = cap_tabs.child(
                        ui::compact_option_tab_reactive(move || i18n::tr(key))
                            .test_id(tid)
                            .selected(move || state.line_shape.get().cap == cap)
                            .on_press(move |_: &()| {
                                let cur = state.line_shape.get_untracked();
                                state.set_line_shape_immediate(LineShape::new(
                                    cur.corner, cur.smooth, cur.space, cap,
                                ));
                            }),
                    );
                }

                view()
                    .test_id("line-shape-axes")
                    .w_full()
                    .pt(px(6.0))
                    .px(px(10.0))
                    .pb(px(8.0))
                    .rounded(px(ui::RADIUS_MD))
                    .bg(theme::raised())
                    .gap(px(6.0))
                    .child(line_axis_row(
                        "line-axis-corners",
                        "inspector.shape_axis.corners",
                        move || state.line_shape.get().corner * 100.0,
                        move |v| {
                            let cur = state.line_shape.get_untracked();
                            state.set_line_shape(LineShape::new(v, cur.smooth, cur.space, cur.cap));
                        },
                    ))
                    .child(line_axis_row(
                        "line-axis-curves",
                        "inspector.shape_axis.curves",
                        move || state.line_shape.get().smooth * 100.0,
                        move |v| {
                            let cur = state.line_shape.get_untracked();
                            state.set_line_shape(LineShape::new(cur.corner, v, cur.space, cur.cap));
                        },
                    ))
                    .child(line_axis_row(
                        "line-axis-spacing",
                        "inspector.shape_axis.spacing",
                        move || state.line_shape.get().space * 100.0,
                        move |v| {
                            let cur = state.line_shape.get_untracked();
                            state
                                .set_line_shape(LineShape::new(cur.corner, cur.smooth, v, cur.cap));
                        },
                    ))
                    .child(
                        view()
                            .w_full()
                            .min_h(px(28.0))
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                text(move || i18n::tr("inspector.shape_axis.ends"))
                                    .font_family(theme::sans())
                                    .text_size(px(11.0))
                                    .line_height(px(15.0))
                                    .text_color(theme::secondary_ink()),
                            )
                            .child(cap_tabs),
                    )
            },
        ))
        .into_element()
}

fn motion_control(
    state: SiteState,
    anim_spec: Memo<Option<AnimationSpec>>,
    frame_count: Memo<usize>,
    exports_playback: bool,
) -> AnyElement {
    let mut behavior_tabs = ui::compact_segmented_tabs();
    for (on, key) in [
        (false, "inspector.behavior_static"),
        (true, "inspector.behavior_animation"),
    ] {
        behavior_tabs = behavior_tabs.child(
            ui::compact_option_tab_reactive(move || i18n::tr(key))
                .selected(move || state.motion.get() == on)
                .on_press(move |_: &()| state.set_motion(on)),
        );
    }

    let effective_loops = computed(move || {
        anim_spec
            .get()
            .is_some_and(|spec| state.playback_options().effective_loops(spec))
    });
    let last_frame = computed(move || frame_count.get().saturating_sub(1).max(1));
    let range_clipped =
        computed(move || state.start_frame.get() > 0.001 || state.end_frame.get() < 0.999);

    view()
        .w_full()
        .gap(px(10.0))
        .child(
            view()
                .w_full()
                .min_h(px(34.0))
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(ui::field_label_reactive(|| i18n::tr("inspector.behavior")))
                .child(behavior_tabs),
        )
        .child(when(
            move || state.motion.get(),
            move || {
                let repeat_tabs = ui::compact_segmented_tabs()
                    .test_id("repeat-mode-control")
                    .child(
                        ui::compact_option_tab_reactive(|| i18n::tr("inspector.repeat_trigger"))
                            .selected(move || !effective_loops.get())
                            .on_press(move |_: &()| state.set_repeat_mode(RepeatMode::Once))
                            .accessibility_label(move || {
                                SharedString::from(i18n::tr("inspector.repeat_trigger_a11y"))
                            }),
                    )
                    .child(
                        ui::compact_option_tab_reactive(|| i18n::tr("inspector.repeat_loop"))
                            .selected(move || effective_loops.get())
                            .on_press(move |_: &()| state.set_repeat_mode(RepeatMode::Loop))
                            .accessibility_label(move || {
                                SharedString::from(i18n::tr("inspector.repeat_loop_a11y"))
                            }),
                    );

                let mut speed_tabs = ui::compact_segmented_tabs().test_id("speed-control");
                for (rate, label) in [
                    (0.5_f32, "0.5×"),
                    (1.0_f32, "1×"),
                    (1.5_f32, "1.5×"),
                    (2.0_f32, "2×"),
                ] {
                    speed_tabs = speed_tabs.child(
                        ui::compact_option_tab(label)
                            .selected(move || (state.speed.get() - rate).abs() < 0.05)
                            .on_press(move |_: &()| state.set_speed(rate))
                            .accessibility_label(move || {
                                SharedString::from(i18n::tr_args(
                                    "inspector.speed_a11y",
                                    &[("rate", &label)],
                                ))
                            }),
                    );
                }

                let frame_range_control = view()
                    .w_full()
                    .gap(px(6.0))
                    .child(
                        view()
                            .w_full()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(ui::field_label_reactive(|| {
                                i18n::tr("inspector.frame_range")
                            }))
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        text(move || {
                                            let count = frame_count.get();
                                            let (lo, hi) =
                                                state.playback_options().frame_bounds(count);
                                            format!("{lo} – {hi}")
                                        })
                                        .test_id("frame-range-readout")
                                        .font_family(theme::mono())
                                        .tabular_nums()
                                        .text_size(px(11.0))
                                        .text_color(theme::quiet()),
                                    )
                                    .child(when(
                                        move || range_clipped.get(),
                                        move || {
                                            ui::small_action_reactive(|| i18n::tr("nav.reset"))
                                                .test_id("frame-range-reset")
                                                .on_press(move |_: &()| {
                                                    state.set_frame_range(0.0, 1.0, None)
                                                })
                                        },
                                    )),
                            ),
                    )
                    .child(
                        view().w_full().px(px(6.0)).child(
                            nsh_base::slider()
                                .test_id("frame-range-slider")
                                .w_full()
                                .min(0.0)
                                .max(move || last_frame.get() as f64)
                                .step(1.0)
                                .value(move || {
                                    let count = frame_count.get();
                                    let (lo, hi) = state.playback_options().frame_bounds(count);
                                    Some(SliderValue::Range(lo as f64, hi as f64))
                                })
                                .start_accessibility_label(move || {
                                    SharedString::from(i18n::tr("inspector.start_frame_a11y"))
                                })
                                .accessibility_label(move || {
                                    SharedString::from(i18n::tr("inspector.end_frame_a11y"))
                                })
                                .track_style(|s| s.h(px(22.0)).justify_center())
                                .indicator_style(|s| {
                                    s.h(px(3.0)).rounded_full().bg(theme::line_strong())
                                })
                                .range_style(|s| s.rounded_full().bg(theme::ink()))
                                .thumb_style(|s| {
                                    s.size(px(12.0))
                                        .rounded_full()
                                        .border_2()
                                        .border_color(theme::ink())
                                        .bg(theme::sheet())
                                })
                                .on_change(move |val: &SliderValue| {
                                    let max_idx = last_frame.get().max(1);
                                    let (prev_lo, prev_hi) =
                                        state.playback_options().frame_bounds(max_idx + 1);
                                    let new_lo =
                                        (val.start().round().max(0.0) as usize).min(max_idx);
                                    let new_hi = (val.end().round().max(0.0) as usize)
                                        .clamp(new_lo, max_idx);
                                    let preview_target = if new_lo != prev_lo {
                                        Some(new_lo)
                                    } else if new_hi != prev_hi {
                                        Some(new_hi)
                                    } else {
                                        None
                                    };
                                    state.set_frame_range(
                                        new_lo as f32 / max_idx as f32,
                                        new_hi as f32 / max_idx as f32,
                                        preview_target,
                                    );
                                }),
                        ),
                    );

                view()
                    .w_full()
                    .gap(px(10.0))
                    .child(
                        view()
                            .w_full()
                            .min_h(px(34.0))
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                view()
                                    .flex_col()
                                    .gap(px(1.0))
                                    .child(ui::field_label_reactive(|| {
                                        i18n::tr("inspector.playback")
                                    }))
                                    .when(!exports_playback, |v| {
                                        v.child(
                                            text(move || i18n::tr("inspector.preview_only"))
                                                .font_family(theme::sans())
                                                .text_size(px(10.0))
                                                .line_height(px(13.0))
                                                .text_color(theme::quiet()),
                                        )
                                    }),
                            )
                            .child(repeat_tabs),
                    )
                    .child(
                        view()
                            .w_full()
                            .min_h(px(34.0))
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(ui::field_label_reactive(|| i18n::tr("inspector.speed")))
                            .child(speed_tabs),
                    )
                    .child(frame_range_control)
            },
        ))
        .into_element()
}
