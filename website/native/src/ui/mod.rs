//! Monochrome Studio icon workbench: slim 232px navigation rail, seamless 56px
//! centered search header, spacious editorial masthead, borderless 9-column gallery,
//! and 384px monochrome specimen inspector.

mod catalog_flow;
mod chrome;
mod chrome_icons;
mod components;
mod detail;
mod dock;
mod grid;
mod license;
mod semantic;
mod semantic_demo;
mod sidebar;
mod thumbnails;

use crate::{
    i18n, model,
    state::{LicenseSheetMode, SiteState, docked_inspector, docked_inspector_width, wide},
    store::CollectionKind,
    theme,
};
use chrome_icons::Lucide;
use nsh_base::SliderValue;
use nsh_core::prelude::*;
use nsh_icons_kubai::line::{LinePreset, LineShape};
use std::{cell::RefCell, rc::Rc};

const SIDEBAR_WIDTH: f32 = 232.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum MastheadMode {
    Standard,
    Compact,
    Narrow,
}

fn gallery_width() -> f32 {
    window().width.0 - if wide() { SIDEBAR_WIDTH } else { 0.0 }
}

pub fn content_horizontal_pad(_state: SiteState) -> f32 {
    if wide() { 32.0 } else { 16.0 }
}

pub fn workbench(state: SiteState) -> AnyElement {
    let navigation_open = signal(false);
    let global_search = element_ref();
    let thumbnails = Rc::new(RefCell::new(thumbnails::Thumbnails::default()));
    let semantic_cache = Rc::new(RefCell::new(semantic::SemanticGlyphCache::default()));
    effect(move || {
        if wide() && navigation_open.get_untracked() {
            navigation_open.set(false);
        }
    });
    on_key_with(
        "/",
        KeyOptions {
            when: nsh_core::keymap::When::NotEditing,
            ..KeyOptions::default()
        },
        move |_| {
            let modal_inspector = state.inspect.get_untracked() && !docked_inspector();
            if modal_inspector || state.license_sheet.get_untracked() != LicenseSheetMode::Closed {
                return;
            }
            if navigation_open.get_untracked() {
                navigation_open.set(false);
            }
            global_search.focus();
        },
    );
    effect(move || {
        let active = state.inspect.get() && state.license_sheet.get() == LicenseSheetMode::Closed;
        if !active {
            return;
        }
        on_key_with(
            "left",
            KeyOptions {
                when: nsh_core::keymap::When::NotEditing,
                repeat: true,
                ..KeyOptions::default()
            },
            move |_| state.step_selection(-1),
        );
        on_key_with(
            "right",
            KeyOptions {
                when: nsh_core::keymap::When::NotEditing,
                repeat: true,
                ..KeyOptions::default()
            },
            move |_| state.step_selection(1),
        );
    });
    effect(move || {
        let active = state.inspect.get()
            && state.license_sheet.get() == LicenseSheetMode::Closed
            && docked_inspector();
        if !active {
            return;
        }
        on_key_with(
            "escape",
            KeyOptions {
                when: nsh_core::keymap::When::NotEditing,
                ..KeyOptions::default()
            },
            move |_| state.browse(),
        );
    });
    let dock = dock::Dock::new(state.inspect);

    view()
        .test_id("workbench")
        .font_smoothing(nsh_core::FontSmoothing::Antialiased)
        .font_feature_settings(theme::type_scale::SANS_FEATURES)
        .relative()
        .size_full()
        .bg(theme::background())
        .flex_row()
        .child(when(wide, move || {
            view()
                .test_id("set-sidebar")
                .w(px(SIDEBAR_WIDTH))
                .h_full()
                .flex_shrink_0()
                .bg(theme::sidebar())
                .border_e(px(1.0))
                .border_e_color(theme::line())
                .child(sidebar::panel(state, navigation_open, false))
        }))
        .child(
            view()
                .test_id("catalog-main")
                .flex_1()
                .min_w(px(0.0))
                .min_h(px(0.0))
                .h_full()
                .flex_col()
                .child(chrome::global_bar(
                    state,
                    navigation_open,
                    global_search,
                    dock,
                ))
                .child(view().flex_1().min_h(px(0.0)).w_full().flex_col().child({
                    let semantic_mounted = signal(state.semantic_open.get_untracked());
                    let workbench_owner = Owner::current();
                    effect(move || {
                        if state.semantic_open.get() && !semantic_mounted.get_untracked() {
                            // Yield 1 frame on first visit so hiding Gallery and
                            // mounting Standard Icons never stack on the same click frame.
                            workbench_owner.run(|| {
                                request_animation_frame(move |_| {
                                    if workbench_owner.is_live()
                                        && state.semantic_open.get_untracked()
                                        && !semantic_mounted.get_untracked()
                                    {
                                        let _ = semantic_mounted.try_set(true);
                                    }
                                });
                            });
                        }
                    });
                    let thumbnails = Rc::clone(&thumbnails);
                    let semantic_cache = Rc::clone(&semantic_cache);
                    view()
                        .w_full()
                        .flex_1()
                        .min_h(px(0.0))
                        .flex_col()
                        .child(
                            view()
                                .w_full()
                                .flex_1()
                                .min_h(px(0.0))
                                .flex_col()
                                .style_with(move |s| {
                                    if state.semantic_open.get() {
                                        s.hidden()
                                    } else {
                                        s
                                    }
                                })
                                .child(masthead(state, dock))
                                .child(grid::grid(state, Rc::clone(&thumbnails), dock)),
                        )
                        .child(when(
                            move || semantic_mounted.get(),
                            move || {
                                view()
                                    .w_full()
                                    .flex_1()
                                    .min_h(px(0.0))
                                    .flex_col()
                                    .style_with(move |s| {
                                        if state.semantic_open.get() {
                                            s
                                        } else {
                                            s.hidden()
                                        }
                                    })
                                    .child(semantic::panel(state, Rc::clone(&semantic_cache)))
                            },
                        ))
                })),
        )
        .child(view().flex_shrink_0().w(move || {
            px(if dock.open_layout.get() {
                docked_inspector_width()
            } else {
                0.0
            })
        }))
        .child(when(docked_inspector, move || {
            view()
                .test_id("inspector-dock-shell")
                .absolute()
                .end(px(0.0))
                .top(px(0.0))
                .h_full()
                .w(move || px(docked_inspector_width()))
                .bind_translate_x(&dock.translation)
                .overflow_hidden()
                .child(when(
                    move || dock.mounted.get(),
                    move || {
                        view()
                            .test_id("inspector-dock")
                            .w(move || px(docked_inspector_width()))
                            .h_full()
                            .flex_col()
                            .bg(theme::sheet())
                            .border_s(px(1.0))
                            .border_s_color(theme::line())
                            .flex_shrink_0()
                            .child(detail::detail(state, dock.moving))
                    },
                ))
        }))
        .child(when(
            move || !wide(),
            move || {
                components::set_sheet()
                    .open(move || navigation_open.get() && !wide())
                    .on_open_change(move |event: &nsh_base::SheetEvent| {
                        if let nsh_base::SheetEvent::OpenChange(false, _) = event {
                            navigation_open.set(false);
                        }
                    })
                    .child(dynamic(move || {
                        sidebar::panel(state, navigation_open, true)
                    }))
            },
        ))
        .child(when(
            move || !docked_inspector(),
            move || {
                components::inspector()
                    .open(move || {
                        state.inspect.get()
                            && !docked_inspector()
                            && state.license_sheet.get() == LicenseSheetMode::Closed
                    })
                    .on_open_change(move |event: &nsh_base::SheetEvent| {
                        if let nsh_base::SheetEvent::OpenChange(false, _) = event {
                            state.browse();
                        }
                    })
                    .child(dynamic(move || detail::detail(state, dock.moving)))
            },
        ))
        .child(
            components::inspector()
                .open(move || state.license_sheet.get() != LicenseSheetMode::Closed)
                .on_open_change(move |event: &nsh_base::SheetEvent| {
                    if let nsh_base::SheetEvent::OpenChange(false, _) = event {
                        state.close_license();
                    }
                })
                .child(dynamic(move || license::sheet_content(state))),
        )
        .child(components::toast_layer(state))
        .into_element()
}

