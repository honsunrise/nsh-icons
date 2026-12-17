//! Specimen inspector sheet: 1:1 archival light-table preview, style controls,
//! TSX / Rust / Install nshm snippets, and license provenance.

use super::components::{self as ui, label};
use crate::{
    model::{
        self, InkColor, Item, KubaiLineVariant, KubaiVariant, Options, PreviewStyle, SnippetKind,
    },
    state::SiteState,
    store::CollectionKind,
    theme,
};
use nsh_base::{
    ColorChannel, ColorFormat, ColorPickerEvent, ColorSpace, SliderValue,
};
use nsh_core::{
    element::BoxShadow,
    prelude::*,
};
use nsh_icons_core::animation::{AnimationSpec, RepeatMode};
use super::chrome_icons::Lucide;

pub fn detail(state: SiteState) -> AnyElement {
    let reveal = animated_value(1.0);
    let rise = animated_value(0.0);
    let detail_scroll = element_ref();
    let last_item = stored(None::<Item>);
    effect(move || {
        let open = state.inspect.get();
        if open && !state.detail_revealed.with(|shown| *shown) {
            state.detail_revealed.replace(true);
            if reduce_motion() {
                reveal.set(1.0);
                rise.set(0.0);
            } else {
                reveal.set(0.0);
                rise.set(6.0);
                request_animation_frame(move |_| {
                    reveal.timing(1.0, ui::motion::ENTER_MS, Easing::EaseOut);
                    rise.timing(0.0, ui::motion::ENTER_MS, Easing::EaseOut);
                });
            }
        } else if !open && state.detail_revealed.with(|shown| *shown) {
            state.detail_revealed.replace(false);
            reveal.set(1.0);
            rise.set(0.0);
        }
    });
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
                .h(px(54.0))
                .flex_shrink_0()
                .px(px(ui::PANEL_PAD))
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .border_b_1()
                .border_color(theme::line())
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(label("Specimen inspector"))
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
                                .tooltip(ui::text_tooltip("Previous icon (←)", Placement::Bottom))
                                .child(
                                    ui::small_icon_button(Lucide::ChevronLeft, "Previous icon")
                                        .test_id("inspector-prev")
                                        .rounded(px(ui::RADIUS_SM))
                                        .disabled(move || !has_prev.get())
                                        .on_press(move |_: &()| state.step_selection(-1)),
                                ),
                        )
                        .child(
                            view()
                                .tooltip(ui::text_tooltip("Next icon (→)", Placement::Bottom))
                                .child(
                                    ui::small_icon_button(Lucide::ChevronRight, "Next icon")
                                        .test_id("inspector-next")
                                        .rounded(px(ui::RADIUS_SM))
                                        .disabled(move || !has_next.get())
                                        .on_press(move |_: &()| state.step_selection(1)),
                                ),
                        )
                        .child(
                            view()
                                .w(px(1.0))
                                .h(px(16.0))
                                .mx(px(4.0))
                                .bg(theme::line()),
                        )
                        .child(
                            view()
                                .tooltip(ui::text_tooltip("Close (Esc)", Placement::Bottom))
                                .child(
                                    ui::small_icon_button(Lucide::X, "Close icon details")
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
                .child(
                    view()
                        .bind_opacity(&reveal)
                        .bind_translate_y(&rise)
                        .child(dynamic(move || match state.current() {
                            Some(item) => content(state, item),
                            None => view().into_element(),
                        })),
                ),
        )
        .child(
            view()
                .px(px(ui::PANEL_PAD))
                .py(px(16.0))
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
                                Some(crate::clipboard::Outcome::Copied) => "Copied to clipboard.",
                                _ => "Copy requested. If paste fails, select the code above.",
                            },
                        )
                        .test_id("copy-feedback")
                        .font_family(theme::sans())
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(theme::accent_ink())
                        .pb(px(10.0))
                    },
                ))
                .child(
                    ui::primary_action_reactive(
                        move || state.snippet_kind.get().copy_label(),
                        Lucide::Copy,
                    )
                    .on_press(move |_: &()| state.copy_snippet())
                    .w_full()
                    .accessibility_label("Copy active code snippet"),
                ),
        )
        .into_element()
}

