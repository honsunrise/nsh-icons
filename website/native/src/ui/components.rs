//! Warm Light Gallery UI kit.
//!
//! Official NSH controls own focus, keyboard navigation, overlay lifecycles and
//! virtualization; this module defines the gallery's archival paper surfaces,
//! restrained terracotta signal, hairline borders and tactile micro-interactions.

use super::chrome_icons::{Lucide, Remix};
use super::thumbnails::Thumbnail;
use crate::{clipboard::Outcome, i18n, model::Item, state::SiteState, theme};
use nsh_base::{Anchor, SelectItem, SelectValue, toast, toast_stack, tooltip};
use nsh_core::{
    element::{AdaptiveColor, BoxShadow, ImageSrc, StyleRefinement, layout_rtl},
    prelude::*,
};
use nsh_icons_core::Glyph;

pub const HIT: f32 = 38.0;
pub const PANEL_PAD: f32 = 20.0;
pub const INSPECTOR_WIDTH: f32 = 440.0;
pub const CATALOG_ICON_SIZE: f32 = 40.0;
const CATALOG_STAGE_SIZE: f32 = 48.0;
const CATALOG_ANIM_OFFSET: f32 = (CATALOG_STAGE_SIZE - CATALOG_ICON_SIZE) / 2.0;
pub(super) const CATALOG_ROW_HEIGHT: f32 = 112.0;
pub(super) const CATALOG_COLUMN_TARGET: f32 = 120.0;
pub(super) const CATALOG_GAP: f32 = 8.0;

pub const RADIUS_SM: f32 = 6.0;
pub const RADIUS_MD: f32 = 8.0;
pub const RADIUS_LG: f32 = 12.0;

pub mod motion {
    pub const PRESS_MS: f32 = 80.0;
    pub const HOVER_MS: f32 = 100.0;
    pub const ENTER_MS: f32 = 160.0;
    pub const EMPTY_MS: f32 = 200.0;
}

fn focus(style: StyleRefinement) -> StyleRefinement {
    style
        .z_index(2)
        .outline(px(2.0))
        .outline_color(theme::focus_ring())
        .outline_offset(px(-2.0))
}

fn pressed(style: StyleRefinement) -> StyleRefinement {
    style.opacity(0.8)
}

fn feedback_duration() -> f32 {
    if reduce_motion() {
        0.0
    } else {
        motion::PRESS_MS
    }
}

fn press_scale() -> f32 {
    if reduce_motion() { 1.0 } else { 0.98 }
}

#[derive(Clone, Copy)]
enum Tone {
    Primary,
    Secondary,
    Ghost,
}

fn button_base(tone: Tone) -> nsh_base::ButtonElement {
    let button = nsh_base::button()
        .h(px(HIT))
        .px(px(16.0))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .rounded(px(RADIUS_MD))
        .font_family(theme::sans())
        .focus_visible(focus)
        .transition()
        .duration(feedback_duration())
        .ease_out()
        .disabled_style(|s| s.opacity(0.45).scale(1.0));
    match tone {
        Tone::Primary => button
            .bg(theme::primary())
            .hover(|s| s.bg(theme::primary_hover()))
            .active(|s| s.scale(press_scale())),
        Tone::Secondary => button
            .bg(theme::raised())
            .hover(|s| s.bg(theme::inset()))
            .active(|s| s.opacity(0.84).scale(press_scale())),
        Tone::Ghost => button
            .bg(transparent_black())
            .hover(|s| s.bg(theme::inset()))
            .active(|s| s.opacity(0.76).scale(press_scale())),
    }
}

pub fn label(value: impl Into<SharedString>) -> AnyElement {
    text(value.into())
        .font_family(theme::sans())
        .text_size(px(13.0))
        .line_height(px(18.0))
        .letter_spacing(px(-0.12))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::ink())
        .into_element()
}

pub fn label_reactive(value: impl Fn() -> String + 'static) -> AnyElement {
    text(value)
        .font_family(theme::sans())
        .text_size(px(13.0))
        .line_height(px(18.0))
        .letter_spacing(px(-0.12))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::ink())
        .into_element()
}

/// Restrained section label for inspector parameters and metadata bands.
pub fn field_label(value: impl Into<SharedString>) -> AnyElement {
    text(value.into())
        .font_family(theme::sans())
        .text_size(px(12.0))
        .line_height(px(16.0))
        .letter_spacing(px(0.1))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::quiet())
        .into_element()
}

pub fn field_label_reactive(value: impl Fn() -> String + 'static) -> AnyElement {
    text(value)
        .font_family(theme::sans())
        .text_size(px(12.0))
        .line_height(px(16.0))
        .letter_spacing(px(0.1))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::quiet())
        .into_element()
}

fn control_label(value: impl Into<SharedString>) -> AnyElement {
    text(value.into())
        .font_family(theme::sans())
        .text_size(px(13.0))
        .line_height(px(18.0))
        .font_weight(FontWeight::MEDIUM)
        .number_of_lines(1)
        .text_color(theme::ink())
        .into_element()
}

fn control_label_reactive(value: impl Fn() -> String + 'static) -> AnyElement {
    text(value)
        .font_family(theme::sans())
        .text_size(px(13.0))
        .line_height(px(18.0))
        .font_weight(FontWeight::MEDIUM)
        .number_of_lines(1)
        .text_color(theme::ink())
        .into_element()
}

pub fn action_reactive(value: impl Fn() -> String + 'static) -> nsh_base::ButtonElement {
    button_base(Tone::Secondary).child(control_label_reactive(value))
}

pub fn primary_action(value: impl Into<SharedString>, icon: Glyph) -> nsh_base::ButtonElement {
    let label_text: SharedString = value.into();
    button_base(Tone::Primary)
        .child(glyph(icon, 16.0, theme::primary_ink))
        .child(
            text(label_text)
                .font_family(theme::sans())
                .text_size(px(14.0))
                .line_height(px(18.0))
                .font_weight(FontWeight::SEMIBOLD)
                .number_of_lines(1)
                .text_color(theme::primary_ink()),
        )
}

pub fn primary_action_reactive<T: Into<SharedString> + 'static>(
    value: impl Fn() -> T + 'static,
    icon: Glyph,
) -> nsh_base::ButtonElement {
    button_base(Tone::Primary)
        .child(glyph(icon, 16.0, theme::primary_ink))
        .child(
            text(move || value().into())
                .font_family(theme::sans())
                .text_size(px(14.0))
                .line_height(px(18.0))
                .font_weight(FontWeight::SEMIBOLD)
                .number_of_lines(1)
                .text_color(theme::primary_ink()),
        )
}

pub fn icon_button_reactive(
    icon: Glyph,
    description: impl Fn() -> String + 'static,
) -> nsh_base::ButtonElement {
    button_base(Tone::Ghost)
        .w(px(HIT))
        .px(px(0.0))
        .accessibility_label(move || SharedString::from(description()))
        .child(glyph(icon, 18.0, theme::ink))
}

