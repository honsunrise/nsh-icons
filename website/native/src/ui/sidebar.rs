//! Gallery index rail: unified icon set catalog and live per-set hit counts
//! driven by the single global search box.
use super::components as ui;
use crate::{
    model::{self, Library, MotionFilter, SetFilter},
    state::{SetMatch, SiteState},
    store::CollectionKind,
    theme,
};
use nsh_base::{SelectItem, SelectValue};
use nsh_core::prelude::*;
use super::chrome_icons::Lucide;
use std::time::Duration;

fn group_heading(title: &'static str) -> AnyElement {
    view()
        .w_full()
        .px(px(10.0))
        .pt(px(14.0))
        .pb(px(6.0))
        .child(
            text(title)
                .font_family(theme::sans())
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(11.0))
                .line_height(px(15.0))
                .text_color(theme::quiet()),
        )
        .into_element()
}

fn library_detail(library: Library) -> String {
    match library.kind() {
        CollectionKind::KubaiLayered => "nsh-icons-kubai · layered".to_owned(),
        CollectionKind::KubaiDuotone => "nsh-icons-kubai/duotone".to_owned(),
        CollectionKind::KubaiLine => "nsh-icons-kubai/line".to_owned(),
        CollectionKind::Publisher => {
            if library.is_animated_set() {
                format!("{} · animated", library.crate_name())
            } else {
                library.crate_name().to_owned()
            }
        }
    }
}

