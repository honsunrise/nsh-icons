//! Seamless 56px top bar with centered spotlight search and ghost controls,
//! fixed-38px single-row cross-set switcher, and borderless category filter.
use super::{chrome_icons::Lucide, components as ui, content_horizontal_pad};
use crate::{
    i18n, model,
    state::{SiteState, docked_inspector, wide},
    theme,
};
use nsh_base::{SelectItem, SelectValue};
use nsh_core::prelude::*;

const MAX_QUICK_SET_CHIPS: usize = 12;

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
                || i18n::tr("nav.icon_sets"),
                Placement::Bottom,
            ))
            .child(
                ui::icon_button_reactive(Lucide::Menu, || i18n::tr("nav.open_icon_sets"))
                    .test_id("open-icon-sets")
                    .w(px(32.0))
                    .h(px(32.0))
                    .rounded(px(ui::RADIUS_MD))
                    .on_press(move |_: &()| navigation_open.set(true)),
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
            move || has_query.get(),
            move || matching_sets_bar(state),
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

fn matching_sets_bar(state: SiteState) -> AnyElement {
    view()
        .test_id("search-sets-bar")
        .w_full()
        .h(px(38.0))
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
                .child(dynamic(move || {
                    let _lang = i18n::active_locale();
                    let matches = state.search_set_matches.get();
                    if matches.is_empty() {
                        if state.global_search_failed.get() {
                            return view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    text(i18n::tr("search.index_failed"))
                                        .font_family(theme::sans())
                                        .text_size(px(12.0))
                                        .line_height(px(18.0))
                                        .text_color(theme::quiet()),
                                )
                                .child(
                                    ui::small_action_reactive(|| i18n::tr("search.retry"))
                                        .test_id("retry-global-search")
                                        .on_press(move |_: &()| state.retry_global_search()),
                                )
                                .into_element();
                        }
                        if state.global_search_loading.get() {
                            let count = model::count(model::total_set_count());
                            return text(i18n::tr_args(
                                "search.searching_all",
                                &[("count", &count)],
                            ))
                            .font_family(theme::sans())
                            .text_size(px(12.0))
                            .line_height(px(18.0))
                            .text_color(theme::quiet())
                            .into_element();
                        }
                        return text(i18n::tr("search.no_matching_sets"))
                            .font_family(theme::sans())
                            .text_size(px(12.0))
                            .line_height(px(18.0))
                            .text_color(theme::quiet())
                            .into_element();
                    }
                    let total_sets = matches.len();
                    let active_lib = state.loading.get().unwrap_or_else(|| state.library.get());
                    let mut featured = Vec::with_capacity(MAX_QUICK_SET_CHIPS);
                    if let Some(active_entry) =
                        matches.iter().copied().find(|m| m.library == active_lib)
                    {
                        featured.push(active_entry);
                    }
                    for entry in matches.iter().copied() {
                        if featured.len() >= MAX_QUICK_SET_CHIPS {
                            break;
                        }
                        if !featured.iter().any(|f| f.library == entry.library) {
                            featured.push(entry);
                        }
                    }

                    let mut tabs = view().h_full().flex_row().items_center().gap(px(2.0));
                    for entry in featured {
                        let library = entry.library;
                        let selected = active_lib == library;
                        let badge = match entry.icon_matches {
                            Some(n) if n > 0 => model::count(n),
                            Some(_) => i18n::tr("nav.set_badge"),
                            None => "…".to_owned(),
                        };
                        let chip_id = format!("search-set-chip-{}", library.key());
                        let a11y = i18n::tr_args(
                            "search.switch_set_a11y",
                            &[("name", &library.name()), ("badge", &badge)],
                        );
                        tabs = tabs.child(
                            nsh_base::button()
                                .test_id(chip_id.as_str())
                                .selected(selected)
                                .relative()
                                .h_full()
                                .flex_shrink_0()
                                .px(px(10.0))
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .hover(|s| s.bg(theme::raised()))
                                .active(|s| s.opacity(0.82))
                                .accessibility_label(a11y)
                                .on_press(move |_: &()| {
                                    state.set_library_from_search(
                                        library,
                                        entry.icon_matches,
                                        entry.name_matched,
                                    );
                                })
                                .child(
                                    text(library.name())
                                        .font_family(theme::sans())
                                        .font_weight(if selected {
                                            FontWeight::MEDIUM
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .text_size(px(12.0))
                                        .line_height(px(18.0))
                                        .number_of_lines(1)
                                        .text_color(if selected {
                                            theme::ink()
                                        } else {
                                            theme::secondary_ink()
                                        }),
                                )
                                .child(
                                    text(badge)
                                        .font_family(theme::sans())
                                        .tabular_nums()
                                        .text_size(px(11.0))
                                        .line_height(px(16.0))
                                        .text_color(if selected {
                                            theme::secondary_ink()
                                        } else {
                                            theme::quiet()
                                        }),
                                )
                                .when(selected, |v| {
                                    v.child(
                                        view()
                                            .absolute()
                                            .left(px(8.0))
                                            .right(px(8.0))
                                            .bottom_0()
                                            .h(px(2.0))
                                            .rounded(px(1.0))
                                            .bg(theme::ink()),
                                    )
                                }),
                        );
                    }

                    let total_label = model::count(total_sets);
                    view()
                        .w_full()
                        .h_full()
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .child(
                            text(i18n::tr_args(
                                "search.sets_count",
                                &[("count", &total_label)],
                            ))
                            .flex_shrink_0()
                            .font_family(theme::sans())
                            .tabular_nums()
                            .text_size(px(12.0))
                            .line_height(px(18.0))
                            .text_color(theme::quiet()),
                        )
                        .child(
                            view()
                                .w(px(1.0))
                                .h(px(12.0))
                                .flex_shrink_0()
                                .bg(theme::line()),
                        )
                        .child(
                            scroll()
                                .horizontal()
                                .scrollbar(false)
                                .flex_1()
                                .min_w(px(0.0))
                                .h_full()
                                .child(tabs),
                        )
                        .when(state.global_search_failed.get(), |v| {
                            v.child(
                                view()
                                    .flex_shrink_0()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        text(i18n::tr("nav.status.global_unavailable"))
                                            .font_family(theme::sans())
                                            .text_size(px(11.0))
                                            .line_height(px(16.0))
                                            .text_color(theme::quiet()),
                                    )
                                    .child(
                                        ui::small_action_reactive(|| i18n::tr("search.retry"))
                                            .test_id("retry-global-search")
                                            .on_press(move |_: &()| state.retry_global_search()),
                                    ),
                            )
                        })
                        .into_element()
                })),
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
