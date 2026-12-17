//! Warm Light Gallery workbench: index rail, editorial collection masthead with
//! live nshm install pill and theme switcher, virtual specimen grid, and inspector Sheet.

mod chrome;
mod chrome_icons;
mod components;
mod detail;
mod grid;
mod license;
mod sidebar;
mod thumbnails;

use crate::{
    model,
    state::{LicenseSheetMode, SiteState, docked_inspector, docked_inspector_width, wide},
    theme,
};
use nsh_core::prelude::*;

pub fn workbench(state: SiteState) -> AnyElement {
    let navigation_open = signal(false);
    let global_search = element_ref();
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
            if modal_inspector
                || state.license_sheet.get_untracked() != LicenseSheetMode::Closed
            {
                return;
            }
            if navigation_open.get_untracked() {
                navigation_open.set(false);
            }
            global_search.focus();
        },
    );
    effect(move || {
        let active =
            state.inspect.get() && state.license_sheet.get() == LicenseSheetMode::Closed;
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
                .w(px(276.0))
                .h_full()
                .flex_shrink_0()
                .p(px(20.0))
                .border_r_1()
                .border_color(theme::line())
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
                .items_center()
                .px(move || {
                    px(if wide() {
                        if state.inspect.get() && docked_inspector() {
                            24.0
                        } else {
                            36.0
                        }
                    } else {
                        18.0
                    })
                })
                .pt(move || px(if wide() { 28.0 } else { 18.0 }))
                .child(
                    view()
                        .w_full()
                        .max_w(px(1320.0))
                        .flex_1()
                        .min_h(px(0.0))
                        .flex_col()
                        .child(masthead(state, navigation_open))
                        .child(chrome::filters(state, global_search))
                        .child(grid::grid(state)),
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
                    .border_l_1()
                    .border_color(theme::line())
                    .child(detail::detail(state))
            },
        ))
        .child(
            components::set_sheet()
                .open(move || navigation_open.get() && !wide())
                .on_open_change(move |event: &nsh_base::SheetEvent| {
                    if let nsh_base::SheetEvent::OpenChange(false, _) = event {
                        navigation_open.set(false);
                    }
                })
                .child(dynamic(move || sidebar::panel(state, navigation_open, true))),
        )
        .child(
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
                .child(dynamic(move || detail::detail(state))),
        )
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

fn masthead(state: SiteState, navigation_open: Signal<bool>) -> AnyElement {
    view()
        .w_full()
        .flex_shrink_0()
        .flex_col()
        .gap(px(12.0))
        .pb(px(22.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(200.0))
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .child(when(
                            move || !wide(),
                            move || {
                                components::action_with_icon(
                                    "Icon sets",
                                    chrome_icons::Lucide::Menu,
                                )
                                .accessibility_label("Open icon sets")
                                .on_press(move |_: &()| navigation_open.set(true))
                            },
                        ))
                        .child(dynamic(move || {
                            let library = state
                                .loading
                                .get()
                                .unwrap_or_else(|| state.library.get());
                            view()
                                .flex_1()
                                .min_w(px(0.0))
                                .tooltip(components::text_tooltip(
                                    format!("{} — {}", library.name(), library.crate_name()),
                                    Placement::Bottom,
                                ))
                                .child(
                                    text(library.name())
                                        .role(AccessibilityRole::Header)
                                        .w_full()
                                        .number_of_lines(1)
                                        .font_family(theme::sans())
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(px(30.0))
                                        .line_height(px(36.0))
                                        .text_color(theme::ink()),
                                )
                                .into_element()
                        })),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(components::install_pill(state))
                        .child(components::theme_toggle()),
                ),
        )
        .child(dynamic(move || {
            let library = state
                .loading
                .get()
                .unwrap_or_else(|| state.library.get());
            let version = library.version();
            let mut row = view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(match model::author_url(library) {
                    Some(url) => components::author_chip_link(model::author(library), url),
                    None => components::meta_chip(
                        format!("By {}", model::author(library)),
                        false,
                    ),
                })
                .child(components::license_chip_button(
                    library.license_badge(),
                    format!(
                        "{} — Click to read full license & obligations",
                        library.license_tier().label()
                    ),
                    move |_: &()| state.open_license(library),
                ));
            if !library.upstream_source().is_empty() {
                row = row.child(components::source_chip_link(
                    library.upstream_source_label(),
                    library.upstream_source(),
                ));
            }
            if !version.is_empty() {
                row = row.child(components::meta_chip(format!("v{version}"), false));
            }
            if library.is_animated_set() {
                row = row.child(components::meta_chip(
                    format!("{} animated", model::count(library.animated_count())),
                    true,
                ));
            }
            row.child(components::meta_chip(
                format!("{} icons", model::count(library.count())),
                false,
            ))
            .into_element()
        }))
        .into_element()
}
