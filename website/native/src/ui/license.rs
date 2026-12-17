//! In-app License & Attribution Reader Sheet: shows structured permissions,
//! policy obligations, full verbatim upstream license text (decompressed on
//! demand from the bundled archive), and the repo-wide license tier overview.

use super::components::{self as ui, label};
use crate::{
    model::{self, Library, SetFilter},
    state::{LicenseSheetMode, SiteState},
    theme,
};
use nsh_core::prelude::*;
use super::chrome_icons::Lucide;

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
            if facts.commercial {
                "Commercial OK"
            } else {
                "Non-commercial"
            },
            !facts.commercial,
        ))
        .child(fact_badge(
            if facts.editable {
                "Editable"
            } else {
                "No-Derivatives"
            },
            !facts.editable,
        ))
        .child(fact_badge(
            if facts.copyleft {
                "Copyleft / SA"
            } else {
                "No copyleft"
            },
            facts.copyleft,
        ))
        .child(fact_badge(
            if facts.attribution {
                "Attribution"
            } else {
                "Public domain"
            },
            false,
        ))
        .into_element()
}

fn fact_badge(title: &'static str, caution: bool) -> AnyElement {
    ui::meta_chip(title, caution)
}

pub fn sheet_content(state: SiteState) -> AnyElement {
    let mode = state.license_sheet.get();
    let heading = match mode {
        LicenseSheetMode::Library(_) => "License & attribution",
        LicenseSheetMode::PolicyOverview => "License policy & tiers",
        LicenseSheetMode::Closed => return view().into_element(),
    };
    view()
        .test_id("license-reader")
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
                .border_b_1()
                .border_color(theme::line())
                .child(label(heading))
                .child(
                    ui::icon_button(Lucide::X, "Close license reader")
                        .on_press(move |_: &()| state.close_license()),
                ),
        )
        .child(
            scroll().flex_1().min_h(px(0.0)).child(match mode {
                LicenseSheetMode::Library(library) => library_body(state, library),
                LicenseSheetMode::PolicyOverview => policy_body(state),
                LicenseSheetMode::Closed => view().into_element(),
            }),
        )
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
                        .w_full()
                        .font_family(theme::sans())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(22.0))
                        .line_height(px(28.0))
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
                            None => ui::meta_chip(format!("By {}", model::author(library)), false),
                        })
                        .child(ui::meta_chip(badge, false))
                        .child(ui::meta_chip(tier.label(), true))
                        .child(ui::meta_chip(library.crate_name(), false)),
                ),
        )
        .child(
            view()
                .gap(px(8.0))
                .child(label("At a glance"))
                .child(permission_strip(expression)),
        );

    if expression.len() > 48 {
        body = body.child(
            view()
                .gap(px(6.0))
                .p(px(12.0))
                .rounded(px(ui::RADIUS_MD))
                .border_1()
                .border_color(theme::line())
                .bg(theme::background())
                .child(label("Combined SPDX expression"))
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
                .border_1()
                .border_color(theme::line())
                .bg(theme::background())
                .child(label("Redistribution obligations"));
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
                        .child(label("Verbatim upstream license"))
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
                        .border_1()
                        .border_color(theme::line())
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
                        text("Truncated for fast preview. Open the upstream license URL below for the full multi-author archive.")
                            .w_full()
                            .font_family(theme::sans())
                            .text_size(px(12.0))
                            .line_height(px(18.0))
                            .text_color(theme::quiet()),
                    )
                }),
        );
    }

    let mut links = view()
        .w_full()
        .gap(px(4.0))
        .pt(px(4.0))
        .child(ui::link_block(
            "Open upstream license URL",
            model::license(library),
        ))
        .child(ui::link_block(
            "Original upstream repository",
            library.upstream_source(),
        ));
    if let Some(source) = model::source_url(library) {
        links = links.child(ui::link_block("Bundled corresponding source", source));
    }

    body.child(links).into_element()
}

fn policy_body(state: SiteState) -> AnyElement {
    let counts = model::tier_counts();
    let mut cards = view().w_full().gap(px(10.0));
    for (tier, count) in counts {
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
                .accessibility_label(format!(
                    "Filter sidebar to {} ({} sets)",
                    tier.label(),
                    count
                ))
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
                        .child(label(tier.label()))
                        .child(ui::meta_chip(format!("{count} sets"), true)),
                )
                .child(
                    text(tier.summary())
                        .w_full()
                        .text_left()
                        .font_family(theme::sans())
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(theme::quiet()),
                ),
        );
    }

    view()
        .w_full()
        .px(px(ui::PANEL_PAD))
        .py(px(18.0))
        .gap(px(16.0))
        .child(
            view()
                .gap(px(8.0))
                .child(label("Wrapper code vs. icon artwork"))
                .child(
                    text(
                        "All Rust/TSX wrapper code and site tooling are MIT licensed. Every icon set keeps its own upstream publisher license verbatim, and trademark rights for brand logos remain with their owners.",
                    )
                    .w_full()
                    .font_family(theme::sans())
                    .text_size(px(13.0))
                    .line_height(px(20.0))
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
                        .child(label("Filter by license tier"))
                        .child(
                            text("Click any tier to filter")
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
                    "Read full licensing policy on GitHub",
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
