//! Slim 232px Monochrome Studio navigation rail: 56px borderless brand header,
//! underline motion tabs, borderless license filter, 34px set rows, and 48px icon footer.
use super::chrome_icons::Lucide;
use super::components as ui;
use crate::{
    i18n,
    model::{self, Library, MotionFilter, SetFilter},
    state::{SetMatch, SiteState},
    store::CollectionKind,
    theme,
};
use nsh_base::{SelectItem, SelectValue};
use nsh_core::{element::layout_rtl, prelude::*};
use nsh_icons_semantic::SemanticIcon;
use std::time::Duration;

fn group_heading(title: impl Into<SharedString>) -> AnyElement {
    let title = title.into();
    group_heading_reactive(move || title.clone()).into_element()
}

fn group_heading_reactive<T: Into<SharedString> + 'static>(
    title: impl Fn() -> T + 'static,
) -> View {
    view().w_full().px(px(10.0)).pt(px(18.0)).pb(px(5.0)).child(
        text(move || title().into())
            .font_family(theme::sans())
            .font_weight(FontWeight::MEDIUM)
            .text_size(px(11.0))
            .line_height(px(15.0))
            .letter_spacing(theme::type_scale::label_tracking())
            .text_color(theme::quiet()),
    )
}

fn library_detail(library: Library) -> String {
    match library.kind() {
        CollectionKind::KubaiLayered => i18n::tr("nav.detail_layered"),
        CollectionKind::KubaiDuotone => "nsh-icons-kubai/duotone".to_owned(),
        CollectionKind::KubaiLine => "nsh-icons-kubai/line".to_owned(),
        CollectionKind::Publisher => {
            if library.is_animated_set() {
                i18n::tr_args("nav.detail_animated", &[("crate", &library.crate_name())])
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
            let center = (viewport.get_untracked() * 0.5 - 18.0).max(0.0);
            let target = (index as f32 * 36.0 - center).max(0.0);
            set_timeout(Duration::from_millis(16), move || {
                list.scroll_to(point(px(0.0), px(target)), false);
            });
        }
    });
    view()
        .test_id("icon-set-navigation")
        .role(AccessibilityRole::Navigation)
        .label(move || SharedString::from(i18n::tr("nav.icon_sets")))
        .w_full()
        .h_full()
        .min_h(px(0.0))
        .flex_col()
        .child(
            view()
                .w_full()
                .h(px(56.0))
                .flex_shrink_0()
                .px(px(16.0))
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(9.0))
                        .tooltip(ui::text_tooltip_reactive(
                            move || {
                                let sets = model::count(model::total_set_count());
                                let icons = model::count(model::total_icon_count());
                                i18n::tr_args(
                                    "nav.catalog_summary",
                                    &[("sets", &sets), ("icons", &icons)],
                                )
                            },
                            Placement::Bottom,
                        ))
                        .child(
                            image(crate::assets::BRAND_LOGO)
                                .size(px(26.0))
                                .flex_shrink_0(),
                        )
                        .child(
                            text("NSH Icons")
                                .font_family(theme::sans())
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(15.0))
                                .line_height(px(20.0))
                                .letter_spacing(theme::type_scale::heading_tracking())
                                .text_color(theme::ink()),
                        ),
                )
                .when(compact, |v| {
                    v.child(
                        ui::icon_button_reactive(Lucide::X, || i18n::tr("nav.close_icon_sets"))
                            .on_press(move |_: &()| open.set(false)),
                    )
                }),
        )
        .child(semantic_nav_entry(state, open))
        .child(
            view()
                .w_full()
                .flex_shrink_0()
                .px(px(14.0))
                .pt(px(2.0))
                .pb(px(4.0))
                .gap(px(8.0))
                .child(motion_filter_tabs(state))
                .child(license_filter(state))
                .child(
                    view()
                        .h(px(24.0))
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .px(px(4.0))
                        .child(
                            text(move || {
                                let count = visible_count.get();
                                if has_query.get() {
                                    if state.global_search_failed.get() {
                                        i18n::tr("nav.status.global_unavailable")
                                    } else if state.global_search_loading.get() {
                                        i18n::tr("nav.status.searching")
                                    } else {
                                        i18n::tr_args(
                                            "nav.status.matching_sets",
                                            &[("count", &count)],
                                        )
                                    }
                                } else {
                                    match state.motion_filter.get() {
                                        MotionFilter::All => i18n::tr_args(
                                            "nav.status.sets_shown",
                                            &[("count", &count)],
                                        ),
                                        MotionFilter::Animated => i18n::tr_args(
                                            "nav.status.animated_sets",
                                            &[("count", &count)],
                                        ),
                                        MotionFilter::Static => i18n::tr_args(
                                            "nav.status.static_sets",
                                            &[("count", &count)],
                                        ),
                                    }
                                }
                            })
                            .test_id("sidebar-set-count")
                            .font_family(theme::sans())
                            .tabular_nums()
                            .text_size(px(11.0))
                            .text_color(theme::quiet()),
                        )
                        .child(when(
                            move || {
                                has_query.get()
                                    || state.set_filter.get() != SetFilter::All
                                    || state.motion_filter.get() != MotionFilter::All
                            },
                            move || {
                                ui::small_action_reactive(|| i18n::tr("nav.reset")).on_press(
                                    move |_: &()| {
                                        if has_query.get_untracked() {
                                            state.set_query(String::new());
                                        }
                                        state.set_filter_mode(SetFilter::All);
                                        state.set_motion_filter(MotionFilter::All);
                                    },
                                )
                            },
                        )),
                ),
        )
        .child(
            view()
                .relative()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .px(px(10.0))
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
                        .child(
                            view()
                                .w_full()
                                .child(persistent_browse_set_list(
                                    state,
                                    open,
                                    has_query,
                                    browse_sets,
                                    content_height,
                                ))
                                .child(dynamic(move || {
                                    let _lang = i18n::active_locale();
                                    if has_query.get() {
                                        let matches = state.search_set_matches.get();
                                        if matches.is_empty() {
                                            return empty_set_results(state);
                                        }
                                        return search_set_list(
                                            state,
                                            open,
                                            matches,
                                            content_height,
                                        );
                                    }
                                    if browse_sets.with(Vec::is_empty) {
                                        return empty_set_results(state);
                                    }
                                    view().into_element()
                                })),
                        ),
                )
                .child(when(
                    move || more_above.get(),
                    move || {
                        view()
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .h(px(14.0))
                            .pointer_events(PointerEvents::None)
                            .bg_linear_to_b()
                            .gradient_from(theme::sidebar())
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
                            .h(px(14.0))
                            .pointer_events(PointerEvents::None)
                            .bg_linear_to_b()
                            .gradient_from(transparent_black())
                            .gradient_to(theme::sidebar())
                    },
                )),
        )
        .child(
            view()
                .test_id("sidebar-footer")
                .relative()
                .w_full()
                .h(px(48.0))
                .flex_shrink_0()
                .px(px(10.0))
                .bg(theme::sidebar())
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    view()
                        .absolute()
                        .top_0()
                        .left(px(14.0))
                        .right(px(14.0))
                        .h(px(1.0))
                        .bg(theme::line())
                        .pointer_events(PointerEvents::None),
                )
                .child(ui::footer_nsh_credit())
                .child(
                    view()
                        .flex_shrink_0()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            ui::footer_license_action()
                                .test_id("open-license-policy")
                                .on_press(move |_: &()| {
                                    open.set(false);
                                    state.open_license_policy();
                                }),
                        )
                        .child(ui::footer_github_icon_link()),
                ),
        )
        .into_element()
}

