//! Monochrome Studio icon workbench: slim 232px navigation rail, seamless 56px
//! centered search header, spacious editorial masthead, borderless 9-column gallery,
//! and 384px monochrome specimen inspector.

mod chrome;
mod chrome_icons;
mod components;
mod detail;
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum MastheadMode {
    Standard,
    Compact,
    Narrow,
}

pub fn content_horizontal_pad(state: SiteState) -> f32 {
    if wide() {
        if state.inspect.get() && docked_inspector() {
            24.0
        } else {
            32.0
        }
    } else {
        16.0
    }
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
    view()
        .test_id("workbench")
        .relative()
        .size_full()
        .bg(theme::background())
        .flex_row()
        .child(when(wide, move || {
            view()
                .test_id("set-sidebar")
                .w(px(232.0))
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
                .child(chrome::global_bar(state, navigation_open, global_search))
                .child(
                    view()
                        .flex_1()
                        .min_h(px(0.0))
                        .w_full()
                        .flex_col()
                        .items_center()
                        .px(move || px(content_horizontal_pad(state)))
                        .child(
                            view()
                                .w_full()
                                .max_w(px(1440.0))
                                .flex_1()
                                .min_h(px(0.0))
                                .flex_col()
                                .child(dynamic({
                                    let thumbnails = Rc::clone(&thumbnails);
                                    let semantic_cache = Rc::clone(&semantic_cache);
                                    move || {
                                        if state.semantic_open.get() {
                                            semantic::panel(state, Rc::clone(&semantic_cache))
                                        } else {
                                            view()
                                                .w_full()
                                                .flex_1()
                                                .min_h(px(0.0))
                                                .flex_col()
                                                .child(masthead(state))
                                                .child(grid::grid(state, Rc::clone(&thumbnails)))
                                                .into_element()
                                        }
                                    }
                                })),
                        ),
                ),
        )
        .child(when(
            move || state.inspect.get() && docked_inspector(),
            move || {
                view()
                    .test_id("inspector-dock")
                    .w(move || px(docked_inspector_width()))
                    .h_full()
                    .flex_shrink_0()
                    .flex_col()
                    .bg(theme::sheet())
                    .border_s(px(1.0))
                    .border_s_color(theme::line())
                    .child(detail::detail(state))
            },
        ))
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
                    .child(dynamic(move || detail::detail(state)))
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

fn masthead_title_row(state: SiteState, mode: MastheadMode) -> AnyElement {
    let title_size = match mode {
        MastheadMode::Standard => 30.0,
        MastheadMode::Compact => 26.0,
        MastheadMode::Narrow => 24.0,
    };
    view()
        .w_full()
        .h(px(36.0))
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .child(dynamic(move || {
            let library = state.loading.get().unwrap_or_else(|| state.library.get());
            let version = library.version();
            let mut identity = view()
                .flex_1()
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
                        .line_height(px(36.0))
                        .text_color(theme::ink()),
                );
            if !version.is_empty() {
                identity = identity.child(
                    text(format!("v{version}"))
                        .flex_shrink_0()
                        .pt(px(6.0))
                        .font_family(theme::mono())
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(theme::quiet()),
                );
            }
            identity.into_element()
        }))
        .child(components::install_pill(
            state,
            mode == MastheadMode::Narrow,
        ))
        .into_element()
}

fn masthead(state: SiteState) -> AnyElement {
    let measured_width = signal(1120.0_f32);
    let mode = computed(move || {
        let w = measured_width.get();
        if w >= 780.0 {
            MastheadMode::Standard
        } else if w >= 560.0 {
            MastheadMode::Compact
        } else {
            MastheadMode::Narrow
        }
    });
    view()
        .test_id("set-masthead")
        .w_full()
        .flex_shrink_0()
        .on_layout(move |bounds: &Bounds<Points>| {
            let w = bounds.size.width.0;
            if w > 0.0 && (measured_width.get_untracked() - w).abs() > 1.0 {
                measured_width.set(w);
            }
        })
        .child(dynamic(move || {
            let current_mode = mode.get();
            match current_mode {
                MastheadMode::Standard | MastheadMode::Compact => view()
                    .w_full()
                    .flex_col()
                    .pt(px(12.0))
                    .pb(px(16.0))
                    .gap(px(6.0))
                    .child(masthead_title_row(state, current_mode))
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
                                    .child(masthead_metadata(state, current_mode)),
                            )
                            .child(chrome::set_controls(state)),
                    )
                    .child(masthead_kubai_controls(state, false))
                    .into_element(),
                MastheadMode::Narrow => view()
                    .w_full()
                    .flex_col()
                    .pt(px(10.0))
                    .pb(px(14.0))
                    .gap(px(6.0))
                    .child(masthead_title_row(state, MastheadMode::Narrow))
                    .child(masthead_metadata(state, MastheadMode::Narrow))
                    .child(
                        view()
                            .w_full()
                            .pt(px(2.0))
                            .child(chrome::set_controls_split(state)),
                    )
                    .child(masthead_kubai_controls(state, true))
                    .into_element(),
            }
        }))
        .into_element()
}

fn masthead_kubai_controls(state: SiteState, stacked: bool) -> AnyElement {
    let active_bar = computed(move || {
        if state.inspect.get() {
            return None;
        }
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
    dynamic(move || match active_bar.get() {
        Some(CollectionKind::KubaiLayered) => kubai_layered_masthead_bar(state),
        Some(CollectionKind::KubaiLine) => kubai_line_masthead_bar(state, stacked),
        _ => view().into_element(),
    })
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
        .child(components::field_label_reactive(|| {
            i18n::tr("inspector.line_style")
        }))
        .child(variant_tabs)
        .child(view().w(px(1.0)).h(px(16.0)).bg(theme::line()))
        .child(components::field_label_reactive(|| {
            i18n::tr("inspector.style_engine")
        }))
        .child(preset_tabs)
        .child(slider)
        .child(
            text(move || model::format_line_shape_readout(state.line_shape.get()))
                .font_family(theme::mono())
                .tabular_nums()
                .text_size(px(11.0))
                .line_height(px(15.0))
                .text_color(theme::quiet()),
        )
        .into_element()
}
