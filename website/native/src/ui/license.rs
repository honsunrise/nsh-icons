//! In-app License & Attribution Reader Sheet: shows structured permissions,
//! policy obligations, full verbatim upstream license text (decompressed on
//! demand from the bundled archive), and the repo-wide license tier overview.

use super::chrome_icons::Lucide;
use super::components::{self as ui, label};
use crate::{
    i18n,
    model::{self, Library, SetFilter},
    state::{LicenseSheetMode, SiteState},
    theme,
};
use nsh_core::{element::layout_rtl, prelude::*};

/// Renders the compact 4-signal permission strip reused by both the Specimen
/// Inspector and the full License Reader.
pub fn permission_strip(license: &str) -> AnyElement {
    let facts = model::license_facts(license);
    view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .gap(px(6.0))
        .child(fact_badge(
            i18n::tr(if facts.commercial {
                "license.fact.commercial_ok"
            } else {
                "license.fact.non_commercial"
            }),
            !facts.commercial,
        ))
        .child(fact_badge(
            i18n::tr(if facts.editable {
                "license.fact.editable"
            } else {
                "license.fact.no_derivatives"
            }),
            !facts.editable,
        ))
        .child(fact_badge(
            i18n::tr(if facts.copyleft {
                "license.fact.copyleft"
            } else {
                "license.fact.no_copyleft"
            }),
            facts.copyleft,
        ))
        .child(fact_badge(
            i18n::tr(if facts.attribution {
                "license.fact.attribution"
            } else {
                "license.fact.public_domain"
            }),
            false,
        ))
        .into_element()
}

fn fact_badge(title: String, caution: bool) -> AnyElement {
    ui::meta_chip(title, caution)
}

pub fn sheet_content(state: SiteState) -> AnyElement {
    let _lang = i18n::active_locale();
    let mode = state.license_sheet.get();
    let heading = match mode {
        LicenseSheetMode::Library(_) => i18n::tr("license.title_library"),
        LicenseSheetMode::PolicyOverview => i18n::tr("license.title_policy"),
        LicenseSheetMode::Closed => return view().into_element(),
    };
    let sheet_owner = Owner::current();
    let body_ready = signal(false);
    request_animation_frame(move |_| {
        if sheet_owner.is_live() {
            let _ = body_ready.try_set(true);
        }
    });
    view()
        .test_id("license-reader")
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
                .border_b_1()
                .border_color(theme::line())
                .child(label(heading))
                .child(
                    ui::icon_button_reactive(Lucide::X, || i18n::tr("license.close_a11y"))
                        .on_press(move |_: &()| state.close_license()),
                ),
        )
        .child(scroll().flex_1().min_h(px(0.0)).child(when(
            move || body_ready.get(),
            move || match mode {
                LicenseSheetMode::Library(library) => library_body(state, library),
                LicenseSheetMode::PolicyOverview => policy_body(state),
                LicenseSheetMode::Closed => view().into_element(),
            },
        )))
        .into_element()
}