fn content(state: SiteState, item: Item) -> AnyElement {
    let kind = item.library.kind();
    let supports_motion = item.supports_motion();
    let preview_ready = computed(move || {
        let _chk = state.store.chunk_rev.get();
        item.is_preview_ready(state.store, state.motion.get())
    });
    let anim_spec = computed(move || {
        let _chk = state.store.chunk_rev.get();
        if supports_motion {
            item.animation_spec(state.store)
        } else {
            None
        }
    });
    let frame_count = computed(move || anim_spec.get().map_or(36, |s| s.frame_count));
    let mut params = view().w_full().gap(px(14.0)).child(size_control(state));
    if item.library.supports_stroke_width() {
        params = params.child(stroke_control(state));
    }
    if state.supports_color.get() {
        params = params.child(color_control(state));
    }
    if kind == CollectionKind::KubaiLayered {
        params = params.child(variant_control(state));
    }
    if kind == CollectionKind::KubaiLine {
        params = params.child(line_variant_control(state));
    }
    if supports_motion {
        params = params.child(motion_control(
            state,
            anim_spec,
            frame_count,
            kind == CollectionKind::Publisher,
        ));
    }

    view()
        .w_full()
        .px(px(ui::PANEL_PAD))
        .py(px(20.0))
        .gap(px(18.0))
        .child(identity_header(item))
        .child(light_table(
            state,
            item,
            kind,
            supports_motion,
            preview_ready,
            anim_spec,
            frame_count,
        ))
        .child(params)
        .child(install_section(state))
        .child(code_section(state))
        .child(license_info(state, item))
        .into_element()
}

fn identity_header(item: Item) -> AnyElement {
    let library = item.library();
    view()
        .w_full()
        .gap(px(6.0))
        .child(
            text(item.name())
                .test_id("detail-name")
                .w_full()
                .number_of_lines(2)
                .font_family(theme::mono())
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(20.0))
                .line_height(px(26.0))
                .text_color(theme::ink()),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    text(format!(
                        "{} · {}",
                        library.name(),
                        model::category_label(&item.category())
                    ))
                    .flex_1()
                    .min_w(px(0.0))
                    .number_of_lines(1)
                    .font_family(theme::sans())
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .text_color(theme::quiet()),
                )
                .child(ui::meta_chip(library.crate_name(), true)),
        )
        .into_element()
}