/// Compact borderless 12-language dropdown selector for the 56px top bar.
pub fn language_toggle() -> AnyElement {
    let items: Vec<SelectItem> = i18n::SupportedLocale::ALL
        .iter()
        .map(|loc| SelectItem::new(loc.tag(), loc.native_name()))
        .collect();
    nsh_base::select()
        .placement(Placement::Bottom)
        .align(Align::End)
        .offset(px(6.0))
        .margin(px(12.0))
        .cover(Some(false))
        .backdrop_style(|s| s.bg(rgba(0x0000001c)))
        .popup_style(|s| {
            s.min_w(px(164.0))
                .max_h(px(400.0))
                .p(px(6.0))
                .rounded(px(RADIUS_LG))
                .border_1()
                .border_color(theme::line())
                .bg(theme::popover())
                .shadow([BoxShadow {
                    offset_y: Points(8.0),
                    blur: Points(24.0),
                    spread: Points(-6.0),
                    color: rgba(0x0000001a).into(),
                    ..BoxShadow::default()
                }])
        })
        .item_style(|s| {
            s.px(px(10.0))
                .py(px(7.0))
                .rounded(px(RADIUS_SM))
                .font_family(theme::sans())
                .text_size(px(13.0))
                .text_color(theme::ink())
        })
        .item_class("focus:bg-muted selected:bg-secondary active:bg-secondary")
        .items(items)
        .value(move || SelectValue::from(i18n::active_locale().tag()))
        .accessibility_label(move || Some(SharedString::from(i18n::tr("lang.switch_hint"))))
        .on_change(move |value: &Option<SharedString>| {
            if let Some(tag) = value.as_deref()
                && let Some(loc) = i18n::SupportedLocale::from_tag(tag)
            {
                i18n::select_locale(loc);
            }
        })
        .trigger(
            view()
                .test_id("language-toggle")
                .h(px(32.0))
                .px(px(8.0))
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .rounded(px(RADIUS_MD))
                .bg(transparent_black())
                .cursor_pointer()
                .hover(|s| s.bg(theme::inset()))
                .active(pressed)
                .focus_visible(focus)
                .tooltip(text_tooltip_reactive(
                    || i18n::tr("lang.switch_hint"),
                    Placement::Bottom,
                ))
                .child(glyph(Lucide::Languages, 15.0, theme::secondary_ink))
                .child(
                    text(move || i18n::active_locale().code())
                        .font_family(theme::sans())
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .number_of_lines(1)
                        .text_color(theme::secondary_ink()),
                )
                .child(glyph(Lucide::ChevronDown, 11.0, theme::quiet)),
        )
        .into_element()
}

/// Three-way segmented pill appearance switcher (`Light` · `System` · `Dark`), defaulting to `System`.
pub fn theme_toggle(state: SiteState) -> AnyElement {
    let modes = [
        (Appearance::Light, Lucide::Sun, "theme-light", "theme.light"),
        (
            Appearance::System,
            Lucide::Monitor,
            "theme-system",
            "theme.system",
        ),
        (Appearance::Dark, Lucide::Moon, "theme-dark", "theme.dark"),
    ];
    let mut tabs = nsh_base::tabs()
        .test_id("theme-toggle")
        .orientation(nsh_core::geometry::Axis::Horizontal)
        .h(px(32.0))
        .p(px(3.0))
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .rounded_full()
        .border_1()
        .border_color(theme::line_strong())
        .bg(theme::raised())
        .accessibility_label(move || SharedString::from(i18n::tr("theme.group_label")))
        .indicator_style(|s| {
            s.top(px(3.0))
                .bottom(px(3.0))
                .rounded_full()
                .border_1()
                .border_color(theme::line())
                .bg(theme::tab_indicator())
                .shadow([BoxShadow {
                    offset_y: Points(1.0),
                    blur: Points(3.0),
                    spread: Points(-1.0),
                    color: rgba(0x09090b18).into(),
                    ..BoxShadow::default()
                }])
        });
    for (mode, icon, tid, label_key) in modes {
        tabs = tabs.child(
            nsh_base::tab()
                .test_id(tid)
                .w(px(28.0))
                .h(px(24.0))
                .flex_row()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .selected(move || state.appearance.get() == mode)
                .hover(|s| s.opacity(0.84))
                .active(pressed)
                .focus_visible(focus)
                .tooltip(text_tooltip_reactive(
                    move || i18n::tr(label_key),
                    Placement::Bottom,
                ))
                .accessibility_label(move || SharedString::from(i18n::tr(label_key)))
                .on_press(move |_: &()| state.set_appearance(mode))
                .child(glyph(icon, 14.0, move || {
                    if state.appearance.get() == mode {
                        theme::ink()
                    } else {
                        theme::quiet()
                    }
                })),
        );
    }
    tabs.into_element()
}

/// Recessed borderless `nsh add <crate>` pill in the collection masthead.
pub fn install_pill(state: SiteState, narrow: bool) -> AnyElement {
    dynamic(move || {
        let library = state.loading.get().unwrap_or_else(|| state.library.get());
        let cmd = library.install_command();
        let copy = state.install_copy.get();
        let outcome = crate::state::install_copy_outcome(copy.as_ref(), &cmd);
        let copied = outcome == Some(Outcome::Copied);
        let icon = if copied { Lucide::Check } else { Lucide::Copy };
        let icon_color: fn() -> AdaptiveColor = if copied { theme::success } else { theme::quiet };
        let hint = match outcome {
            Some(Outcome::Copied) => i18n::tr("install.copied_hint"),
            Some(Outcome::Requested) => i18n::tr("install.requested_hint"),
            None => i18n::tr("install.copy_hint"),
        };
        let label = match outcome {
            Some(Outcome::Copied) => i18n::tr_args("install.copied_a11y", &[("cmd", &cmd)]),
            Some(Outcome::Requested) => i18n::tr_args("install.requested_a11y", &[("cmd", &cmd)]),
            None => i18n::tr_args("install.copy_a11y", &[("cmd", &cmd)]),
        };
        let pressed_cmd = cmd.clone();
        let btn = nsh_base::button()
            .test_id("install-pill")
            .h(px(34.0))
            .max_w(px(if narrow { 180.0 } else { 360.0 }))
            .px(px(12.0))
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .rounded(px(RADIUS_MD))
            .bg(theme::raised())
            .hover(|s| s.bg(theme::inset()))
            .active(|s| s.opacity(0.84).scale(press_scale()))
            .focus_visible(focus)
            .transition()
            .duration(feedback_duration())
            .ease_out()
            .accessibility_label(label)
            .on_press(move |_: &()| state.copy_install(pressed_cmd.clone()));
        let btn = if narrow {
            btn.child(glyph(icon, 14.0, icon_color)).child(
                text(i18n::tr("install.short_label"))
                    .font_family(theme::sans())
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(12.0))
                    .line_height(px(18.0))
                    .number_of_lines(1)
                    .text_color(theme::ink()),
            )
        } else {
            btn.child(
                text("$")
                    .font_family(theme::mono())
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .text_color(theme::quiet()),
            )
            .child(
                text(cmd)
                    .min_w(px(0.0))
                    .font_family(theme::mono())
                    .font_weight(FontWeight::MEDIUM)
                    .text_size(px(11.5))
                    .line_height(px(16.0))
                    .number_of_lines(1)
                    .text_color(theme::ink()),
            )
            .child(glyph(icon, 14.0, icon_color))
        };
        view()
            .tooltip(text_tooltip(hint, Placement::Bottom))
            .child(btn)
            .into_element()
    })
    .into_element()
}