pub fn panel(state: SiteState, open: Signal<bool>, compact: bool) -> AnyElement {
    let list = element_ref();
    let offset = signal(0.0_f32);
    let viewport = signal(0.0_f32);
    let content_height = signal(0.0_f32);
    let has_query = computed(move || !state.query.with(|q| q.trim().is_empty()));
    let browse_sets = computed(move || {
        let filter = state.set_filter.get();
        let motion_filter = state.motion_filter.get();
        Library::browse_order()
            .iter()
            .copied()
            .filter(|library| filter.matches(*library) && motion_filter.matches_library(*library))
            .collect::<Vec<_>>()
    });
    let visible_count = computed(move || {
        if has_query.get() {
            state.search_set_matches.with(Vec::len)
        } else {
            browse_sets.with(Vec::len)
        }
    });
    let more_above = computed(move || visible_count.get() > 0 && offset.get() > 1.0);
    let more_below = computed(move || {
        if visible_count.get() == 0 {
            return false;
        }
        let max = (content_height.get() - viewport.get()).max(0.0);
        offset.get() < max - 1.0
    });
    effect(move || {
        state.query.with(|_| {});
        let _filter = state.set_filter.get();
        let _motion = state.motion_filter.get();
        list.scroll_to(point(px(0.0), px(0.0)), false);
    });
    effect(move || {
        let selected = state.library.get();
        let index = if has_query.get_untracked() {
            state
                .search_set_matches
                .get_untracked()
                .iter()
                .position(|m| m.library == selected)
        } else {
            browse_sets
                .get_untracked()
                .iter()
                .position(|library| *library == selected)
        };
        if let Some(index) = index {
            let center = (viewport.get_untracked() * 0.5 - 24.0).max(0.0);
            let target = (index as f32 * 42.0 - center).max(0.0);
            set_timeout(Duration::from_millis(16), move || {
                list.scroll_to(point(px(0.0), px(target)), false);
            });
        }
    });
    view()
        .test_id("icon-set-navigation")
        .role(AccessibilityRole::Navigation)
        .label("Icon sets")
        .w_full()
        .h_full()
        .min_h(px(0.0))
        .flex_col()
        .gap(px(14.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            image(crate::assets::BRAND_LOGO)
                                .size(px(36.0))
                                .flex_shrink_0(),
                        )
                        .child(
                            view()
                                .gap(px(1.0))
                                .child(
                                    text("nsh-icons")
                                        .font_family(theme::sans())
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(px(15.0))
                                        .line_height(px(19.0))
                                        .text_color(theme::ink()),
                                )
                                .child(
                                    text(format!(
                                        "{} sets, {} icons",
                                        model::count(model::total_set_count()),
                                        model::count(model::total_icon_count())
                                    ))
                                    .font_family(theme::mono())
                                    .tabular_nums()
                                    .text_size(px(11.0))
                                    .line_height(px(15.0))
                                    .text_color(theme::quiet()),
                                ),
                        ),
                )
                .when(compact, |v| {
                    v.child(
                        ui::icon_button(Lucide::X, "Close icon sets")
                            .on_press(move |_: &()| open.set(false)),
                    )
                }),
        )
        .child(motion_filter_tabs(state))
        .child(license_filter(state))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .px(px(2.0))
                .child(
                    text(move || {
                        if has_query.get() {
                            if state.global_search_failed.get() {
                                "Global index unavailable".to_owned()
                            } else if state.global_search_loading.get() {
                                "Searching all sets…".to_owned()
                            } else {
                                format!("{} matching sets", visible_count.get())
                            }
                        } else {
                            match state.motion_filter.get() {
                                MotionFilter::All => format!("{} sets shown", visible_count.get()),
                                MotionFilter::Animated => {
                                    format!("{} sets with animated icons", visible_count.get())
                                }
                                MotionFilter::Static => {
                                    format!("{} sets with static icons", visible_count.get())
                                }
                            }
                        }
                    })
                    .test_id("sidebar-set-count")
                    .font_family(theme::sans())
                    .tabular_nums()
                    .text_size(px(12.0))
                    .text_color(theme::quiet()),
                )
                .child(when(
                    move || {
                        has_query.get()
                            || state.set_filter.get() != SetFilter::All
                            || state.motion_filter.get() != MotionFilter::All
                    },
                    move || {
                        ui::small_action("Reset").on_press(move |_: &()| {
                            if has_query.get_untracked() {
                                state.set_query(String::new());
                            }
                            state.set_filter_mode(SetFilter::All);
                            state.set_motion_filter(MotionFilter::All);
                        })
                    },
                )),
        )
        .child(
            view()
                .relative()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .child(
                    scroll()
                        .test_id("icon-set-list")
                        .element_ref(&list)
                        .flex_1()
                        .min_h(px(0.0))
                        .w_full()
                        .scrollbar(false)
                        .on_layout(move |bounds: &Bounds<Points>| {
                            viewport.set(bounds.size.height.0);
                        })
                        .on_scroll(move |event: &ScrollEvent| {
                            offset.set(event.offset.y.0);
                            viewport.set(event.size.height.0);
                        })
                        .child(dynamic(move || {
                            if has_query.get() {
                                let matches = state.search_set_matches.get();
                                if matches.is_empty() {
                                    return empty_set_results(state);
                                }
                                return search_set_list(state, open, matches, content_height);
                            }
                            let libraries = browse_sets.get();
                            if libraries.is_empty() {
                                return empty_set_results(state);
                            }
                            browse_set_list(state, open, libraries, content_height)
                        })),
                )
                .child(when(
                    move || more_above.get(),
                    move || {
                        view()
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .h(px(28.0))
                            .pointer_events(PointerEvents::None)
                            .bg_linear_to_b()
                            .gradient_from(theme::background())
                            .gradient_to(transparent_black())
                    },
                ))
                .child(when(
                    move || more_below.get(),
                    move || {
                        view()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .h(px(36.0))
                            .pointer_events(PointerEvents::None)
                            .bg_linear_to_b()
                            .gradient_from(transparent_black())
                            .gradient_to(theme::background())
                    },
                )),
        )
        .child(
            view()
                .w_full()
                .flex_shrink_0()
                .gap(px(2.0))
                .pt(px(10.0))
                .border_t_1()
                .border_color(theme::line())
                .child(ui::small_link("GitHub repository", model::REPOSITORY))
                .child(
                    ui::footer_action("License policy & tiers")
                        .test_id("open-license-policy")
                        .on_press(move |_: &()| {
                            open.set(false);
                            state.open_license_policy();
                        }),
                )
                .child(
                    text("Built with Native Shell · Offline catalog")
                        .font_family(theme::sans())
                        .text_size(px(11.0))
                        .line_height(px(22.0))
                        .text_color(theme::quiet()),
                ),
        )
        .into_element()
}