fn persistent_browse_set_list(
    state: SiteState,
    open: Signal<bool>,
    has_query: Memo<bool>,
    browse_sets: Memo<Vec<Library>>,
    content_height: Signal<f32>,
) -> AnyElement {
    let has_recommended = computed(move || {
        browse_sets.with(|libs| libs.iter().any(|library| library.is_recommended()))
    });
    let has_other = computed(move || {
        browse_sets.with(|libs| libs.iter().any(|library| !library.is_recommended()))
    });

    let mut navigation = ui::set_navigation();
    navigation = navigation.child(
        group_heading_reactive(|| i18n::tr("nav.group.recommended"))
            .style_with(move |s| if has_recommended.get() { s } else { s.hidden() }),
    );

    let mut rest_started = false;
    for &library in Library::browse_order() {
        if !library.is_recommended() && !rest_started {
            rest_started = true;
            navigation = navigation.child(
                group_heading_reactive(move || {
                    if has_recommended.get() {
                        i18n::tr("nav.group.more_sets")
                    } else {
                        i18n::tr("nav.group.all_sets")
                    }
                })
                .style_with(move |s| if has_other.get() { s } else { s.hidden() }),
            );
        }
        let row_id = format!("set-row-{}", library.key());
        navigation = navigation.child(
            ui::set_row_reactive(
                library.name(),
                move || library_detail(library),
                move || model::count(state.motion_filter.get().library_count(library)),
                move || {
                    !state.semantic_open.get()
                        && (state.library.get() == library || state.loading.get() == Some(library))
                },
            )
            .test_id(row_id.as_str())
            .accessibility_label(move || {
                let detail = library_detail(library);
                SharedString::from(i18n::tr_args(
                    "nav.select_set",
                    &[("name", &library.name()), ("detail", &detail)],
                ))
            })
            .style_with(move |s| {
                let shown = state.set_filter.get().matches(library)
                    && state.motion_filter.get().matches_library(library);
                if shown { s } else { s.hidden() }
            })
            .on_press(move |_: &()| {
                state.set_library(library);
                open.set(false);
            }),
        );
    }

    view()
        .w_full()
        .pb(px(10.0))
        .style_with(move |s| {
            if has_query.get() || browse_sets.with(Vec::is_empty) {
                s.hidden()
            } else {
                s
            }
        })
        .on_layout(move |bounds: &Bounds<Points>| {
            if !has_query.get_untracked() && !browse_sets.with_untracked(Vec::is_empty) {
                content_height.set(bounds.size.height.0);
            }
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
    let mut navigation = ui::set_navigation();
    let has_recommended = matches.iter().any(|entry| entry.library.is_recommended());
    if has_recommended {
        navigation = navigation.child(group_heading(i18n::tr("nav.group.recommended")));
    }
    let mut rest_started = false;
    for entry in matches {
        let library = entry.library;
        if !library.is_recommended() && !rest_started {
            rest_started = true;
            let heading = if has_recommended {
                i18n::tr("nav.group.more_sets")
            } else {
                i18n::tr("nav.group.matching_sets")
            };
            navigation = navigation.child(group_heading(heading));
        }
        let detail = library_detail(library);
        let (badge, label) = match entry.icon_matches {
            Some(n) if n > 0 => (
                model::count(n),
                i18n::tr_args(
                    "nav.select_set_matches",
                    &[("name", &library.name()), ("count", &n)],
                ),
            ),
            Some(_) => (
                i18n::tr("nav.set_badge"),
                i18n::tr_args(
                    "nav.open_set",
                    &[("name", &library.name()), ("detail", &detail)],
                ),
            ),
            None => (
                "…".to_owned(),
                i18n::tr_args(
                    "nav.open_set",
                    &[("name", &library.name()), ("detail", &detail)],
                ),
            ),
        };
        let row_id = format!("search-set-row-{}", library.key());
        navigation = navigation.child(
            ui::set_row(library.name(), detail, badge, move || {
                !state.semantic_open.get()
                    && (state.library.get() == library || state.loading.get() == Some(library))
            })
            .test_id(row_id.as_str())
            .accessibility_label(label)
            .on_press(move |_: &()| {
                state.set_library_from_search(library, entry.icon_matches, entry.name_matched);
                open.set(false);
            }),
        );
    }
    view()
        .w_full()
        .pb(px(10.0))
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
                    i18n::tr("nav.empty_filter")
                } else {
                    i18n::tr_args("nav.empty_query", &[("query", &needle)])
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
        .child(
            ui::small_action_reactive(|| i18n::tr("nav.clear_filters")).on_press(move |_: &()| {
                state.set_query(String::new());
                state.set_filter_mode(SetFilter::All);
                state.set_motion_filter(MotionFilter::All);
            }),
        )
        .into_element()
}

fn semantic_nav_entry(state: SiteState, open: Signal<bool>) -> AnyElement {
    let selected = move || state.semantic_open.get();
    view()
        .w_full()
        .flex_shrink_0()
        .px(px(10.0))
        .pb(px(10.0))
        .flex_col()
        .gap(px(10.0))
        .child(
            nsh_base::button()
                .test_id("semantic-toggle")
                .selected(selected)
                .w_full()
                .h(px(34.0))
                .px(px(10.0))
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .rounded(px(7.0))
                .selected_style(|s| s.bg(theme::accent_soft()))
                .hover(move |s| {
                    s.bg(move || {
                        if selected() {
                            theme::accent_soft()
                        } else {
                            theme::inset()
                        }
                    })
                })
                .active(|s| s.opacity(0.76))
                .focus_visible(|s| {
                    s.outline(px(2.0))
                        .outline_color(theme::focus_ring())
                        .outline_offset(px(2.0))
                })
                .tooltip(ui::text_tooltip_reactive(
                    || {
                        let sets = model::count(nsh_icons_semantic::IconSet::COUNT);
                        i18n::tr_args("semantic.nav_tooltip", &[("sets", &sets)])
                    },
                    if layout_rtl() {
                        Placement::Left
                    } else {
                        Placement::Right
                    },
                ))
                .accessibility_label(move || SharedString::from(i18n::tr("semantic.nav_a11y")))
                .on_press(move |_: &()| {
                    state.open_semantic();
                    open.set(false);
                })
                .child(dynamic(move || {
                    ui::glyph(
                        Lucide::Layers,
                        14.0,
                        if selected() {
                            theme::ink
                        } else {
                            theme::secondary_ink
                        },
                    )
                }))
                .child(
                    text(move || i18n::tr("semantic.nav_label"))
                        .flex_1()
                        .min_w(px(0.0))
                        .number_of_lines(1)
                        .font_family(theme::sans())
                        .style_with(move |s| {
                            s.font_weight(if selected() {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                        })
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(move || {
                            if selected() {
                                theme::ink()
                            } else {
                                theme::secondary_ink()
                            }
                        }),
                )
                .child(
                    text(model::count(SemanticIcon::COUNT))
                        .font_family(theme::sans())
                        .font_weight(FontWeight::NORMAL)
                        .tabular_nums()
                        .text_size(px(11.0))
                        .text_color(move || {
                            if selected() {
                                theme::secondary_ink()
                            } else {
                                theme::quiet()
                            }
                        }),
                ),
        )
        .child(
            view()
                .w_full()
                .px(px(4.0))
                .child(view().w_full().h(px(1.0)).bg(theme::line())),
        )
        .into_element()
}

fn motion_filter_tabs(state: SiteState) -> AnyElement {
    let mut tabs = ui::underline_tabs().test_id("motion-filter");
    for mode in MotionFilter::ALL {
        tabs = tabs.child(
            ui::underline_tab(
                move || mode.localized_label(),
                move || state.motion_filter.get() == mode,
            )
            .on_press(move |_: &()| state.set_motion_filter(mode))
            .accessibility_label(move || {
                let label = mode.localized_label();
                SharedString::from(i18n::tr_args(
                    "nav.filter_motion_a11y",
                    &[("label", &label)],
                ))
            }),
        );
    }
    tabs.into_element()
}

fn license_filter(state: SiteState) -> AnyElement {
    ui::sidebar_select(
        "license-tier-select",
        move || state.set_filter.get() != SetFilter::All,
        move || match state.set_filter.get() {
            SetFilter::All => i18n::tr("nav.all_licenses"),
            SetFilter::Tier(tier) => tier.localized_label(),
        },
    )
    .items(move || {
        let total = model::total_set_count();
        let mut items = vec![SelectItem::new(
            "all",
            i18n::tr_args("nav.all_licenses_count", &[("count", &total)]),
        )];
        for (tier, count) in model::tier_counts() {
            items.push(SelectItem::new(
                tier.id(),
                format!("{} · {}", tier.localized_label(), count),
            ));
        }
        items
    })
    .value(move || SelectValue::from(state.set_filter.get().id()))
    .accessibility_label(move || Some(SharedString::from(i18n::tr("nav.filter_license_a11y"))))
    .on_change(move |value: &Option<SharedString>| {
        let mode = value.as_deref().map(SetFilter::from_id).unwrap_or_default();
        state.set_filter_mode(mode);
    })
    .into_element()
}
