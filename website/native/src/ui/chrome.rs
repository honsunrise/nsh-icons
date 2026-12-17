//! Single global search bar, category filter, and cross-set match switcher above the grid.
use super::components as ui;
use crate::{model, state::SiteState, theme};
use nsh_base::{SelectItem, SelectValue};
use nsh_core::prelude::*;

const MAX_QUICK_SET_CHIPS: usize = 12;

pub fn filters(state: SiteState, search_ref: ElementRef) -> AnyElement {
    let has_query = computed(move || !state.query.with(|q| q.trim().is_empty()));
    view()
        .w_full()
        .flex_shrink_0()
        .flex_col()
        .gap(px(10.0))
        .pb(px(16.0))
        .child(
            view()
                .test_id("filters")
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(10.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(180.0))
                        .child(ui::search_field(
                            state.query,
                            move |query| state.set_query(query),
                            search_ref,
                        )),
                )
                .child(category_field(state))
                .child(
                    view()
                        .h(px(44.0))
                        .px(px(12.0))
                        .rounded(px(ui::RADIUS_MD))
                        .bg(theme::raised())
                        .items_center()
                        .justify_center()
                        .child(
                            text(move || {
                                let shown = state.filtered.with(Vec::len);
                                let display = if shown == 0 && state.loading.get().is_some() {
                                    state.library.get().count()
                                } else {
                                    shown
                                };
                                format!("{} icons", model::count(display))
                            })
                            .test_id("result-count")
                            .font_family(theme::mono())
                            .tabular_nums()
                            .text_size(px(12.0))
                            .line_height(px(18.0))
                            .text_color(theme::quiet()),
                        ),
                ),
        )
        .child(when(
            move || has_query.get(),
            move || matching_sets_bar(state),
        ))
        .into_element()
}

fn matching_sets_bar(state: SiteState) -> AnyElement {
    view()
        .test_id("search-sets-bar")
        .w_full()
        .child(dynamic(move || {
            let matches = state.search_set_matches.get();
            if matches.is_empty() {
                if state.global_search_failed.get() {
                    return view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            text("Cross-set search index failed to load.")
                                .font_family(theme::sans())
                                .text_size(px(12.0))
                                .line_height(px(18.0))
                                .text_color(theme::quiet()),
                        )
                        .child(
                            ui::small_action("Retry")
                                .test_id("retry-global-search")
                                .on_press(move |_: &()| state.retry_global_search()),
                        )
                        .into_element();
                }
                if state.global_search_loading.get() {
                    return text("Searching across all 267 icon sets…")
                        .font_family(theme::sans())
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(theme::quiet())
                        .into_element();
                }
                return view().into_element();
            }
            let total_sets = matches.len();
            let active_lib = state.loading.get().unwrap_or_else(|| state.library.get());
            let mut featured = Vec::with_capacity(MAX_QUICK_SET_CHIPS);
            if let Some(active_entry) = matches.iter().copied().find(|m| m.library == active_lib) {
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
            let mut row = view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.0));
            for entry in featured {
                let library = entry.library;
                let selected = active_lib == library;
                let badge = match entry.icon_matches {
                    Some(n) if n > 0 => model::count(n),
                    Some(_) => "Set".to_owned(),
                    None => "…".to_owned(),
                };
                let chip_id = format!("search-set-chip-{}", library.key());
                row = row.child(
                    nsh_base::button()
                        .test_id(chip_id.as_str())
                        .selected(selected)
                        .h(px(28.0))
                        .px(px(10.0))
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .rounded(px(ui::RADIUS_SM))
                        .border_1()
                        .border_color(if selected {
                            theme::primary()
                        } else {
                            theme::line()
                        })
                        .bg(if selected {
                            theme::accent_soft()
                        } else {
                            theme::sheet()
                        })
                        .hover(|s| s.bg(theme::raised()))
                        .active(|s| s.opacity(0.84))
                        .accessibility_label(format!(
                            "Switch search results to {} ({badge})",
                            library.name()
                        ))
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
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_size(px(12.0))
                                .line_height(px(16.0))
                                .number_of_lines(1)
                                .text_color(if selected {
                                    theme::accent_ink()
                                } else {
                                    theme::ink()
                                }),
                        )
                        .child(
                            text(badge)
                                .font_family(theme::mono())
                                .tabular_nums()
                                .text_size(px(11.0))
                                .line_height(px(15.0))
                                .text_color(if selected {
                                    theme::accent_ink()
                                } else {
                                    theme::quiet()
                                }),
                        ),
                );
            }
            if total_sets > MAX_QUICK_SET_CHIPS {
                row = row.child(
                    text(format!("+{} more sets", total_sets - MAX_QUICK_SET_CHIPS))
                        .px(px(4.0))
                        .font_family(theme::sans())
                        .text_size(px(11.0))
                        .line_height(px(16.0))
                        .text_color(theme::quiet()),
                );
            }
            row.into_element()
        }))
        .into_element()
}

fn category_field(state: SiteState) -> AnyElement {
    ui::select("category-select", move || {
        state
            .category
            .get()
            .as_deref()
            .map(model::category_label)
            .unwrap_or_else(|| "All categories".into())
    })
    .items(move || {
        let _rev = state.store.index_rev.get();
        let mut items = vec![SelectItem::new("all", "All categories")];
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
    .search_placeholder("Filter categories…")
    .search_accessibility_label("Filter categories")
    .empty(ui::select_empty_state("No matching categories"))
    .accessibility_label("Category")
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