fn masthead_metadata(state: SiteState, mode: MastheadMode) -> AnyElement {
    dynamic(move || {
        let _lang = i18n::active_locale();
        let library = state.loading.get().unwrap_or_else(|| state.library.get());
        let tier_label = library.license_tier().localized_label();
        let license_hint = i18n::tr_args("masthead.license_hint", &[("tier", &tier_label)]);
        let gap = if mode == MastheadMode::Standard {
            14.0
        } else {
            10.0
        };

        let mut row = view()
            .flex_row()
            .items_center()
            .gap(px(gap))
            .min_w(px(0.0))
            .child(match model::author_url(library) {
                Some(url) => components::author_inline_link(model::author(library), url),
                None => text(model::author(library))
                    .font_family(theme::sans())
                    .text_size(px(12.0))
                    .line_height(px(18.0))
                    .number_of_lines(1)
                    .text_color(theme::secondary_ink())
                    .into_element(),
            })
            .child(components::license_inline_button(
                library.license_badge(),
                license_hint,
                move |_: &()| state.open_license(library),
            ));

        if !library.upstream_source().is_empty() {
            let full_label = library.upstream_source_label();
            let shown_label = i18n::tr("masthead.source_short");
            row = row.child(components::source_inline_link(
                shown_label,
                full_label,
                library.upstream_source(),
            ));
        }

        if library.is_animated_set() {
            let anim_text = if library.animated_count() >= library.count() {
                i18n::tr("masthead.animated_all")
            } else {
                let count = model::count(library.animated_count());
                i18n::tr_args("masthead.animated_count", &[("count", &count)])
            };
            row = row.child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .child(components::glyph(Lucide::Play, 11.0, theme::quiet))
                    .child(
                        text(anim_text)
                            .font_family(theme::sans())
                            .text_size(px(12.0))
                            .line_height(px(18.0))
                            .number_of_lines(1)
                            .text_color(theme::secondary_ink()),
                    ),
            );
        }

        row.into_element()
    })
    .into_element()
}