/// Clean inline license button in the collection masthead.
pub fn license_inline_button(
    value: impl Into<SharedString>,
    hint: impl Into<SharedString>,
    on_press: impl Fn(&()) + 'static,
) -> AnyElement {
    let label_text: SharedString = value.into();
    let a11y = i18n::tr_args("masthead.license_a11y", &[("license", &label_text)]);
    view()
        .tooltip(text_tooltip(hint, Placement::Bottom))
        .child(
            nsh_base::button()
                .test_id("masthead-license")
                .h(px(26.0))
                .px(px(4.0))
                .flex_row()
                .items_center()
                .rounded(px(RADIUS_SM))
                .hover(|s| s.bg(theme::raised()))
                .active(pressed)
                .focus_visible(focus)
                .accessibility_label(a11y)
                .on_press(on_press)
                .child(
                    text(label_text)
                        .font_family(theme::sans())
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .number_of_lines(1)
                        .text_color(theme::secondary_ink()),
                ),
        )
        .into_element()
}

/// Clean inline author link in the collection masthead (no "By" prefix clutter).
pub fn author_inline_link(
    author: impl Into<SharedString>,
    href: impl Into<SharedString>,
) -> AnyElement {
    let author_text: SharedString = author.into();
    let href_text: SharedString = href.into();
    let a11y = i18n::tr_args("masthead.author_a11y", &[("author", &author_text)]);
    nsh_base::link()
        .test_id("masthead-author")
        .href(Some(href_text))
        .h(px(26.0))
        .px(px(4.0))
        .flex_row()
        .items_center()
        .gap(px(3.0))
        .rounded(px(RADIUS_SM))
        .hover(|s| s.bg(theme::raised()))
        .active(pressed)
        .focus_visible(focus)
        .accessibility_label(a11y)
        .child(
            text(author_text)
                .font_family(theme::sans())
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(12.0))
                .line_height(px(18.0))
                .number_of_lines(1)
                .text_color(theme::secondary_ink()),
        )
        .child(glyph(Lucide::ArrowUpRight, 12.0, theme::quiet))
        .into_element()
}

/// Clean inline upstream repository link in the collection masthead.
pub fn source_inline_link(
    label: impl Into<SharedString>,
    tooltip_text: impl Into<SharedString>,
    href: impl Into<SharedString>,
) -> AnyElement {
    let label_text: SharedString = label.into();
    let href_text: SharedString = href.into();
    let a11y = i18n::tr_args("masthead.source_a11y", &[("label", &label_text)]);
    view()
        .tooltip(text_tooltip(tooltip_text, Placement::Bottom))
        .child(
            nsh_base::link()
                .test_id("masthead-source")
                .href(Some(href_text))
                .h(px(26.0))
                .px(px(4.0))
                .flex_row()
                .items_center()
                .gap(px(3.0))
                .rounded(px(RADIUS_SM))
                .hover(|s| s.bg(theme::raised()))
                .active(pressed)
                .focus_visible(focus)
                .accessibility_label(a11y)
                .child(
                    text(label_text)
                        .font_family(theme::sans())
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .number_of_lines(1)
                        .text_color(theme::secondary_ink()),
                )
                .child(glyph(Lucide::ArrowUpRight, 12.0, theme::quiet)),
        )
        .into_element()
}

pub fn author_chip_link(
    author: impl Into<SharedString>,
    href: impl Into<SharedString>,
) -> AnyElement {
    let author_text: SharedString = author.into();
    let href_text: SharedString = href.into();
    let a11y = i18n::tr_args("masthead.author_a11y", &[("author", &author_text)]);
    let prefix = i18n::tr("masthead.by_prefix");
    nsh_base::link()
        .test_id("masthead-author")
        .href(Some(href_text))
        .h(px(24.0))
        .px(px(9.0))
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(theme::line())
        .bg(theme::sheet())
        .hover(|s| s.bg(theme::accent_soft()).border_color(theme::primary()))
        .active(pressed)
        .focus_visible(focus)
        .accessibility_label(a11y)
        .child(
            text(prefix)
                .font_family(theme::sans())
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(11.0))
                .line_height(px(16.0))
                .text_color(theme::quiet()),
        )
        .child(
            text(author_text)
                .font_family(theme::sans())
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(11.0))
                .line_height(px(16.0))
                .number_of_lines(1)
                .text_color(theme::ink()),
        )
        .child(glyph(Lucide::ArrowUpRight, 11.0, theme::accent_ink))
        .into_element()
}