fn light_table(
    state: SiteState,
    item: Item,
    kind: CollectionKind,
    supports_motion: bool,
    preview_ready: Memo<bool>,
    anim_spec: Memo<Option<AnimationSpec>>,
    frame_count: Memo<usize>,
) -> AnyElement {
    let white_fixed_paint = computed(move || {
        let _chk = state.store.chunk_rev.get();
        if kind != CollectionKind::Publisher || state.supports_color.get() {
            return false;
        }
        item.render_static(state.store, PreviewStyle::grid([0x11, 0x11, 0x14], false))
            .is_some_and(|(svg, supports)| !supports && model::is_white_only_svg(&svg))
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
        .h(px(128.0))
        .bg(move || {
            if stage_dark.get() {
                theme::dark_stage()
            } else {
                theme::paper_stage()
            }
        })
        .rounded(px(ui::RADIUS_LG))
        .border_1()
        .border_color(theme::line())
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
                        let size = state.size.get();
                        if item.library.supports_stroke_width() {
                            format!("{size} × {size} · {:.1}px", state.stroke_width.get())
                        } else {
                            format!("{size} × {size} · 1:1")
                        }
                    })
                    .font_family(theme::mono())
                    .tabular_nums()
                    .text_size(px(11.0))
                    .line_height(px(14.0))
                    .text_color(move || {
                        if stage_dark.get() {
                            rgba(0xa1a1aacc)
                        } else {
                            rgba(0x52525bcc)
                        }
                    }),
                ),
        )
        .child(
            view()
                .style_with(move |s| {
                    let sz = px(state.size.get() as f32);
                    s.w(sz).h(sz)
                })
                .items_center()
                .justify_center()
                .pointer_events(nsh_core::PointerEvents::None)
                .child(dynamic(move || {
                    let ready = preview_ready.get();
                    let motion = state.motion.get();
                    let is_dark_stage = stage_dark.get();
                    let options = Options {
                        size: 32,
                        color: state.ink_color.get(),
                        stroke_width: state.stroke_width.get(),
                        variant: state.variant.get(),
                        line_variant: state.line_variant.get(),
                        motion,
                        playback: nsh_icons_core::PlaybackOptions::default(),
                    };
                    let mut style = PreviewStyle::inspector_on(options, is_dark_stage);
                    if !state.supports_color.get() {
                        style.ink = None;
                    }
                    if ready && motion && supports_motion {
                        if let Some(animated) = item.inspector_scrub_view(
                            state.store,
                            style,
                            state.playing,
                            state.current_frame,
                            move || state.playback_options(),
                            state.play_seq,
                        ) {
                            return animated.size_full().into_element();
                        }
                    }
                    match item.render_static(state.store, style) {
                        Some((markup, _)) => {
                            let icon = svg(nsh_icons_core::svg_image_src(&markup)).accessible(false);
                            #[cfg(target_arch = "wasm32")]
                            {
                                let factor = if nsh_icons_core::needs_raster_supersample(&markup) {
                                    4.0_f32
                                } else {
                                    2.0_f32
                                };
                                let off = 0.5 - factor * 0.5;
                                return view()
                                    .size_full()
                                    .relative()
                                    .accessible(false)
                                    .child(
                                        icon.test_id(nsh_icons_core::animation::WEB_AA_SVG_TEST_ID)
                                            .absolute()
                                            .top(relative(off))
                                            .left(relative(off))
                                            .size(relative(factor))
                                            .scale(1.0 / factor),
                                    )
                                    .into_element();
                            }
                            #[cfg(not(target_arch = "wasm32"))]
                            icon.size_full().into_element()
                        }
                        None => view()
                            .size_full()
                            .rounded(px(ui::RADIUS_SM))
                            .bg(theme::raised())
                            .into_element(),
                    }
                })),
        );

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
            "Pause animation"
        } else if !effective_loops.get() || at_end.get() {
            "Replay animation"
        } else {
            "Play animation"
        }
    };

    view()
        .test_id("preview-timeline")
        .w_full()
        .h(px(36.0))
        .px(px(8.0))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .rounded(px(ui::RADIUS_MD))
        .border_1()
        .border_color(theme::line())
        .bg(theme::raised())
        .child(
            nsh_base::button()
                .test_id("preview-replay")
                .size(px(26.0))
                .flex_shrink_0()
                .rounded(px(ui::RADIUS_SM))
                .bg(theme::sheet())
                .border_1()
                .border_color(theme::line())
                .items_center()
                .justify_center()
                .hover(|s| s.bg(theme::accent_soft()).border_color(theme::primary()))
                .active(|s| s.opacity(0.8))
                .focus_visible(|s| s.border_color(theme::primary()))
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
                    ui::glyph(glyph, 13.0, theme::ink).into_element()
                })),
        )
        .child(
            nsh_base::slider()
                .test_id("preview-scrubber")
                .flex_1()
                .min_w(px(0.0))
                .min(0.0)
                .max(move || last_frame.get() as f64)
                .step(1.0)
                .value(move || {
                    let max_idx = last_frame.get();
                    Some(SliderValue::Single(
                        state.current_frame.get().min(max_idx) as f64,
                    ))
                })
                .accessibility_label("Animation frame progress")
                .track_style(|s| s.h(px(22.0)).justify_center())
                .indicator_style(|s| s.h(px(4.0)).rounded_full().bg(theme::line()))
                .range_style(|s| s.rounded_full().bg(theme::primary()))
                .thumb_style(|s| {
                    s.size(px(14.0))
                        .rounded_full()
                        .border_2()
                        .border_color(theme::primary())
                        .bg(theme::sheet())
                })
                .on_change(move |val: &SliderValue| {
                    state.scrub_to_frame(val.start().round().max(0.0) as usize);
                }),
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
                .child(ui::field_label("Install"))
                .child(
                    nsh_base::button()
                        .test_id("copy-install-snippet")
                        .h(px(26.0))
                        .px(px(9.0))
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .rounded(px(ui::RADIUS_SM))
                        .border_1()
                        .border_color(theme::line())
                        .bg(theme::sheet())
                        .hover(|s| s.bg(theme::raised()))
                        .active(|s| s.opacity(0.82))
                        .accessibility_label("Copy install commands")
                        .on_press(move |_: &()| state.copy_install_snippet())
                        .child(dynamic(move || {
                            if copied.get() {
                                ui::glyph(Lucide::Check, 12.0, theme::primary).into_element()
                            } else {
                                ui::glyph(Lucide::Copy, 12.0, theme::quiet).into_element()
                            }
                        }))
                        .child(
                            text(move || if copied.get() { "Copied" } else { "Copy" })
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
                .border_1()
                .border_color(theme::line())
                .bg(theme::raised())
                .child(
                    text(move || state.install_snippet.get())
                        .font_family(theme::mono())
                        .text_size(px(12.0))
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
                .accessibility_label(format!("Show {} snippet", kind.label())),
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
                .child(ui::field_label("Code"))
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
                .border_1()
                .border_color(theme::line())
                .bg(theme::raised())
                .child(
                    text(move || state.snippet.get())
                        .font_family(theme::mono())
                        .text_size(px(12.0))
                        .line_height(px(19.0))
                        .text_color(theme::ink()),
                ),
        )
        .into_element()
}

fn license_info(state: SiteState, item: Item) -> AnyElement {
    let license = model::license_expression(item);
    let badge = model::short_license_str(license);
    let library = item.library();
    let facts = model::license_facts(license);

    let license_button = view()
        .tooltip(ui::text_tooltip(
            "Read verbatim license & obligations",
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
                .border_1()
                .border_color(theme::line())
                .bg(theme::sheet())
                .hover(|s| s.bg(theme::accent_soft()).border_color(theme::primary()))
                .active(|s| s.opacity(0.8))
                .focus(|s| {
                    s.outline(px(2.0))
                        .outline_color(theme::primary())
                        .outline_offset(px(2.0))
                })
                .accessibility_label("View full license text and obligations")
                .on_press(move |_: &()| state.open_license(library))
                .child(ui::glyph(Lucide::Scale, 12.0, theme::accent_ink))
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
            "License URL",
            model::license(library),
        ));
    if !library.upstream_source().is_empty() {
        links = links.child(ui::inline_external_link(
            "Upstream source",
            library.upstream_source(),
        ));
    }
    if let Some(source) = model::source_url(library) {
        links = links.child(ui::inline_external_link("Corresponding source", source));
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
                .child(ui::field_label("Provenance & license"))
                .child(license_button),
        )
        .child(
            view()
                .w_full()
                .gap(px(7.0))
                .child(provenance_row(
                    "Author",
                    text(model::author(library))
                        .w_full()
                        .font_family(theme::sans())
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .text_color(theme::ink())
                        .into_element(),
                ))
                .child(provenance_row("Rights", rights_summary(facts)))
                .child(provenance_row(
                    "Scope",
                    text("Wrapper MIT · Artwork keeps upstream license")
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

fn provenance_row(key: &'static str, value: AnyElement) -> AnyElement {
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
    let entries: [(&'static str, bool); 4] = [
        (
            if facts.commercial {
                "Commercial"
            } else {
                "Non-commercial"
            },
            !facts.commercial,
        ),
        (
            if facts.editable {
                "Editable"
            } else {
                "No-Derivatives"
            },
            !facts.editable,
        ),
        (
            if facts.copyleft {
                "Copyleft / SA"
            } else {
                "No copyleft"
            },
            facts.copyleft,
        ),
        (
            if facts.attribution {
                "Attribution"
            } else {
                "Public domain"
            },
            false,
        ),
    ];

    let mut row = view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(5.0));
    for (index, (title, caution)) in entries.into_iter().enumerate() {
        if index > 0 {
            row = row.child(
                text("·")
                    .font_family(theme::sans())
                    .text_size(px(12.0))
                    .line_height(px(17.0))
                    .text_color(theme::quiet()),
            );
        }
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
                    theme::accent_ink()
                } else {
                    theme::ink()
                }),
        );
    }
    row.into_element()
}

fn size_control(state: SiteState) -> AnyElement {
    let mut tabs = ui::segmented_tabs();
    for size in [16, 24, 32, 48, 64] {
        tabs = tabs.child(
            ui::option_tab(size.to_string())
                .selected(move || state.size.get() == size)
                .on_press(move |_: &()| state.set_size(size))
                .accessibility_label(format!("Preview at {size} points")),
        );
    }
    view()
        .gap(px(6.0))
        .child(ui::field_label("Size"))
        .child(tabs)
        .into_element()
}

fn stroke_control(state: SiteState) -> AnyElement {
    let mut tabs = ui::segmented_tabs();
    for (width, title) in [(1.5_f32, "1.5"), (2.0, "2.0"), (2.5, "2.5")] {
        tabs = tabs.child(
            ui::option_tab(title)
                .selected(move || (state.stroke_width.get() - width).abs() < 0.01)
                .on_press(move |_: &()| state.set_stroke_width(width))
                .accessibility_label(format!("Stroke width {title}")),
        );
    }
    view()
        .gap(px(6.0))
        .child(ui::field_label("Stroke weight"))
        .child(tabs)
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
                accent.name,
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
        .tooltip(ui::text_tooltip("Open color picker", Placement::Top))
        .child(
            view()
                .test_id("custom-color-trigger")
                .h(px(36.0))
                .px(px(10.0))
                .flex_row()
                .items_center()
                .gap(px(7.0))
                .rounded(px(ui::RADIUS_MD))
                .border_1()
                .border_color(move || {
                    if state.ink_color.get().is_some_and(|c| c.preset().is_none()) {
                        theme::primary()
                    } else {
                        theme::line()
                    }
                })
                .bg(move || {
                    if state.ink_color.get().is_some_and(|c| c.preset().is_none()) {
                        theme::accent_soft()
                    } else {
                        theme::sheet()
                    }
                })
                .cursor_pointer()
                .hover(|s| s.bg(theme::raised()))
                .active(|s| s.opacity(0.84))
                .label("Open custom color picker")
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
                    text("Pick")
                        .font_family(theme::sans())
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .text_color(theme::ink()),
                ),
        );

    let picker_popover = nsh_base::popover()
        .placement(Placement::Left)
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
                                .accessibility_label("Saturation and brightness")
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
                                .accessibility_label("Hue")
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
                                        .placeholder("#2563eb or rgb()")
                                        .accessibility_label("Color value")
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
        .h(px(36.0))
        .px(px(10.0))
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .rounded(px(ui::RADIUS_MD))
        .border_1()
        .border_color(theme::line())
        .bg(theme::sheet())
        .focus_within(|s| {
            s.outline(px(2.0))
                .outline_color(theme::primary())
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
                        state.ink_color.get().map_or_else(String::new, InkColor::hex)
                    })
                })
                .placeholder("Original")
                .placeholder_color(move || color(theme::quiet()))
                .caret_color(move || color(theme::primary()))
                .label("Custom hex color")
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
                .child(ui::field_label("Ink color"))
                .child(
                    text(move || match state.ink_color.get() {
                        Some(c) => format!("{}  {}", c.name(), c.hex()),
                        None => "Original  default".to_owned(),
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
    let mut tabs = ui::segmented_tabs();
    for variant in [KubaiVariant::Color, KubaiVariant::Soft] {
        tabs = tabs.child(
            ui::option_tab(variant.label())
                .selected(move || state.variant.get() == variant)
                .on_press(move |_: &()| state.set_variant(variant)),
        );
    }
    view()
        .gap(px(6.0))
        .child(ui::field_label("Palette style"))
        .child(tabs)
        .into_element()
}

fn line_variant_control(state: SiteState) -> AnyElement {
    let mut tabs = ui::segmented_tabs();
    for variant in KubaiLineVariant::ALL {
        tabs = tabs.child(
            ui::option_tab(variant.label())
                .selected(move || state.line_variant.get() == variant)
                .on_press(move |_: &()| state.set_line_variant(variant)),
        );
    }
    view()
        .gap(px(6.0))
        .child(ui::field_label("Line style"))
        .child(tabs)
        .into_element()
}

fn motion_control(
    state: SiteState,
    anim_spec: Memo<Option<AnimationSpec>>,
    frame_count: Memo<usize>,
    exports_playback: bool,
) -> AnyElement {
    let mut behavior_tabs = ui::segmented_tabs();
    for (on, name) in [(false, "Static"), (true, "Animation")] {
        behavior_tabs = behavior_tabs.child(
            ui::option_tab(name)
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
    let range_clipped = computed(move || {
        state.start_frame.get() > 0.001 || state.end_frame.get() < 0.999
    });

    view()
        .w_full()
        .gap(px(12.0))
        .child(
            view()
                .gap(px(6.0))
                .child(ui::field_label("Behavior"))
                .child(behavior_tabs),
        )
        .child(when(
            move || state.motion.get(),
            move || {
                let repeat_tabs = ui::segmented_tabs()
                    .test_id("repeat-mode-control")
                    .child(
                        ui::option_tab("Trigger")
                            .selected(move || !effective_loops.get())
                            .on_press(move |_: &()| state.set_repeat_mode(RepeatMode::Once))
                            .accessibility_label("Trigger playback once"),
                    )
                    .child(
                        ui::option_tab("Loop")
                            .selected(move || effective_loops.get())
                            .on_press(move |_: &()| state.set_repeat_mode(RepeatMode::Loop))
                            .accessibility_label("Loop playback continuously"),
                    );

                let mut speed_tabs = ui::segmented_tabs().test_id("speed-control");
                for (rate, label) in [
                    (0.5_f32, "0.5×"),
                    (1.0_f32, "1×"),
                    (1.5_f32, "1.5×"),
                    (2.0_f32, "2×"),
                ] {
                    speed_tabs = speed_tabs.child(
                        ui::option_tab(label)
                            .selected(move || (state.speed.get() - rate).abs() < 0.05)
                            .on_press(move |_: &()| state.set_speed(rate))
                            .accessibility_label(format!("Playback speed {label}")),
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
                            .child(ui::field_label("Frame range"))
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
                                            ui::small_action("Reset")
                                                .test_id("frame-range-reset")
                                                .on_press(move |_: &()| {
                                                    state.set_frame_range(0.0, 1.0, None)
                                                })
                                        },
                                    )),
                            ),
                    )
                    .child(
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
                            .start_accessibility_label("Animation start frame")
                            .accessibility_label("Animation end frame")
                            .track_style(|s| s.h(px(22.0)).justify_center())
                            .indicator_style(|s| s.h(px(4.0)).rounded_full().bg(theme::line()))
                            .range_style(|s| s.rounded_full().bg(theme::primary()))
                            .thumb_style(|s| {
                                s.size(px(14.0))
                                    .rounded_full()
                                    .border_2()
                                    .border_color(theme::primary())
                                    .bg(theme::sheet())
                            })
                            .on_change(move |val: &SliderValue| {
                                let max_idx = last_frame.get().max(1);
                                let (prev_lo, prev_hi) = state
                                    .playback_options()
                                    .frame_bounds(max_idx + 1);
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
                    );

                view()
                    .w_full()
                    .gap(px(12.0))
                    .child(
                        view()
                            .gap(px(6.0))
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .child(ui::field_label("Playback"))
                                    .when(!exports_playback, |v| {
                                        v.child(
                                            text("Preview only")
                                                .font_family(theme::sans())
                                                .text_size(px(11.0))
                                                .text_color(theme::quiet()),
                                        )
                                    }),
                            )
                            .child(repeat_tabs),
                    )
                    .child(
                        view()
                            .gap(px(6.0))
                            .child(ui::field_label("Speed"))
                            .child(speed_tabs),
                    )
                    .child(frame_range_control)
            },
        ))
        .into_element()
}