fn masthead_title_row(state: SiteState, mode: MastheadMode, dock: dock::Dock) -> AnyElement {
    let (title_size, title_leading, title_tracking) = match mode {
        MastheadMode::Standard => (30.0, 34.0, theme::type_scale::DISPLAY_TRACKING),
        MastheadMode::Compact => (26.0, 30.0, -0.5),
        MastheadMode::Narrow => (24.0, 28.0, theme::type_scale::TITLE_TRACKING),
    };
    view()
        .w_full()
        .h(px(36.0))
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .bind_translate_x(&dock.header_left_x)
                .child(dynamic(move || {
                    let library = state.loading.get().unwrap_or_else(|| state.library.get());
                    let version = library.version();
                    let mut identity = view()
                        .w_full()
                        .min_w(px(0.0))
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .tooltip(components::text_tooltip(
                            format!("{} — {}", library.name(), library.crate_name()),
                            Placement::Bottom,
                        ))
                        .child(
                            text(library.name())
                                .role(AccessibilityRole::Header)
                                .min_w(px(0.0))
                                .number_of_lines(1)
                                .font_family(theme::sans())
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(title_size))
                                .line_height(px(title_leading))
                                .letter_spacing(px(title_tracking))
                                .text_color(theme::ink()),
                        );
                    if !version.is_empty() {
                        identity = identity.child(
                            text(format!("v{version}"))
                                .flex_shrink_0()
                                .pt(px(5.0))
                                .font_family(theme::mono())
                                .tabular_nums()
                                .text_size(px(11.5))
                                .line_height(px(16.0))
                                .text_color(theme::quiet()),
                        );
                    }
                    identity.into_element()
                })),
        )
        .child(
            view()
                .flex_shrink_0()
                .bind_translate_x(&dock.header_right_x)
                .child(components::install_pill(
                    state,
                    mode == MastheadMode::Narrow,
                )),
        )
        .into_element()
}

