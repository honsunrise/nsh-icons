//! Seamless 56px top bar with centered spotlight search and ghost controls,
//! narrow-viewport match-count menu pill, and borderless category filter.
use super::{chrome_icons::Lucide, components as ui, content_horizontal_pad};
use crate::{
    i18n, model,
    state::{SiteState, docked_inspector, wide},
    theme,
};
use nsh_base::{SelectItem, SelectValue};
use nsh_core::prelude::*;

/// Seamless top bar on canvas background: single centered 56px row on desktop/tablet,
/// clean two-row stack below 520px so mobile search always has full input width.
pub fn global_bar(
    state: SiteState,
    navigation_open: Signal<bool>,
    search_ref: ElementRef,
) -> AnyElement {
    let has_query = computed(move || !state.query.with(|q| q.trim().is_empty()));
    let stacked_mobile = move || window().width.0 < 520.0;
    let menu_button = move || {
        view()
            .tooltip(ui::text_tooltip_reactive(
                move || {
                    if has_query.get() {
                        let count = model::count(state.search_set_matches.with(Vec::len));
                        format!(
                            "{} · {}",
                            i18n::tr("nav.icon_sets"),
                            i18n::tr_args("search.sets_count", &[("count", &count)])
                        )
                    } else {
                        i18n::tr("nav.icon_sets")
                    }
                },
                Placement::Bottom,
            ))
            .child(
                nsh_base::button()
                    .test_id("open-icon-sets")
                    .h(px(32.0))
                    .rounded(px(ui::RADIUS_MD))
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap(px(6.0))
                    .bg(transparent_black())
                    .hover(|s| s.bg(theme::inset()))
                    .active(|s| s.opacity(0.76))
                    .focus_visible(|s| {
                        s.outline(px(2.0))
                            .outline_color(theme::focus_ring())
                            .outline_offset(px(2.0))
                    })
                    .style_with(move |s| {
                        if has_query.get() {
                            s.px(px(8.0))
                        } else {
                            s.w(px(32.0)).px(px(0.0))
                        }
                    })
                    .accessibility_label(move || {
                        if has_query.get() {
                            let count = model::count(state.search_set_matches.with(Vec::len));
                            SharedString::from(format!(
                                "{} ({})",
                                i18n::tr("nav.open_icon_sets"),
                                i18n::tr_args("search.sets_count", &[("count", &count)])
                            ))
                        } else {
                            SharedString::from(i18n::tr("nav.open_icon_sets"))
                        }
                    })
                    .on_press(move |_: &()| navigation_open.set(true))
                    .child(ui::glyph(Lucide::Menu, 18.0, theme::ink))
                    .child(when(
                        move || has_query.get(),
                        move || {
                            view()
                                .test_id("search-sets-count")
                                .h(px(20.0))
                                .px(px(6.0))
                                .rounded(px(999.0))
                                .bg(theme::inset())
                                .items_center()
                                .justify_center()
                                .child(
                                    text(move || {
                                        if state.global_search_loading.get() {
                                            "…".to_owned()
                                        } else {
                                            model::count(state.search_set_matches.with(Vec::len))
                                        }
                                    })
                                    .font_family(theme::sans())
                                    .font_weight(FontWeight::MEDIUM)
                                    .tabular_nums()
                                    .text_size(px(11.0))
                                    .line_height(px(14.0))
                                    .text_color(theme::secondary_ink()),
                                )
                        },
                    )),
            )
    };
    view()
        .test_id("global-bar")
        .w_full()
        .flex_shrink_0()
        .flex_col()
        .child(
            view()
                .w_full()
                .flex_col()
                .items_center()
                .px(move || px(content_horizontal_pad(state)))
                .child(
                    view()
                        .w_full()
                        .max_w(px(1440.0))
                        .flex_col()
                        .child(
                            view()
                                .w_full()
                                .h(px(56.0))
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(10.0))
                                .child(
                                    view()
                                        .style_with(move |s| {
                                            let balance_spacer = wide()
                                                && (!(state.inspect.get() && docked_inspector())
                                                    || window().width.0 >= 1360.0);
                                            if balance_spacer { s.w(px(180.0)) } else { s }
                                        })
                                        .flex_shrink_0()
                                        .flex_row()
                                        .items_center()
                                        .child(when(move || !wide(), menu_button)),
                                )
                                .child(when(
                                    move || !stacked_mobile(),
                                    move || {
                                        view()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .flex_row()
                                            .justify_center()
                                            .child(
                                                view()
                                                    .w_full()
                                                    .max_w(px(500.0))
                                                    .child(ui::search_field(
                                                        state.query,
                                                        move |query| state.set_query(query),
                                                        search_ref,
                                                    )),
                                            )
                                    },
                                ))
                                .child(
                                    view()
                                        .flex_shrink_0()
                                        .flex_row()
                                        .items_center()
                                        .justify_end()
                                        .gap(px(8.0))
                                        .child(ui::language_toggle())
                                        .child(ui::theme_toggle(state)),
                                ),
                        )
                        .child(when(stacked_mobile, move || {
                            view().w_full().pb(px(10.0)).child(ui::search_field(
                                state.query,
                                move |query| state.set_query(query),
                                search_ref,
                            ))
                        })),
                ),
        )
        .child(when(
            move || has_query.get() && state.global_search_failed.get(),
            move || search_index_error_bar(state),
        ))
        .into_element()
}