fn library_body(state: SiteState, library: Library) -> AnyElement {
    let _rev = state.store.license_rev.get();
    let expression = library.license_summary();
    let badge = library.license_badge();
    let tier = library.license_tier();
    let doc = state.store.get_or_fetch_license(library.license_key());

    let mut body = view()
        .w_full()
        .px(px(ui::PANEL_PAD))
        .py(px(18.0))
        .gap(px(16.0))
        .child(
            view()
                .gap(px(6.0))
                .child(
                    text(library.name())
                        .role(AccessibilityRole::Header)
                        .w_full()
                        .font_family(theme::sans())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(22.0))
                        .line_height(px(26.0))
                        .letter_spacing(theme::type_scale::title_tracking())
                        .text_color(theme::ink()),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .child(match model::author_url(library) {
                            Some(url) => ui::author_chip_link(model::author(library), url),
                            None => ui::meta_chip(
                                i18n::tr_args(
                                    "masthead.by_author",
                                    &[("author", &model::author(library))],
                                ),
                                false,
                            ),
                        })
                        .child(ui::meta_chip(badge, false))
                        .child(ui::meta_chip(tier.localized_label(), true))
                        .child(ui::meta_chip(library.crate_name(), false)),
                ),
        )
        .child(
            view()
                .gap(px(8.0))
                .child(label(i18n::tr("license.at_a_glance")))
                .child(permission_strip(expression)),
        );

    if expression.len() > 48 {
        body = body.child(
            view()
                .gap(px(6.0))
                .p(px(12.0))
                .rounded(px(ui::RADIUS_MD))
                .bg(theme::raised())
                .child(label(i18n::tr("license.spdx_combined")))
                .child(
                    text(expression)
                        .w_full()
                        .font_family(theme::mono())
                        .text_size(px(11.0))
                        .line_height(px(17.0))
                        .text_color(theme::quiet()),
                ),
        );
    }

    if let Some(doc) = doc {
        if !doc.obligations.is_empty() {
            let mut list = view()
                .w_full()
                .gap(px(6.0))
                .p(px(14.0))
                .rounded(px(ui::RADIUS_MD))
                .bg(theme::raised())
                .child(label(i18n::tr("license.obligations")));
            for item in &doc.obligations {
                list = list.child(
                    text(format!("• {item}"))
                        .w_full()
                        .font_family(theme::sans())
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(theme::quiet()),
                );
            }
            body = body.child(list);
        }

        // Keep extremely large multi-license files snappy to lay out while
        // displaying the complete opening attribution & notice text cleanly.
        let (shown_text, truncated) = truncate_preview(&doc.text, 16_000);
        body = body.child(
            view()
                .w_full()
                .gap(px(8.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(label(i18n::tr("license.verbatim")))
                        .child(
                            text(format!("{}.txt", library.license_key()))
                                .font_family(theme::mono())
                                .text_size(px(11.0))
                                .text_color(theme::quiet()),
                        ),
                )
                .child(
                    view()
                        .selectable(true)
                        .w_full()
                        .p(px(14.0))
                        .rounded(px(ui::RADIUS_MD))
                        .bg(theme::raised())
                        .child(
                            text(shown_text)
                                .w_full()
                                .font_family(theme::mono())
                                .text_size(px(11.0))
                                .line_height(px(18.0))
                                .text_color(theme::ink()),
                        ),
                )
                .when(truncated, |v| {
                    v.child(
                        text(i18n::tr("license.truncated"))
                            .w_full()
                            .font_family(theme::sans())
                            .text_size(px(12.0))
                            .line_height(px(18.0))
                            .text_color(theme::quiet()),
                    )
                }),
        );
    } else if crate::store::license_failed(library.license_key()) {
        let key = library.license_key().to_owned();
        body = body.child(
            view()
                .test_id("license-error-state")
                .w_full()
                .p(px(14.0))
                .rounded(px(ui::RADIUS_MD))
                .bg(theme::raised())
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    text(i18n::tr("license.load_failed"))
                        .flex_1()
                        .font_family(theme::sans())
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(theme::ink()),
                )
                .child(
                    ui::small_action_reactive(|| i18n::tr("search.retry"))
                        .test_id("license-retry-button")
                        .on_press(move |_: &()| state.store.retry_license(&key)),
                ),
        );
    } else {
        body = body.child(
            view()
                .w_full()
                .p(px(14.0))
                .rounded(px(ui::RADIUS_MD))
                .bg(theme::raised())
                .child(
                    text(i18n::tr("license.loading"))
                        .w_full()
                        .font_family(theme::sans())
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(theme::quiet()),
                ),
        );
    }

    let mut links = view()
        .w_full()
        .gap(px(4.0))
        .pt(px(4.0))
        .child(ui::link_block(
            i18n::tr("license.open_url"),
            model::license(library),
        ))
        .child(ui::link_block(
            i18n::tr("license.upstream_repo"),
            library.upstream_source(),
        ));
    if let Some(source) = model::source_url(library) {
        links = links.child(ui::link_block(i18n::tr("license.bundled_source"), source));
    }

    body.child(links).into_element()
}

fn policy_body(state: SiteState) -> AnyElement {
    let counts = model::tier_counts();
    let mut cards = view().w_full().gap(px(10.0));
    for (tier, count) in counts {
        let tier_label = tier.localized_label();
        let a11y = i18n::tr_args(
            "license.tier_filter_a11y",
            &[("tier", &tier_label), ("count", &count)],
        );
        let sets_badge = i18n::tr_args("license.sets_count", &[("count", &count)]);
        cards = cards.child(
            nsh_base::button()
                .w_full()
                .p(px(14.0))
                .flex_col()
                .items_start()
                .gap(px(6.0))
                .rounded(px(ui::RADIUS_MD))
                .border_1()
                .border_color(theme::line())
                .bg(theme::background())
                .hover(|s| s.bg(theme::raised()))
                .accessibility_label(a11y)
                .on_press(move |_: &()| {
                    state.set_filter_mode(SetFilter::Tier(tier));
                    state.close_license();
                })
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(label(tier_label))
                        .child(ui::meta_chip(sets_badge, true)),
                )
                .child(
                    text(tier.localized_summary())
                        .w_full()
                        .style_with(move |s| {
                            if layout_rtl() {
                                s.text_right()
                            } else {
                                s.text_left()
                            }
                        })
                        .font_family(theme::sans())
                        .text_size(px(12.0))
                        .line_height(px(19.0))
                        .text_color(theme::quiet()),
                ),
        );
    }

    view()
        .w_full()
        .px(px(ui::PANEL_PAD))
        .py(px(20.0))
        .gap(px(20.0))
        .child(
            view()
                .gap(px(6.0))
                .child(label(i18n::tr("license.wrapper_vs_artwork")))
                .child(
                    text(i18n::tr("license.wrapper_vs_artwork_body"))
                        .w_full()
                        .font_family(theme::sans())
                        .text_size(px(13.0))
                        .line_height(px(21.0))
                        .letter_spacing(theme::type_scale::ui_tracking())
                        .text_color(theme::quiet()),
                ),
        )
        .child(
            view()
                .gap(px(8.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(label(i18n::tr("license.filter_by_tier")))
                        .child(
                            text(i18n::tr("license.click_to_filter"))
                                .font_family(theme::sans())
                                .text_size(px(11.0))
                                .text_color(theme::quiet()),
                        ),
                )
                .child(cards),
        )
        .child(
            view()
                .w_full()
                .gap(px(4.0))
                .pt(px(4.0))
                .child(ui::link_block(
                    i18n::tr("license.read_policy_github"),
                    model::LICENSE_POLICY_URL,
                )),
        )
        .into_element()
}

fn truncate_preview(text: &str, max_bytes: usize) -> (String, bool) {
    if text.len() <= max_bytes {
        return (text.trim_end().to_owned(), false);
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let slice = &text[..end];
    let cut = slice.rfind('\n').unwrap_or(end);
    (text[..cut].trim_end().to_owned(), true)
}