fn masthead(state: SiteState, dock: dock::Dock) -> AnyElement {
    let mode = computed(move || {
        // Choose a header that fits both endpoints so the grid keeps its vertical origin.
        let dock = if docked_inspector() {
            docked_inspector_width()
        } else {
            0.0
        };
        let w = gallery_width() - dock - 2.0 * content_horizontal_pad(state);
        if w >= 780.0 {
            MastheadMode::Standard
        } else if w >= 560.0 {
            MastheadMode::Compact
        } else {
            MastheadMode::Narrow
        }
    });
    view()
        .w_full()
        .flex_shrink_0()
        .flex_col()
        .items_center()
        .px(move || px(content_horizontal_pad(state)))
        .child(
            view()
                .test_id("set-masthead")
                .w_full()
                .max_w(px(1440.0))
                .child(dynamic(move || {
                    let current_mode = mode.get();
                    match current_mode {
                        MastheadMode::Standard | MastheadMode::Compact => view()
                            .w_full()
                            .flex_col()
                            .pt(px(12.0))
                            .pb(px(16.0))
                            .gap(px(6.0))
                            .child(masthead_title_row(state, current_mode, dock))
                            .child(
                                view()
                                    .w_full()
                                    .h(px(30.0))
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(12.0))
                                    .child(
                                        view()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .bind_translate_x(&dock.header_left_x)
                                            .child(masthead_metadata(state, current_mode)),
                                    )
                                    .child(
                                        view()
                                            .flex_shrink_0()
                                            .bind_translate_x(&dock.header_right_x)
                                            .child(chrome::set_controls(state)),
                                    ),
                            )
                            .child(
                                view()
                                    .w_full()
                                    .bind_translate_x(&dock.header_left_x)
                                    .child(masthead_kubai_controls(state, false)),
                            )
                            .into_element(),
                        MastheadMode::Narrow => view()
                            .w_full()
                            .flex_col()
                            .pt(px(10.0))
                            .pb(px(14.0))
                            .gap(px(6.0))
                            .child(masthead_title_row(state, MastheadMode::Narrow, dock))
                            .child(
                                view()
                                    .w_full()
                                    .bind_translate_x(&dock.header_left_x)
                                    .child(masthead_metadata(state, MastheadMode::Narrow)),
                            )
                            .child(
                                view()
                                    .w_full()
                                    .pt(px(2.0))
                                    .bind_translate_x(&dock.header_left_x)
                                    .child(chrome::set_controls_split(state)),
                            )
                            .child(
                                view()
                                    .w_full()
                                    .bind_translate_x(&dock.header_left_x)
                                    .child(masthead_kubai_controls(state, true)),
                            )
                            .into_element(),
                    }
                })),
        )
        .into_element()
}

fn masthead_kubai_controls(state: SiteState, stacked: bool) -> AnyElement {
    let active_bar = computed(move || {
        match state
            .loading
            .get()
            .unwrap_or_else(|| state.library.get())
            .kind()
        {
            CollectionKind::KubaiLayered => Some(CollectionKind::KubaiLayered),
            CollectionKind::KubaiLine => Some(CollectionKind::KubaiLine),
            CollectionKind::KubaiDuotone | CollectionKind::Publisher => None,
        }
    });
    let bar_owner = Owner::current();
    let layered_mounted = signal(active_bar.get_untracked() == Some(CollectionKind::KubaiLayered));
    let line_mounted = signal(active_bar.get_untracked() == Some(CollectionKind::KubaiLine));
    effect(move || match active_bar.get() {
        Some(CollectionKind::KubaiLayered) => {
            if !layered_mounted.get_untracked() {
                bar_owner.run(|| {
                    request_animation_frame(move |_| {
                        if bar_owner.is_live() && !layered_mounted.get_untracked() {
                            let _ = layered_mounted.try_set(true);
                        }
                    });
                });
            }
        }
        Some(CollectionKind::KubaiLine) => {
            if !line_mounted.get_untracked() {
                bar_owner.run(|| {
                    request_animation_frame(move |_| {
                        if bar_owner.is_live() && !line_mounted.get_untracked() {
                            let _ = line_mounted.try_set(true);
                        }
                    });
                });
            }
        }
        _ => {}
    });

    view()
        .w_full()
        .child(when(
            move || layered_mounted.get(),
            move || {
                view()
                    .w_full()
                    .style_with(move |s| {
                        if active_bar.get() == Some(CollectionKind::KubaiLayered) {
                            s
                        } else {
                            s.hidden()
                        }
                    })
                    .child(kubai_layered_masthead_bar(state))
            },
        ))
        .child(when(
            move || line_mounted.get(),
            move || {
                view()
                    .w_full()
                    .style_with(move |s| {
                        if active_bar.get() == Some(CollectionKind::KubaiLine) {
                            s
                        } else {
                            s.hidden()
                        }
                    })
                    .child(kubai_line_masthead_bar(state, stacked))
            },
        ))
        .into_element()
}