fn result_count_label(state: SiteState) -> AnyElement {
    text(move || {
        let shown = state.filtered.with(Vec::len);
        let display = if shown == 0 && state.loading.get().is_some() {
            state.library.get().count()
        } else {
            shown
        };
        let formatted = model::count(display);
        i18n::tr_args("masthead.icon_count", &[("count", &formatted)])
    })
    .test_id("result-count")
    .flex_shrink_0()
    .font_family(theme::sans())
    .tabular_nums()
    .text_size(px(12.0))
    .line_height(px(18.0))
    .text_color(theme::quiet())
    .into_element()
}

/// Active-set quiet count + borderless ghost category dropdown.
pub fn set_controls(state: SiteState) -> AnyElement {
    view()
        .test_id("filters")
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .child(result_count_label(state))
        .child(category_field(state))
        .into_element()
}

/// Narrow-mode split row with count on left and category dropdown on right.
pub fn set_controls_split(state: SiteState) -> AnyElement {
    view()
        .test_id("filters")
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(result_count_label(state))
        .child(category_field(state))
        .into_element()
}

fn search_index_error_bar(state: SiteState) -> AnyElement {
    view()
        .test_id("search-index-error")
        .w_full()
        .h(px(34.0))
        .border_b_1()
        .border_color(theme::line())
        .flex_row()
        .items_center()
        .justify_center()
        .px(move || px(content_horizontal_pad(state)))
        .child(
            view()
                .w_full()
                .max_w(px(1440.0))
                .h_full()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    text(move || i18n::tr("search.index_failed"))
                        .font_family(theme::sans())
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(theme::quiet()),
                )
                .child(
                    ui::small_action_reactive(|| i18n::tr("search.retry"))
                        .test_id("retry-global-search")
                        .on_press(move |_: &()| state.retry_global_search()),
                ),
        )
        .into_element()
}

fn category_field(state: SiteState) -> AnyElement {
    ui::select(
        "category-select",
        move || state.category.get().is_some(),
        move || {
            state
                .category
                .get()
                .as_deref()
                .map(model::category_label)
                .unwrap_or_else(|| i18n::tr("category.all"))
        },
    )
    .items(move || {
        let _rev = state.store.index_rev.get();
        let mut items = vec![SelectItem::new("all", i18n::tr("category.all"))];
        items.extend(
            state
                .library
                .get()
                .categories()
                .into_iter()
                .map(|id| {
                    let label = model::category_label(&id);
                    SelectItem::new(id, label)
                }),
        );
        items
    })
    .value(move || {
        SelectValue::from(
            state
                .category
                .get()
                .unwrap_or_else(|| "all".to_owned()),
        )
    })
    .searchable(move || {
        let _rev = state.store.index_rev.get();
        state.library.get().categories().len() > 8
    })
    .search_placeholder(move || Some(SharedString::from(i18n::tr("category.filter_placeholder"))))
    .search_accessibility_label(move || Some(SharedString::from(i18n::tr("category.filter_a11y"))))
    .empty(ui::select_empty_state(|| i18n::tr("category.empty")))
    .accessibility_label(move || Some(SharedString::from(i18n::tr("category.a11y"))))
    .on_change(move |value: &Option<SharedString>| {
        let category = value.as_deref().and_then(|v| {
            if v == "all" {
                None
            } else {
                Some(v.to_owned())
            }
        });
        state.set_category(category);
    })
    .into_element()
}