/// Borderless inline select trigger for the sidebar license-tier filter.
pub fn sidebar_select(
    trigger_id: &'static str,
    active: impl Fn() -> bool + Copy + 'static,
    caption: impl Fn() -> String + 'static,
) -> nsh_base::SelectElement {
    nsh_base::select()
        .w_full()
        .placement(Placement::Bottom)
        .offset(px(6.0))
        .backdrop_style(|s| s.bg(rgba(0x00000024)))
        .popup_style(|s| {
            s.min_w(px(220.0))
                .max_h(px(320.0))
                .p(px(6.0))
                .rounded(px(RADIUS_LG))
                .border_1()
                .border_color(theme::line())
                .bg(theme::popover())
                .shadow([BoxShadow {
                    offset_y: Points(8.0),
                    blur: Points(24.0),
                    spread: Points(-6.0),
                    color: rgba(0x0000001a).into(),
                    ..BoxShadow::default()
                }])
        })
        .item_style(|s| {
            s.px(px(10.0))
                .py(px(8.0))
                .rounded(px(RADIUS_SM))
                .font_family(theme::sans())
                .text_size(px(13.0))
                .text_color(theme::ink())
        })
        .item_class("focus:bg-muted selected:bg-secondary active:bg-secondary")
        .trigger(
            view()
                .test_id(trigger_id)
                .w_full()
                .h(px(32.0))
                .flex_row()
                .items_center()
                .justify_between()
                .px(px(8.0))
                .gap(px(8.0))
                .rounded(px(7.0))
                .bg(move || {
                    if active() {
                        theme::accent_soft()
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .hover(|s| s.bg(theme::inset()))
                .active(pressed)
                .focus_visible(focus)
                .child(glyph(Lucide::Scale, 14.0, theme::quiet))
                .child(
                    text(caption)
                        .flex_1()
                        .min_w(px(0.0))
                        .number_of_lines(1)
                        .font_family(theme::sans())
                        .text_size(px(13.0))
                        .text_color(move || {
                            if active() {
                                theme::ink()
                            } else {
                                theme::secondary_ink()
                            }
                        }),
                )
                .child(glyph(Lucide::ChevronDown, 13.0, theme::quiet)),
        )
}

const FOOTER_CONTROL_HEIGHT: f32 = 32.0;
const FOOTER_ICON_SIZE: f32 = 16.0;

fn footer_credit_text(value: String) -> AnyElement {
    text(value)
        .font_family(theme::sans())
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(11.0))
        .line_height(px(16.0))
        .number_of_lines(1)
        .text_color(theme::secondary_ink())
        .into_element()
}

/// Sidebar footer "Built with <NSH Logo>" badge link pointing to https://nsh.dev.
pub fn footer_nsh_credit() -> AnyElement {
    dynamic(move || {
        let template = i18n::tr("footer.built_with_template");
        let a11y = i18n::tr("footer.nsh_a11y");
        let (before, after) = template
            .split_once("%{logo}")
            .map(|(b, a)| (b.trim().to_owned(), a.trim().to_owned()))
            .unwrap_or_else(|| (template.clone(), String::new()));
        let mut link = nsh_base::link()
            .test_id("footer-nsh-link")
            .href(Some(crate::model::NSH_WEBSITE.into()))
            .min_w(px(90.0))
            .h(px(FOOTER_CONTROL_HEIGHT))
            .px(px(8.0))
            .flex_row()
            .items_center()
            .justify_center()
            .gap(px(5.0))
            .rounded(px(RADIUS_MD))
            .bg(theme::tile_selected())
            .hover(|s| s.bg(theme::inset()))
            .active(pressed)
            .focus_visible(focus)
            .accessibility_label(a11y);
        if !before.is_empty() {
            link = link.child(footer_credit_text(before));
        }
        link = link.child(nsh_icons_core::render_svg_view(
            ImageSrc::svg_markup(super::chrome_icons::NSH_LOGO_SVG),
            false,
            15.0,
            None,
        ));
        if !after.is_empty() {
            link = link.child(footer_credit_text(after));
        }
        view()
            .flex_shrink_0()
            .tooltip(text_tooltip("Native Shell — nsh.dev", Placement::Top))
            .child(link)
            .into_element()
    })
    .into_element()
}

/// Sidebar footer Licenses button (clean ghost text action aligned with GitHub icon).
pub fn footer_license_action() -> nsh_base::ButtonElement {
    nsh_base::button()
        .h(px(FOOTER_CONTROL_HEIGHT))
        .px(px(8.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS_MD))
        .bg(transparent_black())
        .hover(|s| s.bg(theme::inset()))
        .active(pressed)
        .focus_visible(focus)
        .accessibility_label(move || SharedString::from(i18n::tr("footer.licenses")))
        .child(
            text(move || i18n::tr("footer.licenses"))
                .font_family(theme::sans())
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(12.0))
                .line_height(px(16.0))
                .number_of_lines(1)
                .text_color(theme::secondary_ink()),
        )
}

/// Sidebar footer GitHub icon link using `ri/github-fill` from the Recommended sets.
pub fn footer_github_icon_link() -> AnyElement {
    view()
        .flex_shrink_0()
        .tooltip(text_tooltip_reactive(
            || i18n::tr("footer.github_a11y"),
            Placement::Top,
        ))
        .child(
            nsh_base::link()
                .test_id("footer-github-link")
                .href(Some(crate::model::REPOSITORY.into()))
                .w(px(FOOTER_CONTROL_HEIGHT))
                .h(px(FOOTER_CONTROL_HEIGHT))
                .px(px(0.0))
                .flex_row()
                .items_center()
                .justify_center()
                .rounded(px(RADIUS_MD))
                .bg(transparent_black())
                .hover(|s| s.bg(theme::inset()))
                .active(pressed)
                .focus_visible(focus)
                .accessibility_label(move || SharedString::from(i18n::tr("footer.github_a11y")))
                .child(glyph(
                    Remix::GithubFill,
                    FOOTER_ICON_SIZE,
                    theme::secondary_ink,
                )),
        )
        .into_element()
}

/// Quiet metadata chip for author, license or nshm capability.
pub fn meta_chip(value: impl Into<SharedString>, accented: bool) -> AnyElement {
    let label_text: SharedString = value.into();
    let bg = if accented {
        theme::accent_soft()
    } else {
        theme::raised()
    };
    let fg = if accented {
        theme::accent_ink()
    } else {
        theme::quiet()
    };
    view()
        .h(px(24.0))
        .px(px(9.0))
        .rounded(px(RADIUS_SM))
        .bg(bg)
        .items_center()
        .justify_center()
        .child(
            text(label_text)
                .font_family(if accented {
                    theme::mono()
                } else {
                    theme::sans()
                })
                .font_weight(if accented {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_size(px(11.0))
                .line_height(px(16.0))
                .number_of_lines(1)
                .text_color(fg),
        )
        .into_element()
}

pub fn small_action_reactive(value: impl Fn() -> String + 'static) -> nsh_base::ButtonElement {
    button_base(Tone::Ghost)
        .h(px(28.0))
        .px(px(8.0))
        .rounded(px(RADIUS_SM))
        .child(
            text(value)
                .font_family(theme::sans())
                .text_size(px(13.0))
                .line_height(px(18.0))
                .font_weight(FontWeight::MEDIUM)
                .number_of_lines(1)
                .text_color(theme::primary()),
        )
}

pub fn small_icon_button_reactive(
    icon: Glyph,
    description: impl Fn() -> String + 'static,
) -> nsh_base::ButtonElement {
    button_base(Tone::Ghost)
        .w(px(28.0))
        .h(px(28.0))
        .px(px(0.0))
        .rounded_full()
        .hit_slop(6.0)
        .accessibility_label(move || SharedString::from(description()))
        .child(glyph(icon, 15.0, theme::ink))
}

pub fn text_tooltip(
    value: impl Into<SharedString>,
    placement: Placement,
) -> nsh_base::TooltipElement {
    let label = value.into();
    text_tooltip_reactive(move || label.clone(), placement)
}

pub fn text_tooltip_reactive<T: Into<SharedString> + 'static>(
    value: impl Fn() -> T + 'static,
    placement: Placement,
) -> nsh_base::TooltipElement {
    tooltip()
        .delay(450.0)
        .placement(placement)
        .offset(Points(6.0))
        .margin(Points(8.0))
        .starting_class(Some("opacity-0".into()))
        .ending_class(Some("opacity-0".into()))
        .transition_opacity()
        .duration(motion::HOVER_MS)
        .child(
            view()
                .max_w(px(280.0))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(theme::line())
                .bg(theme::sheet())
                .px(px(10.0))
                .py(px(6.0))
                .shadow([BoxShadow {
                    offset_y: Points(4.0),
                    blur: Points(12.0),
                    spread: Points(-4.0),
                    color: rgba(0x09090b1c).into(),
                    ..BoxShadow::default()
                }])
                .child(
                    text(move || value().into())
                        .font_family(theme::sans())
                        .text_size(px(12.0))
                        .line_height(px(17.0))
                        .text_color(theme::ink()),
                ),
        )
}

fn tabs_base() -> nsh_base::TabsElement {
    nsh_base::tabs().flex_row().items_center().gap(px(4.0))
}

/// Native roving focus: arrows move focus; Enter/Space chooses a set.
pub fn set_navigation() -> nsh_base::ToolbarElement {
    nsh_base::toolbar()
        .axis(nsh_core::geometry::Axis::Vertical)
        .accessibility_label(move || SharedString::from(i18n::tr("nav.icon_sets")))
        .w_full()
        .flex_col()
        .gap(px(2.0))
}

pub fn segmented_tabs() -> nsh_base::TabsElement {
    tabs_base()
        .p(px(3.0))
        .rounded(px(RADIUS_MD))
        .bg(theme::raised())
        .indicator_style(|s| {
            s.top(px(3.0))
                .bottom(px(3.0))
                .rounded(px(RADIUS_SM))
                .bg(theme::tab_indicator())
        })
}

/// Minimal underline text tabs used in the slim 232px sidebar (no pill track).
pub fn underline_tabs() -> nsh_base::TabsElement {
    nsh_base::tabs()
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(14.0))
        .border_b_1()
        .border_color(theme::line())
        .indicator_style(|s| s.bottom_0().h(px(2.0)).bg(theme::ink()))
}

pub fn underline_tab(
    value: impl Fn() -> String + Copy + 'static,
    selected: impl Fn() -> bool + Copy + 'static,
) -> nsh_base::TabElement {
    nsh_base::tab()
        .selected(selected)
        .h(px(32.0))
        .px(px(2.0))
        .flex_row()
        .items_center()
        .justify_center()
        .hover(|s| s.opacity(0.85))
        .focus_visible(focus)
        .accessibility_label(move || SharedString::from(value()))
        .child(
            text(value)
                .font_family(theme::sans())
                .text_size(px(13.0))
                .line_height(px(18.0))
                .style_with(move |s| {
                    s.font_weight(if selected() {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                })
                .number_of_lines(1)
                .text_color(move || {
                    if selected() {
                        theme::ink()
                    } else {
                        theme::quiet()
                    }
                }),
        )
}

fn tab_base() -> nsh_base::TabElement {
    nsh_base::tab()
        .h(px(28.0))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .rounded(px(RADIUS_SM))
        .font_family(theme::sans())
        .hover(|s| s.opacity(0.84))
        .active(pressed)
        .focus_visible(focus)
}

pub fn set_row(
    name: &'static str,
    detail: String,
    count: String,
    selected: impl Fn() -> bool + Copy + 'static,
) -> nsh_base::ButtonElement {
    set_row_reactive(
        name,
        move || detail.clone(),
        move || count.clone(),
        selected,
    )
}

pub fn set_row_reactive(
    name: &'static str,
    detail: impl Fn() -> String + Clone + 'static,
    count: impl Fn() -> String + Clone + 'static,
    selected: impl Fn() -> bool + Copy + 'static,
) -> nsh_base::ButtonElement {
    let tooltip_detail = detail;
    let tooltip_count = count.clone();
    nsh_base::button()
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
        .active(pressed)
        .focus_visible(focus)
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .tooltip(text_tooltip_reactive(
                    move || format!("{name} ({}) — {}", tooltip_detail(), tooltip_count()),
                    if layout_rtl() {
                        Placement::Left
                    } else {
                        Placement::Right
                    },
                ))
                .child(
                    text(name)
                        .w_full()
                        .h(px(18.0))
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
                        .letter_spacing(theme::type_scale::ui_tracking())
                        .text_color(move || {
                            if selected() {
                                theme::ink()
                            } else {
                                theme::secondary_ink()
                            }
                        }),
                ),
        )
        .child(
            text(count)
                .font_family(theme::sans())
                .font_weight(FontWeight::NORMAL)
                .tabular_nums()
                .text_size(px(11.0))
                .line_height(px(15.0))
                .text_color(move || {
                    if selected() {
                        theme::secondary_ink()
                    } else {
                        theme::quiet()
                    }
                }),
        )
}

pub fn set_sheet() -> nsh_base::SheetElement {
    nsh_base::sheet()
        .side(move || {
            if layout_rtl() {
                Placement::Right
            } else {
                Placement::Left
            }
        })
        .popup_style(|s| {
            s.w_full()
                .max_w(px(272.0))
                .h_full()
                .bg(theme::sidebar())
                .border_e(px(1.0))
                .border_e_color(theme::line())
        })
        .backdrop_style(|s| s.bg(rgba(0x00000055)))
}

pub fn compact_segmented_tabs() -> nsh_base::TabsElement {
    nsh_base::tabs()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(px(RADIUS_MD))
        .bg(theme::raised())
        .indicator_style(|s| {
            s.top(px(2.0))
                .bottom(px(2.0))
                .rounded(px(RADIUS_SM))
                .bg(theme::tab_indicator())
        })
}

pub fn compact_option_tab(value: impl Into<SharedString>) -> nsh_base::TabElement {
    let value = value.into();
    nsh_base::tab()
        .h(px(24.0))
        .px(px(10.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS_SM))
        .font_family(theme::sans())
        .hover(|s| s.opacity(0.84))
        .active(pressed)
        .focus_visible(focus)
        .accessibility_label(value.clone())
        .child(
            text(value)
                .font_family(theme::sans())
                .text_size(px(12.0))
                .line_height(px(16.0))
                .font_weight(FontWeight::MEDIUM)
                .number_of_lines(1)
                .text_color(theme::ink()),
        )
}

pub fn compact_option_tab_reactive(
    value: impl Fn() -> String + Copy + 'static,
) -> nsh_base::TabElement {
    nsh_base::tab()
        .h(px(24.0))
        .px(px(10.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS_SM))
        .font_family(theme::sans())
        .hover(|s| s.opacity(0.84))
        .active(pressed)
        .focus_visible(focus)
        .accessibility_label(move || SharedString::from(value()))
        .child(
            text(value)
                .font_family(theme::sans())
                .text_size(px(12.0))
                .line_height(px(16.0))
                .font_weight(FontWeight::MEDIUM)
                .number_of_lines(1)
                .text_color(theme::ink()),
        )
}

pub fn option_tab(value: impl Into<SharedString>) -> nsh_base::TabElement {
    let value = value.into();
    tab_base()
        .flex_1()
        .hover(|s| s.bg(transparent_black()).opacity(0.85))
        .accessibility_label(value.clone())
        .child(control_label(value))
}

pub fn option_tab_reactive(value: impl Fn() -> String + Copy + 'static) -> nsh_base::TabElement {
    tab_base()
        .flex_1()
        .hover(|s| s.bg(transparent_black()).opacity(0.85))
        .accessibility_label(move || SharedString::from(value()))
        .child(control_label_reactive(value))
}

const ORIGINAL_SWATCH_LIGHT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 20 20"><circle cx="10" cy="10" r="9.25" fill="#f4f4f5"/><path d="M10 0.75A9.25 9.25 0 0 0 10 19.25Z" fill="#18181b"/><circle cx="10" cy="10" r="9.25" fill="none" stroke="#09090b" stroke-opacity="0.22" stroke-width="1"/></svg>"##;
const ORIGINAL_SWATCH_DARK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 20 20"><circle cx="10" cy="10" r="9.25" fill="#f4f4f5"/><path d="M10 0.75A9.25 9.25 0 0 0 10 19.25Z" fill="#18181b"/><circle cx="10" cy="10" r="9.25" fill="none" stroke="#ffffff" stroke-opacity="0.28" stroke-width="1"/></svg>"##;

pub fn original_color_option(
    checked: impl Fn() -> bool + Copy + 'static,
    choose: impl Fn() + 'static,
) -> nsh_base::RadioElement {
    nsh_base::radio()
        .test_id("color-original")
        .checked(checked)
        .accessibility_label(move || SharedString::from(i18n::tr("inspector.color_original_a11y")))
        .w(px(32.0))
        .h(px(32.0))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded_full()
        .hover(|s| s.bg(theme::raised()))
        .transition()
        .duration(feedback_duration())
        .ease_out()
        .focus_visible(focus)
        .on_change(move |checked: &bool| {
            if *checked {
                choose();
            }
        })
        .tooltip(text_tooltip_reactive(
            || i18n::tr("inspector.color_original_tooltip"),
            Placement::Top,
        ))
        .child(
            view()
                .size(px(26.0))
                .rounded_full()
                .border_2()
                .border_color(move || {
                    if checked() {
                        theme::ink()
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .items_center()
                .justify_center()
                .child(nsh_icons_core::render_svg_view(
                    move || {
                        ImageSrc::svg_markup(if dark() {
                            ORIGINAL_SWATCH_DARK
                        } else {
                            ORIGINAL_SWATCH_LIGHT
                        })
                    },
                    false,
                    18.0,
                    None,
                )),
        )
}

pub fn color_option(
    name_key: &'static str,
    hex: &'static str,
    channels: [u8; 3],
    checked: impl Fn() -> bool + Copy + 'static,
    choose: impl Fn() + 'static,
) -> nsh_base::RadioElement {
    let [r, g, b] = channels;
    let packed = (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b);
    nsh_base::radio()
        .checked(checked)
        .accessibility_label(move || {
            let name = i18n::tr(name_key);
            SharedString::from(i18n::tr_args(
                "inspector.color_swatch_a11y",
                &[("name", &name), ("hex", &hex)],
            ))
        })
        .w(px(32.0))
        .h(px(32.0))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded_full()
        .hover(|s| s.bg(theme::raised()))
        .transition()
        .duration(feedback_duration())
        .ease_out()
        .focus_visible(focus)
        .on_change(move |checked: &bool| {
            if *checked {
                choose();
            }
        })
        .child(
            view()
                .size(px(26.0))
                .rounded_full()
                .border_2()
                .border_color(move || {
                    if checked() {
                        theme::ink()
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .items_center()
                .justify_center()
                .child(
                    view()
                        .size(px(18.0))
                        .rounded_full()
                        .border_1()
                        .border_color(move || {
                            if dark() {
                                rgba(0xffffff33)
                            } else {
                                rgba(0x0000001e)
                            }
                        })
                        .bg(rgb(packed)),
                ),
        )
}

/// Borderless high-density gallery specimen tile (no resting box or repetitive category clutter).
pub fn catalog_tile(
    name: impl Fn() -> String + 'static,
    selected: impl Fn() -> bool + Copy + 'static,
    specimen: AnyElement,
) -> nsh_base::ButtonElement {
    nsh_base::button()
        .selected(selected)
        .w_full()
        .h(px(CATALOG_ROW_HEIGHT))
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.0))
        .px(px(8.0))
        .py(px(12.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(transparent_black())
        .bg(transparent_black())
        .selected_style(|s| {
            s.bg(theme::tile_selected())
                .border_color(theme::selection_line())
        })
        .hover(move |s| {
            s.bg(move || {
                if selected() {
                    theme::tile_selected()
                } else {
                    theme::tile_hover()
                }
            })
        })
        .focus_visible(|s| {
            s.z_index(2)
                .outline(px(2.0))
                .outline_color(theme::focus_ring())
                .outline_offset(px(-2.0))
        })
        .active(|s| s.bg(theme::tile_pressed()))
        .disabled_style(|s| s.opacity(0.4))
        .transition()
        .duration(feedback_duration())
        .ease_out()
        .child(
            view()
                .size(px(CATALOG_STAGE_SIZE))
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .child(specimen),
        )
        .child(
            text(name)
                .w_full()
                .h(px(17.0))
                .text_center()
                .number_of_lines(1)
                .font_family(theme::sans())
                .style_with(move |s| {
                    s.font_weight(if selected() {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                })
                .text_size(px(12.0))
                .line_height(px(17.0))
                .letter_spacing(px(-0.05))
                .text_color(move || {
                    if selected() {
                        theme::ink()
                    } else {
                        theme::secondary_ink()
                    }
                }),
        )
}

/// Specimen renderer: floats cleanly on the card; fixed-paint artwork gets a
/// warm archival paper backing only when dark mode would obscure dark ink.
/// Any animated icon (Kubai, Line MD, SVG Loaders, Heroicons Animated, Lucide
/// Animated, AnimateIcons, Meteocons, SVG Spinners, Struq, EOS) plays natively on hover.
pub fn catalog_image(
    state: SiteState,
    item: Memo<Option<Item>>,
    source: Memo<Thumbnail>,
    animation: Memo<Option<Item>>,
    active: Memo<bool>,
    hooks: nsh_icons_core::animation::PlaybackHooks,
) -> View {
    let cell_owner = Owner::current();
    let hover_ready = computed(move || {
        if !cell_owner.is_live() {
            return false;
        }
        let Some(item) = animation.try_get().flatten() else {
            return false;
        };
        if !cell_owner.is_live() {
            return false;
        }
        // Short-circuit before reading global `chunk_rev` once payload chunks are resident.
        if item.is_preview_ready(state.store, true) {
            return true;
        }
        let _chk = state.store.chunk_rev.get();
        false
    });
    let player_visible = hooks.visible;
    let thumb_key = move || {
        if cell_owner.is_live() {
            item.try_get().flatten()
        } else {
            None
        }
    };
    let thumb_src = move || {
        if !cell_owner.is_live() {
            return None;
        }
        source.try_get().and_then(|t| t.ready.then_some(t.source))
    };
    let thumb_raster =
        move || cell_owner.is_live() && source.try_get().is_some_and(|t| t.supersample);
    let thumb_hidden = move || !cell_owner.is_live() || player_visible.try_get() == Some(true);
    let is_layered_thumb = move || {
        cell_owner.is_live()
            && item
                .try_get()
                .flatten()
                .is_some_and(|it| it.library.kind() == crate::store::CollectionKind::KubaiLayered)
    };
    // Snap both edges relative to the center so moving cells keep the same SVG raster size.
    let layered_catalog_box = || {
        let side = nsh_icons_kubai::layered_bleed_bounds(CATALOG_ICON_SIZE).0;
        2.0 * round_to_nearest_pixel(px(side * 0.5)).0
    };
    let thumbnail = nsh_icons_core::reactive_keyed_svg_view::<Option<Item>>(
        thumb_key,
        thumb_src,
        thumb_raster,
        thumb_hidden,
    )
    .style_with(move |s| {
        let sz = if is_layered_thumb() {
            layered_catalog_box()
        } else {
            CATALOG_ICON_SIZE
        };
        s.w(px(sz)).h(px(sz))
    });
    let placeholder = view()
        .size(px(28.0))
        .rounded(px(RADIUS_SM))
        .bg(theme::raised())
        .absolute()
        .top(px(10.0))
        .left(px(10.0))
        .style_with(move |s| {
            let ready = cell_owner.is_live() && source.try_get().is_some_and(|t| t.ready);
            s.opacity(if ready { 0.0 } else { 0.7 })
        });
    view()
        .test_id("catalog-thumbnail")
        .size(px(48.0))
        .rounded(px(RADIUS_MD))
        .items_center()
        .justify_center()
        .bg(move || {
            let (fixed, white) = if cell_owner.is_live() {
                source
                    .try_get()
                    .map_or((false, false), |t| (t.fixed_paint, t.white_paint))
            } else {
                (false, false)
            };
            if white {
                if dark() {
                    rgba(0x00000000)
                } else {
                    theme::dark_stage()
                }
            } else if dark() && fixed {
                theme::paper_stage()
            } else {
                rgba(0x00000000)
            }
        })
        .relative()
        .accessible(false)
        .pointer_events(nsh_core::PointerEvents::None)
        .child(placeholder)
        .child(thumbnail)
        .child(dynamic(move || {
            if !cell_owner.is_live() {
                return view().into_element();
            }
            if untracked(|| player_visible.try_get()) == Some(true) {
                let _ = player_visible.try_set(false);
            }
            let Some(item) = animation.try_get().flatten() else {
                return view().into_element();
            };
            if !cell_owner.is_live() || hover_ready.try_get() != Some(true) {
                return view().into_element();
            }
            let kind = item.library.kind();
            let kubai_variant = if kind == crate::store::CollectionKind::KubaiLayered {
                state.variant.get()
            } else {
                crate::model::KubaiVariant::Color
            };
            let (line_variant, line_shape) = if kind == crate::store::CollectionKind::KubaiLine {
                (state.line_variant.get(), state.grid_line_shape.get())
            } else {
                (
                    crate::model::KubaiLineVariant::Outline,
                    nsh_icons_kubai::line::LineShape::ROUND,
                )
            };
            let style = crate::model::PreviewStyle::grid_with_styles(
                theme::ink_rgb(),
                dark(),
                kubai_variant,
                line_variant,
                line_shape,
            );
            let live_active = move || cell_owner.is_live() && active.try_get() == Some(true);
            let Some(player) = item.hover_animated_view(state.store, style, live_active, hooks)
            else {
                return view().into_element();
            };
            let (anim_size, anim_offset) = if kind == crate::store::CollectionKind::KubaiLayered {
                let box_sz = layered_catalog_box();
                (box_sz, (CATALOG_STAGE_SIZE - box_sz) * 0.5)
            } else {
                (CATALOG_ICON_SIZE, CATALOG_ANIM_OFFSET)
            };
            player
                .test_id("catalog-animation")
                .size(px(anim_size))
                .absolute()
                .top(px(anim_offset))
                .left(px(anim_offset))
                .style_with(move |s| {
                    let show = cell_owner.is_live() && player_visible.try_get() == Some(true);
                    s.opacity(if show { 1.0 } else { 0.0 })
                })
                .into_element()
        }))
}

pub fn search_field(
    value: Signal<String>,
    change: impl Fn(String) + Copy + 'static,
    input: ElementRef,
) -> AnyElement {
    let field = nsh_base::input()
        .test_id("search-input")
        .element_ref(&input)
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .font_family(theme::sans())
        .text_size(px(14.0))
        .text_color(theme::ink())
        .value(move || value.get())
        .placeholder(move || i18n::tr("search.placeholder"))
        .placeholder_color(move || color(theme::quiet()))
        .caret_color(move || color(theme::primary()))
        .return_key_type(ReturnKeyType::Search)
        .label(move || SharedString::from(i18n::tr("search.a11y")))
        .on_change(move |text: &str| change(text.to_owned()));
    view()
        .w_full()
        .h(px(38.0))
        .flex_row()
        .items_center()
        .px(px(14.0))
        .gap(px(9.0))
        .rounded(px(RADIUS_LG))
        .bg(theme::raised())
        .hover(|s| s.bg(theme::inset()))
        .focus_within(|s| {
            s.bg(theme::sheet())
                .outline(px(2.0))
                .outline_color(theme::focus_ring())
                .outline_offset(px(-1.0))
        })
        .child(glyph(Lucide::Search, 16.0, theme::quiet))
        .child(field)
        .child(when(
            move || value.with(|text| text.is_empty()) && window().width.0 >= 520.0,
            move || {
                view()
                    .flex_shrink_0()
                    .size(px(20.0))
                    .rounded(px(5.0))
                    .border_1()
                    .border_color(theme::line())
                    .bg(theme::sheet())
                    .items_center()
                    .justify_center()
                    .child(
                        text("/")
                            .font_family(theme::mono())
                            .text_size(px(11.0))
                            .text_color(theme::quiet()),
                    )
            },
        ))
        .child(when(
            move || !value.with(|text| text.is_empty()),
            move || {
                small_icon_button_reactive(Lucide::X, || i18n::tr("search.clear"))
                    .test_id("search-clear")
                    .on_press(move |_: &()| change(String::new()))
            },
        ))
        .into_element()
}

pub fn select_empty_state(message: impl Fn() -> String + 'static) -> View {
    view()
        .w_full()
        .py(px(16.0))
        .px(px(12.0))
        .items_center()
        .justify_center()
        .child(
            text(message)
                .font_family(theme::sans())
                .text_size(px(12.0))
                .line_height(px(16.0))
                .text_color(theme::quiet()),
        )
}

pub fn select(
    trigger_id: &'static str,
    active: impl Fn() -> bool + Copy + 'static,
    caption: impl Fn() -> String + 'static,
) -> nsh_base::SelectElement {
    nsh_base::select()
        .placement(Placement::Bottom)
        .offset(px(6.0))
        .backdrop_style(|s| s.bg(rgba(0x00000024)))
        .popup_style(|s| {
            s.min_w(px(236.0))
                .max_h(px(360.0))
                .p(px(6.0))
                .rounded(px(RADIUS_LG))
                .border_1()
                .border_color(theme::line())
                .bg(theme::popover())
                .shadow([BoxShadow {
                    offset_y: Points(8.0),
                    blur: Points(24.0),
                    spread: Points(-6.0),
                    color: rgba(0x0000001a).into(),
                    ..BoxShadow::default()
                }])
        })
        .search_style(|s| {
            s.w_full()
                .h(px(32.0))
                .px(px(10.0))
                .mb(px(6.0))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(theme::line())
                .bg(theme::raised())
                .font_family(theme::sans())
                .text_size(px(13.0))
                .text_color(theme::ink())
                .placeholder_color(theme::quiet())
                .caret_color(theme::ink())
        })
        .empty(select_empty_state(|| i18n::tr("category.no_matches")))
        .item_style(|s| {
            s.px(px(10.0))
                .py(px(8.0))
                .rounded(px(RADIUS_SM))
                .font_family(theme::sans())
                .text_size(px(13.0))
                .text_color(theme::ink())
        })
        .item_class("focus:bg-muted selected:bg-secondary active:bg-secondary")
        .trigger(
            view()
                .test_id(trigger_id)
                .h(px(30.0))
                .px(px(9.0))
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .rounded(px(7.0))
                .bg(move || {
                    if active() {
                        theme::accent_soft()
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .hover(|s| s.bg(theme::raised()))
                .active(pressed)
                .focus_visible(focus)
                .child(
                    text(caption)
                        .number_of_lines(1)
                        .font_family(theme::sans())
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(13.0))
                        .text_color(move || {
                            if active() {
                                theme::ink()
                            } else {
                                theme::secondary_ink()
                            }
                        }),
                )
                .child(glyph(Lucide::ChevronDown, 14.0, theme::quiet)),
        )
}

pub fn inspector() -> nsh_base::SheetElement {
    nsh_base::sheet()
        .side(move || {
            if layout_rtl() {
                Placement::Left
            } else {
                Placement::Right
            }
        })
        .popup_style(|s| {
            s.w_full()
                .max_w(px(INSPECTOR_WIDTH))
                .h_full()
                .flex_col()
                .bg(theme::sheet())
                .border_s(px(1.0))
                .border_s_color(theme::line())
        })
        .backdrop_style(|s| s.bg(rgba(0x09090b55)))
}

pub fn toast_layer(state: SiteState) -> AnyElement {
    let stack_state = state.toast.stack_state();
    view()
        .test_id("toast-layer")
        .absolute()
        .bottom(px(16.0))
        .left_0()
        .right_0()
        .px(px(16.0))
        .flex_col()
        .items_center()
        .pointer_events(PointerEvents::BoxNone)
        .child(
            toast_stack()
                .placement(Anchor::BottomCenter)
                .state(stack_state)
                .on_cancel(move || {
                    if let Some(id) = state
                        .toast
                        .shown
                        .with(|shown| shown.last().map(|(id, _, _)| *id))
                    {
                        state.toast.dismiss(id);
                    }
                })
                .w_full()
                .max_w(px(420.0))
                .child(each(
                    state.toast.shown,
                    |(id, _, _)| *id,
                    move |item, _| {
                        let (id, data, status) = item.get();
                        let message_key = data.message;
                        toast()
                            .transition_status(status)
                            .accessibility_label(move || {
                                let msg = i18n::tr(message_key);
                                Some(SharedString::from(i18n::tr_args(
                                    "toast.undo_a11y",
                                    &[("message", &msg)],
                                )))
                            })
                            .on_dismiss_request(move || state.toast.dismiss(id))
                            .starting_class(Some("opacity-0 translate-y-2".into()))
                            .ending_class(Some("opacity-0 translate-y-1".into()))
                            .transition_all()
                            .duration(motion::ENTER_MS)
                            .ease_out()
                            .w_full()
                            .min_h(px(42.0))
                            .px(px(12.0))
                            .py(px(8.0))
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .rounded(px(RADIUS_MD))
                            .border_1()
                            .border_color(theme::line())
                            .bg(theme::sheet())
                            .shadow([BoxShadow {
                                offset_y: Points(6.0),
                                blur: Points(18.0),
                                spread: Points(-6.0),
                                color: rgba(0x09090b22).into(),
                                ..BoxShadow::default()
                            }])
                            .child(
                                view()
                                    .size(px(24.0))
                                    .flex_shrink_0()
                                    .rounded(px(RADIUS_SM))
                                    .bg(theme::accent_soft())
                                    .items_center()
                                    .justify_center()
                                    .child(glyph(Lucide::Check, 13.0, theme::accent_ink)),
                            )
                            .child(
                                text(move || i18n::tr(message_key))
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .number_of_lines(1)
                                    .font_family(theme::sans())
                                    .text_size(px(13.0))
                                    .line_height(px(18.0))
                                    .text_color(theme::ink()),
                            )
                            .child(
                                small_action_reactive(|| i18n::tr("toast.undo"))
                                    .on_press(move |_: &()| state.undo_filters(id, &data)),
                            )
                            .child(
                                small_icon_button_reactive(Lucide::X, || {
                                    i18n::tr("toast.dismiss_a11y")
                                })
                                .on_press(move |_: &()| state.toast.dismiss(id)),
                            )
                    },
                )),
        )
        .into_element()
}

pub fn inline_external_link(
    value: impl Into<SharedString>,
    href: impl Into<SharedString>,
) -> nsh_base::LinkElement {
    nsh_base::link()
        .href(Some(href.into()))
        .h(px(24.0))
        .flex_row()
        .items_center()
        .gap(px(3.0))
        .hit_slop(4.0)
        .hover(|s| s.opacity(0.72))
        .active(|s| s.opacity(0.45))
        .focus_visible(focus)
        .child(
            text(value.into())
                .font_family(theme::sans())
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(12.0))
                .line_height(px(16.0))
                .text_color(theme::primary()),
        )
        .child(glyph(Lucide::ArrowUpRight, 12.0, theme::primary))
}

pub fn link_block(
    value: impl Into<SharedString>,
    href: impl Into<SharedString>,
) -> nsh_base::LinkElement {
    nsh_base::link()
        .href(Some(href.into()))
        .w_full()
        .h(px(30.0))
        .flex_row()
        .items_center()
        .justify_start()
        .gap(px(5.0))
        .hover(|s| s.opacity(0.72))
        .active(|s| s.opacity(0.45))
        .focus_visible(focus)
        .child(
            text(value.into())
                .font_family(theme::sans())
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(13.0))
                .line_height(px(18.0))
                .text_color(theme::primary()),
        )
        .child(glyph(Lucide::ArrowUpRight, 13.0, theme::primary))
}

/// Renders a tree-shaken UI glyph in the active theme colour using unified Web AA.
pub fn glyph(icon: Glyph, size: f32, paint: impl Fn() -> AdaptiveColor + 'static) -> AnyElement {
    dynamic(move || {
        let _appearance = dark();
        let rgb = color(paint()).to_rgb();
        let byte = |channel: f32| (channel.clamp(0.0, 1.0) * 255.0).round() as u8;
        let hex = format!(
            "%23{:02x}{:02x}{:02x}",
            byte(rgb.r),
            byte(rgb.g),
            byte(rgb.b)
        );
        let recolored = icon.data_uri().replace("currentColor", &hex);
        nsh_icons_core::render_svg_view(ImageSrc::from(recolored), false, size, None)
    })
    .into_element()
}