fn kubai_layered_masthead_bar(state: SiteState) -> AnyElement {
    let mut variant_tabs = components::compact_segmented_tabs();
    for (variant, tid) in [
        (crate::model::KubaiVariant::Color, "masthead-kubai-color"),
        (crate::model::KubaiVariant::Soft, "masthead-kubai-soft"),
    ] {
        variant_tabs = variant_tabs.child(
            components::compact_option_tab_reactive(move || variant.localized_label())
                .test_id(tid)
                .selected(move || state.variant.get() == variant)
                .on_press(move |_: &()| state.set_variant(variant)),
        );
    }

    view()
        .test_id("masthead-kubai-style-bar")
        .w_full()
        .pt(px(4.0))
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(10.0))
        .child(components::field_label_reactive(|| {
            i18n::tr("inspector.palette_style")
        }))
        .child(variant_tabs)
        .into_element()
}

fn kubai_line_masthead_bar(state: SiteState, stacked: bool) -> AnyElement {
    let mut variant_tabs = components::compact_segmented_tabs();
    for variant in crate::model::KubaiLineVariant::ALL {
        variant_tabs = variant_tabs.child(
            components::compact_option_tab_reactive(move || variant.localized_label())
                .selected(move || state.line_variant.get() == variant)
                .on_press(move |_: &()| state.set_line_variant(variant)),
        );
    }

    let mut preset_tabs = components::compact_segmented_tabs();
    for (preset, tid) in [
        (LinePreset::Round, "masthead-line-preset-round"),
        (LinePreset::Neutral, "masthead-line-preset-neutral"),
        (LinePreset::Crisp, "masthead-line-preset-crisp"),
        (LinePreset::Sharp, "masthead-line-preset-sharp"),
    ] {
        preset_tabs = preset_tabs.child(
            components::compact_option_tab_reactive(move || model::localized_line_preset(preset))
                .test_id(tid)
                .selected(move || state.line_shape.get().preset() == Some(preset))
                .on_press(move |_: &()| state.set_line_shape_immediate(preset.shape())),
        );
    }

    let slider = nsh_base::slider()
        .test_id("masthead-line-shape-slider")
        .w(if stacked { px(160.0) } else { px(140.0) })
        .min(0.0)
        .max(100.0)
        .step(1.0)
        .value(move || {
            let s = state.line_shape.get();
            let v = s.slider_point().map(f64::from).unwrap_or_else(|| {
                f64::from((1.0 - s.corner) * 100.0)
                    .round()
                    .clamp(0.0, 100.0)
            });
            Some(SliderValue::Single(v))
        })
        .accessibility_label(move || SharedString::from(i18n::tr("inspector.shape_slider_a11y")))
        .track_style(|s| s.h(px(20.0)).justify_center())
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
            state.set_line_shape(LineShape::from_slider(val.start().round() as f32));
        });

    view()
        .test_id("masthead-line-style-bar")
        .w_full()
        .pt(px(4.0))
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(10.0))
        .child(
            view()
                .min_w(px(0.0))
                .max_w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(components::field_label_reactive(|| {
                    i18n::tr("inspector.line_style")
                }))
                .child(variant_tabs),
        )
        .child(when(
            move || !stacked && gallery_width() >= 820.0,
            || view().w(px(1.0)).h(px(16.0)).bg(theme::line()),
        ))
        .child(
            view()
                .min_w(px(0.0))
                .max_w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(components::field_label_reactive(|| {
                    i18n::tr("inspector.style_engine")
                }))
                .child(preset_tabs)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(view().px(px(5.5)).child(slider))
                        .child(
                            text(move || model::format_line_shape_readout(state.line_shape.get()))
                                .font_family(theme::mono())
                                .tabular_nums()
                                .text_size(px(11.0))
                                .line_height(px(15.0))
                                .text_color(theme::quiet()),
                        ),
                ),
        )
        .into_element()
}