fn browse_set_list(
    state: SiteState,
    open: Signal<bool>,
    libraries: Vec<Library>,
    content_height: Signal<f32>,
) -> AnyElement {
    let mut navigation = ui::set_navigation();
    let has_recommended = libraries.iter().any(|library| library.is_recommended());
    if has_recommended {
        navigation = navigation.child(group_heading("Recommended"));
    }
    let mut rest_started = false;
    let motion_filter = state.motion_filter.get();
    for library in libraries {
        if !library.is_recommended() && !rest_started {
            rest_started = true;
            let heading = if has_recommended {
                "More sets"
            } else {
                "All sets"
            };
            navigation = navigation.child(group_heading(heading));
        }
        let detail = library_detail(library);
        let shown_count = motion_filter.library_count(library);
        navigation = navigation.child(
            ui::set_row(
                library.name(),
                detail.clone(),
                model::count(shown_count),
                motion_filter == MotionFilter::Animated,
            )
            .selected(move || {
                state.library.get() == library || state.loading.get() == Some(library)
            })
            .accessibility_label(format!("Select icon set {} ({detail})", library.name()))
            .on_press(move |_: &()| {
                state.set_library(library);
                open.set(false);
            }),
        );
    }
    view()
        .w_full()
        .on_layout(move |bounds: &Bounds<Points>| {
            content_height.set(bounds.size.height.0);
        })
        .child(navigation)
        .into_element()
}

fn search_set_list(
    state: SiteState,
    open: Signal<bool>,
    matches: Vec<SetMatch>,
    content_height: Signal<f32>,
) -> AnyElement {
    let mut navigation = ui::set_navigation().child(group_heading("Matching sets"));
    for entry in matches {
        let library = entry.library;
        let detail = library_detail(library);
        let (badge, label, has_hits) = match entry.icon_matches {
            Some(n) if n > 0 => (
                model::count(n),
                format!("Select icon set {} ({n} matching icons)", library.name()),
                true,
            ),
            Some(_) => (
                "Set".to_owned(),
                format!("Open icon set {} ({detail})", library.name()),
                false,
            ),
            None => (
                "…".to_owned(),
                format!("Open icon set {} ({detail})", library.name()),
                false,
            ),
        };
        navigation = navigation.child(
            ui::set_row(library.name(), detail, badge, has_hits)
                .selected(move || {
                    state.library.get() == library || state.loading.get() == Some(library)
                })
                .accessibility_label(label)
                .on_press(move |_: &()| {
                    state.set_library_from_search(library, entry.icon_matches, entry.name_matched);
                    open.set(false);
                }),
        );
    }
    view()
        .w_full()
        .on_layout(move |bounds: &Bounds<Points>| {
            content_height.set(bounds.size.height.0);
        })
        .child(navigation)
        .into_element()
}

fn empty_set_results(state: SiteState) -> AnyElement {
    view()
        .test_id("set-empty")
        .w_full()
        .py(px(28.0))
        .gap(px(12.0))
        .items_center()
        .child(ui::glyph(Lucide::SearchX, 20.0, theme::quiet))
        .child(
            text(move || {
                let needle = state.query.with(|q| q.trim().to_owned());
                if needle.is_empty() {
                    "No sets match this filter".to_owned()
                } else {
                    format!("No sets match “{needle}”")
                }
            })
            .w_full()
            .text_center()
            .number_of_lines(2)
            .font_family(theme::sans())
            .text_size(px(13.0))
            .line_height(px(18.0))
            .text_color(theme::quiet()),
        )
        .child(ui::small_action("Clear filters").on_press(move |_: &()| {
            state.set_query(String::new());
            state.set_filter_mode(SetFilter::All);
            state.set_motion_filter(MotionFilter::All);
        }))
        .into_element()
}

fn motion_filter_tabs(state: SiteState) -> AnyElement {
    let mut tabs = ui::segmented_tabs().test_id("motion-filter");
    for mode in MotionFilter::ALL {
        tabs = tabs.child(
            ui::option_tab(mode.label())
                .selected(move || state.motion_filter.get() == mode)
                .on_press(move |_: &()| state.set_motion_filter(mode))
                .accessibility_label(format!("Filter icons: {}", mode.label())),
        );
    }
    tabs.into_element()
}

fn license_filter(state: SiteState) -> AnyElement {
    ui::sidebar_select("license-tier-select", move || match state.set_filter.get() {
        SetFilter::All => "All licenses".to_owned(),
        SetFilter::Tier(tier) => tier.label().to_owned(),
    })
    .items(move || {
        let mut items = vec![SelectItem::new(
            "all",
            format!("All licenses ({})", model::total_set_count()),
        )];
        for (tier, count) in model::tier_counts() {
            items.push(SelectItem::new(
                tier.id(),
                format!("{} · {}", tier.label(), count),
            ));
        }
        items
    })
    .value(move || SelectValue::from(state.set_filter.get().id()))
    .accessibility_label("Filter icon sets by license tier")
    .on_change(move |value: &Option<SharedString>| {
        let mode = value.as_deref().map(SetFilter::from_id).unwrap_or_default();
        state.set_filter_mode(mode);
    })
    .into_element()
}
