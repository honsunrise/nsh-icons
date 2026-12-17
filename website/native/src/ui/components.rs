//! Warm Light Gallery UI kit.
//!
//! Official NSH controls own focus, keyboard navigation, overlay lifecycles and
//! virtualization; this module defines the gallery's archival paper surfaces,
//! restrained terracotta signal, hairline borders and tactile micro-interactions.

use super::thumbnails::Thumbnail;
use crate::{clipboard::Outcome, model::Item, state::SiteState, theme};
use nsh_base::{Anchor, toast, toast_stack, tooltip};
use nsh_core::{
    element::{AdaptiveColor, BoxShadow, ImageSrc, StyleRefinement},
    prelude::*,
};
use nsh_icons_core::Glyph;
use super::chrome_icons::Lucide;

pub const HIT: f32 = 42.0;
pub const PANEL_PAD: f32 = 24.0;
pub const INSPECTOR_WIDTH: f32 = 520.0;
pub const CATALOG_ICON_SIZE: f32 = 34.0;
const CATALOG_ROW_HEIGHT: f32 = 144.0;
const CATALOG_COLUMN_MAX: f32 = 186.0;

pub const RADIUS_SM: f32 = 6.0;
pub const RADIUS_MD: f32 = 10.0;
pub const RADIUS_LG: f32 = 14.0;

pub mod motion {
    pub const PRESS_MS: f32 = 120.0;
    pub const HOVER_MS: f32 = 120.0;
    pub const ENTER_MS: f32 = 180.0;
    pub const EMPTY_MS: f32 = 260.0;
}

fn focus(style: StyleRefinement) -> StyleRefinement {
    style
        .outline(px(2.0))
        .outline_color(theme::primary())
        .outline_offset(px(2.0))
}

fn pressed(style: StyleRefinement) -> StyleRefinement {
    style.opacity(0.8)
}

fn feedback_duration() -> f32 {
    if reduce_motion() { 0.0 } else { motion::PRESS_MS }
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
        .focus(focus)
        .transition()
        .duration(feedback_duration())
        .ease_out()
        .disabled_style(|s| s.opacity(0.45).scale(1.0));
    match tone {
        Tone::Primary => button
            .bg(theme::primary())
            .hover(|s| s.opacity(0.92))
            .active(|s| s.scale(press_scale())),
        Tone::Secondary => button
            .bg(theme::sheet())
            .border_1()
            .border_color(theme::line())
            .hover(|s| s.bg(theme::raised()))
            .active(|s| s.opacity(0.82).scale(press_scale())),
        Tone::Ghost => button
            .bg(transparent_black())
            .hover(|s| s.bg(theme::raised()))
            .active(|s| s.opacity(0.74).scale(press_scale())),
    }
}

pub fn label(value: impl Into<SharedString>) -> AnyElement {
    text(value.into())
        .font_family(theme::sans())
        .text_size(px(13.0))
        .line_height(px(18.0))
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

pub fn action(value: impl Into<SharedString>) -> nsh_base::ButtonElement {
    button_base(Tone::Secondary).child(control_label(value))
}

pub fn action_with_icon(value: &'static str, icon: Glyph) -> nsh_base::ButtonElement {
    button_base(Tone::Secondary)
        .child(glyph(icon, 16.0, theme::ink))
        .child(control_label(value))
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

pub fn primary_action_reactive(
    value: impl Fn() -> &'static str + 'static,
    icon: Glyph,
) -> nsh_base::ButtonElement {
    button_base(Tone::Primary)
        .child(glyph(icon, 16.0, theme::primary_ink))
        .child(
            text(value)
                .font_family(theme::sans())
                .text_size(px(14.0))
                .line_height(px(18.0))
                .font_weight(FontWeight::SEMIBOLD)
                .number_of_lines(1)
                .text_color(theme::primary_ink()),
        )
}

pub fn icon_button(icon: Glyph, description: &'static str) -> nsh_base::ButtonElement {
    button_base(Tone::Ghost)
        .w(px(HIT))
        .px(px(0.0))
        .accessibility_label(description)
        .child(glyph(icon, 18.0, theme::ink))
}

/// Tactile Light/Dark gallery theme switcher.
pub fn theme_toggle() -> AnyElement {
    dynamic(move || {
        let is_dark = dark();
        let icon = if is_dark { Lucide::Sun } else { Lucide::Moon };
        let hint = if is_dark {
            "Switch to warm light theme"
        } else {
            "Switch to dark studio theme"
        };
        view()
            .tooltip(text_tooltip(hint, Placement::Bottom))
            .child(
                button_base(Tone::Secondary)
                    .test_id("theme-toggle")
                    .w(px(HIT))
                    .px(px(0.0))
                    .accessibility_label(hint)
                    .on_press(move |_: &()| theme::toggle_appearance())
                    .child(glyph(icon, 17.0, theme::ink)),
            )
            .into_element()
    })
    .into_element()
}

/// Interactive `nsh add <crate>` pill in the collection masthead.
pub fn install_pill(state: SiteState) -> AnyElement {
    dynamic(move || {
        let library = state.loading.get().unwrap_or_else(|| state.library.get());
        let cmd = library.install_command();
        let copy = state.install_copy.get();
        let outcome = crate::state::install_copy_outcome(copy.as_ref(), &cmd);
        let copied = outcome == Some(Outcome::Copied);
        let icon = if copied { Lucide::Check } else { Lucide::Copy };
        let icon_color: fn() -> AdaptiveColor = if copied {
            theme::primary
        } else {
            theme::quiet
        };
        let hint = match outcome {
            Some(Outcome::Copied) => "Install command copied",
            Some(Outcome::Requested) => "Copy requested — paste to verify",
            None => "Copy nsh add command",
        };
        let label = match outcome {
            Some(Outcome::Copied) => format!("Install command copied: {cmd}"),
            Some(Outcome::Requested) => format!("Copy requested: {cmd}"),
            None => format!("Copy install command: {cmd}"),
        };
        let pressed = cmd.clone();
        view()
            .tooltip(text_tooltip(hint, Placement::Bottom))
            .child(
                button_base(Tone::Secondary)
                    .test_id("install-pill")
                    .px(px(12.0))
                    .gap(px(8.0))
                    .accessibility_label(label)
                    .on_press(move |_: &()| state.copy_install(pressed.clone()))
                    .child(
                        text("$")
                            .font_family(theme::mono())
                            .text_size(px(12.0))
                            .text_color(theme::primary()),
                    )
                    .child(
                        text(cmd)
                            .font_family(theme::mono())
                            .text_size(px(12.0))
                            .line_height(px(18.0))
                            .number_of_lines(1)
                            .text_color(theme::ink()),
                    )
                    .child(glyph(icon, 14.0, icon_color)),
            )
            .into_element()
    })
    .into_element()
}

/// Clickable license chip in the collection masthead that opens the in-app reader.
pub fn license_chip_button(
    value: impl Into<SharedString>,
    hint: impl Into<SharedString>,
    on_press: impl Fn(&()) + 'static,
) -> AnyElement {
    let label_text: SharedString = value.into();
    view()
        .tooltip(text_tooltip(hint, Placement::Bottom))
        .child(
            nsh_base::button()
                .test_id("masthead-license")
                .h(px(24.0))
                .px(px(9.0))
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(theme::line())
                .bg(theme::sheet())
                .hover(|s| s.bg(theme::accent_soft()).border_color(theme::primary()))
                .active(pressed)
                .focus(focus)
                .accessibility_label(format!("Inspect license: {label_text}"))
                .on_press(on_press)
                .child(glyph(Lucide::Scale, 12.0, theme::accent_ink))
                .child(
                    text(label_text)
                        .font_family(theme::sans())
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(11.0))
                        .line_height(px(16.0))
                        .number_of_lines(1)
                        .text_color(theme::ink()),
                ),
        )
        .into_element()
}

pub fn author_chip_link(
    author: impl Into<SharedString>,
    href: impl Into<SharedString>,
) -> AnyElement {
    let author_text: SharedString = author.into();
    let href_text: SharedString = href.into();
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
        .focus(focus)
        .accessibility_label(format!("Author homepage: {author_text}"))
        .child(
            text("By")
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

pub fn source_chip_link(
    label: impl Into<SharedString>,
    href: impl Into<SharedString>,
) -> AnyElement {
    let label_text: SharedString = label.into();
    let href_text: SharedString = href.into();
    nsh_base::link()
        .test_id("masthead-source")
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
        .focus(focus)
        .accessibility_label(format!("Open upstream repository: {label_text}"))
        .child(
            text(label_text)
                .font_family(theme::mono())
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(11.0))
                .line_height(px(16.0))
                .number_of_lines(1)
                .text_color(theme::ink()),
        )
        .child(glyph(Lucide::ArrowUpRight, 11.0, theme::accent_ink))
        .into_element()
}

/// Compact full-width select trigger used for the sidebar license-tier filter.
pub fn sidebar_select(
    trigger_id: &'static str,
    caption: impl Fn() -> String + 'static,
) -> nsh_base::SelectElement {
    nsh_base::select()
        .w_full()
        .placement(Placement::Bottom)
        .offset(px(6.0))
        .backdrop_style(|s| s.bg(rgba(0x09090b33)))
        .popup_style(|s| {
            s.min_w(px(236.0))
                .max_h(px(320.0))
                .p(px(6.0))
                .rounded(px(RADIUS_LG))
                .border_1()
                .border_color(theme::line())
                .bg(theme::popover())
                .shadow([BoxShadow {
                    offset_y: Points(8.0),
                    blur: Points(24.0),
                    spread: Points(-8.0),
                    color: rgba(0x09090b24).into(),
                    ..BoxShadow::default()
                }])
        })
        .item_class("focus:bg-muted selected:bg-accent active:bg-secondary")
        .item_style(|s| {
            s.px(px(12.0))
                .py(px(9.0))
                .rounded(px(RADIUS_SM))
                .font_family(theme::sans())
                .text_size(px(13.0))
                .text_color(theme::ink())
        })
        .trigger(
            view()
                .test_id(trigger_id)
                .w_full()
                .h(px(36.0))
                .flex_row()
                .items_center()
                .justify_between()
                .px(px(11.0))
                .gap(px(8.0))
                .rounded(px(RADIUS_MD))
                .border_1()
                .border_color(theme::line())
                .bg(theme::sheet())
                .hover(|s| s.bg(theme::raised()))
                .active(pressed)
                .focus(focus)
                .child(glyph(Lucide::Scale, 14.0, theme::quiet))
                .child(
                    text(caption)
                        .flex_1()
                        .min_w(px(0.0))
                        .number_of_lines(1)
                        .font_family(theme::sans())
                        .text_size(px(12.0))
                        .text_color(theme::ink()),
                )
                .child(glyph(Lucide::ChevronDown, 14.0, theme::quiet)),
        )
}

/// Sidebar footer text button matching `small_link` rhythm for in-app sheets.
pub fn footer_action(value: impl Into<SharedString>) -> nsh_base::ButtonElement {
    let label_text: SharedString = value.into();
    nsh_base::button()
        .w_full()
        .h(px(24.0))
        .flex_row()
        .items_center()
        .justify_start()
        .gap(px(6.0))
        .hit_slop(6.0)
        .hover(|s| s.opacity(0.68))
        .active(|s| s.opacity(0.42))
        .focus(focus)
        .accessibility_label(label_text.clone())
        .child(
            text(label_text)
                .font_family(theme::sans())
                .text_size(px(12.0))
                .text_left()
                .text_color(theme::quiet()),
        )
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
                .font_family(if accented { theme::mono() } else { theme::sans() })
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

pub fn small_action(value: impl Into<SharedString>) -> nsh_base::ButtonElement {
    button_base(Tone::Ghost)
        .h(px(28.0))
        .px(px(8.0))
        .rounded(px(RADIUS_SM))
        .child(
            text(value.into())
                .font_family(theme::sans())
                .text_size(px(13.0))
                .line_height(px(18.0))
                .font_weight(FontWeight::MEDIUM)
                .number_of_lines(1)
                .text_color(theme::primary()),
        )
}

pub fn small_icon_button(icon: Glyph, description: &'static str) -> nsh_base::ButtonElement {
    button_base(Tone::Ghost)
        .w(px(28.0))
        .h(px(28.0))
        .px(px(0.0))
        .rounded_full()
        .hit_slop(6.0)
        .accessibility_label(description)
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
        .accessibility_label("Icon sets")
        .w_full()
        .flex_col()
        .gap(px(2.0))
}

pub fn segmented_tabs() -> nsh_base::TabsElement {
    tabs_base()
        .p(px(3.0))
        .rounded(px(RADIUS_MD))
        .bg(theme::raised())
        .border_1()
        .border_color(theme::line())
        .indicator_style(|s| {
            s.top(px(3.0))
                .bottom(px(3.0))
                .rounded(px(7.0))
                .bg(theme::sheet())
                .shadow([BoxShadow {
                    offset_y: Points(1.0),
                    blur: Points(3.0),
                    spread: Points(0.0),
                    color: rgba(0x09090b16).into(),
                    ..BoxShadow::default()
                }])
        })
}

fn tab_base() -> nsh_base::TabElement {
    nsh_base::tab()
        .h(px(32.0))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .rounded(px(7.0))
        .font_family(theme::sans())
        .hover(|s| s.opacity(0.84))
        .active(pressed)
        .focus(focus)
}

pub fn set_row(
    name: &'static str,
    detail: String,
    count: String,
    accented_count: bool,
) -> nsh_base::ButtonElement {
    nsh_base::button()
        .w_full()
        .h(px(40.0))
        .px(px(10.0))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .rounded(px(RADIUS_MD))
        .selected_style(|s| s.bg(theme::accent_soft()))
        .hover(|s| s.bg(theme::raised()))
        .active(pressed)
        .focus(focus)
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .tooltip(text_tooltip(
                    format!("{name} ({detail}) — {count}"),
                    Placement::Right,
                ))
                .child(
                    text(name)
                        .w_full()
                        .number_of_lines(1)
                        .font_family(theme::sans())
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(13.0))
                        .line_height(px(18.0))
                        .text_color(theme::ink()),
                ),
        )
        .child(
            text(count)
                .font_family(theme::mono())
                .font_weight(if accented_count {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .tabular_nums()
                .text_size(px(11.0))
                .text_color(if accented_count {
                    theme::accent_ink()
                } else {
                    theme::quiet()
                }),
        )
}

pub fn set_sheet() -> nsh_base::SheetElement {
    nsh_base::sheet()
        .side(Placement::Left)
        .popup_style(|s| {
            s.w_full()
                .max_w(px(312.0))
                .h_full()
                .bg(theme::background())
                .p(px(20.0))
                .border_r_1()
                .border_color(theme::line())
        })
        .backdrop_style(|s| s.bg(rgba(0x09090b66)))
}

pub fn compact_segmented_tabs() -> nsh_base::TabsElement {
    nsh_base::tabs()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(px(8.0))
        .bg(theme::raised())
        .border_1()
        .border_color(theme::line())
        .indicator_style(|s| {
            s.top(px(2.0))
                .bottom(px(2.0))
                .rounded(px(6.0))
                .bg(theme::sheet())
                .shadow([BoxShadow {
                    offset_y: Points(1.0),
                    blur: Points(2.0),
                    spread: Points(0.0),
                    color: rgba(0x09090b16).into(),
                    ..BoxShadow::default()
                }])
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
        .rounded(px(6.0))
        .font_family(theme::sans())
        .hover(|s| s.opacity(0.84))
        .active(pressed)
        .focus(focus)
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

pub fn option_tab(value: impl Into<SharedString>) -> nsh_base::TabElement {
    let value = value.into();
    tab_base()
        .flex_1()
        .hover(|s| s.bg(transparent_black()).opacity(0.85))
        .accessibility_label(value.clone())
        .child(control_label(value))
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
        .checked_style(|s| s.bg(theme::accent_soft()).border_color(theme::primary()))
        .accessibility_label("Original library default color")
        .w(px(36.0))
        .h(px(36.0))
        .flex_shrink_0()
        .relative()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(transparent_black())
        .hover(|s| s.bg(theme::raised()))
        .transition()
        .duration(feedback_duration())
        .ease_out()
        .focus(focus)
        .on_change(move |checked: &bool| {
            if *checked {
                choose();
            }
        })
        .tooltip(text_tooltip("Original (library default)", Placement::Top))
        .child(
            svg(move || {
                ImageSrc::svg_markup(if dark() {
                    ORIGINAL_SWATCH_DARK
                } else {
                    ORIGINAL_SWATCH_LIGHT
                })
            })
            .size(px(20.0))
            .accessible(false),
        )
}

pub fn color_option(
    name: &'static str,
    hex: &'static str,
    channels: [u8; 3],
    checked: impl Fn() -> bool + Copy + 'static,
    choose: impl Fn() + 'static,
) -> nsh_base::RadioElement {
    let [r, g, b] = channels;
    let packed = (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b);
    nsh_base::radio()
        .checked(checked)
        .checked_style(|s| s.bg(theme::accent_soft()).border_color(theme::primary()))
        .accessibility_label(format!("{name} ink {hex}"))
        .w(px(36.0))
        .h(px(36.0))
        .flex_shrink_0()
        .relative()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(transparent_black())
        .hover(|s| s.bg(theme::raised()))
        .transition()
        .duration(feedback_duration())
        .ease_out()
        .focus(focus)
        .on_change(move |checked: &bool| {
            if *checked {
                choose();
            }
        })
        .child(
            view()
                .size(px(20.0))
                .rounded_full()
                .border_1()
                .border_color(move || {
                    if dark() {
                        rgba(0xffffff38)
                    } else {
                        rgba(0x09090b22)
                    }
                })
                .bg(rgb(packed)),
        )
        .child(when(checked, move || {
            view()
                .absolute()
                .right(px(2.0))
                .bottom(px(2.0))
                .size(px(14.0))
                .rounded_full()
                .border_1()
                .border_color(theme::line())
                .bg(theme::sheet())
                .items_center()
                .justify_center()
                .child(glyph(Lucide::Check, 9.0, theme::ink))
        }))
}

pub fn catalog_flow<R: IntoElement>(
    count: impl Fn() -> usize + 'static,
    render: impl Fn(Position) -> R + 'static,
) -> nsh_core::element::List {
    let width = signal(0.0_f32);
    let columns = computed(move || ((width.get() / CATALOG_COLUMN_MAX).ceil() as u32).clamp(2, 8));
    list(count, render)
        .columns(columns)
        .estimated_item_size(px(CATALOG_ROW_HEIGHT))
        .row_gap(px(12.0))
        .column_gap(px(12.0))
        .content_padding_bottom(px(32.0))
        .w_full()
        .flex_1()
        .min_h(px(0.0))
        .on_layout(move |bounds: &Bounds<Points>| {
            width.set(bounds.size.width.0.max(0.0));
        })
}

/// Single-layer archival specimen mat (no nested box-inside-box clutter).
pub fn catalog_tile(
    name: impl Fn() -> String + 'static,
    category: impl Fn() -> String + 'static,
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
        .gap(px(14.0))
        .px(px(14.0))
        .py(px(16.0))
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(theme::line())
        .bg(theme::sheet())
        .selected_style(|s| {
            s.bg(theme::accent_soft())
                .border_color(theme::primary())
        })
        .hover(move |s| {
            s.bg(move || {
                if selected() {
                    theme::accent_soft()
                } else {
                    theme::raised()
                }
            })
        })
        .focus(|s| {
            s.outline(px(2.0))
                .outline_color(theme::primary())
                .outline_offset(px(-2.0))
        })
        .active(|s| s.opacity(0.86))
        .disabled_style(|s| s.opacity(0.4))
        .transition()
        .duration(feedback_duration())
        .ease_out()
        .child(
            view()
                .size(px(52.0))
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .child(specimen),
        )
        .child(
            view()
                .w_full()
                .gap(px(2.0))
                .child(
                    text(name)
                        .w_full()
                        .text_center()
                        .number_of_lines(1)
                        .font_family(theme::sans())
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .text_color(theme::ink()),
                )
                .child(
                    text(category)
                        .w_full()
                        .text_center()
                        .number_of_lines(1)
                        .font_family(theme::sans())
                        .text_size(px(11.0))
                        .line_height(px(15.0))
                        .text_color(theme::quiet()),
                ),
        )
}

/// Specimen renderer: floats cleanly on the card; fixed-paint artwork gets a
/// warm archival paper backing only when dark mode would obscure dark ink.
/// Any animated icon (Kubai, Line MD, SVG Loaders, Heroicons Animated, Lucide
/// Animated, AnimateIcons, Meteocons, SVG Spinners, Struq, EOS) plays natively on hover.
pub fn catalog_image(
    state: SiteState,
    source: Memo<Thumbnail>,
    animation: Memo<Option<Item>>,
    active: Memo<bool>,
) -> View {
    let hover_ready = computed(move || {
        let _chk = state.store.chunk_rev.get();
        animation
            .get()
            .is_some_and(|item| item.is_preview_ready(state.store, true))
    });
    let thumbnail = view()
        .size(px(CATALOG_ICON_SIZE))
        .relative()
        .accessible(false)
        .child({
            let thumb_svg = svg(move || source.with(|thumbnail| thumbnail.source.clone()))
                .absolute()
                .accessible(false);
            #[cfg(target_arch = "wasm32")]
            let thumb_svg = thumb_svg.test_id(nsh_icons_core::animation::WEB_AA_SVG_TEST_ID);
            thumb_svg.style_with(move |s| {
                let (ready, ss) = source.with(|t| (t.ready, t.supersample));
                let animating = hover_ready.get();
                let s = s.opacity(if ready && !animating { 1.0 } else { 0.0 });
                #[cfg(target_arch = "wasm32")]
                {
                    let factor = if ss { 4.0_f32 } else { 2.0_f32 };
                    let off = 0.5 - factor * 0.5;
                    return s
                        .top(relative(off))
                        .left(relative(off))
                        .size(relative(factor))
                        .scale(1.0 / factor);
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let _ = ss;
                    s.top(px(0.0)).left(px(0.0)).size(relative(1.0)).scale(1.0)
                }
            })
        });
    let placeholder = view()
        .size(px(28.0))
        .rounded(px(RADIUS_SM))
        .bg(theme::raised())
        .absolute()
        .top(px(10.0))
        .left(px(10.0))
        .style_with(move |s| s.opacity(if source.with(|t| t.ready) { 0.0 } else { 0.7 }));
    view()
        .size(px(48.0))
        .rounded(px(RADIUS_MD))
        .items_center()
        .justify_center()
        .bg(move || {
            let (fixed, white) = source.with(|t| (t.fixed_paint, t.white_paint));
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
            let Some(item) = animation.get() else {
                return view().into_element();
            };
            if !hover_ready.get() {
                return view().into_element();
            }
            let style = crate::model::PreviewStyle::grid(theme::ink_rgb(), dark());
            let Some(player) = item.hover_animated_view(state.store, style, active) else {
                return view().into_element();
            };
            player
                .test_id("catalog-animation")
                .size(px(CATALOG_ICON_SIZE))
                .absolute()
                .top(px(7.0))
                .left(px(7.0))
                .into_element()
        }))
}

pub fn search_field(
    value: Signal<String>,
    change: impl Fn(String) + Copy + 'static,
    input: ElementRef,
) -> AnyElement {
    search_input(
        value,
        change,
        "search-input",
        "Search icons or sets in 12 languages…",
        "Search icons and icon sets in 12 languages",
        "search-clear",
        "Clear search",
        Some(input),
        Some("/"),
    )
}

fn search_input(
    value: Signal<String>,
    change: impl Fn(String) + Copy + 'static,
    id: &'static str,
    placeholder: &'static str,
    description: &'static str,
    clear_id: &'static str,
    clear_label: &'static str,
    input_ref: Option<ElementRef>,
    shortcut: Option<&'static str>,
) -> AnyElement {
    let field = nsh_base::input()
        .test_id(id)
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .font_family(theme::sans())
        .text_size(px(14.0))
        .text_color(theme::ink())
        .value(move || value.get())
        .placeholder(placeholder)
        .placeholder_color(move || color(theme::quiet()))
        .caret_color(move || color(theme::primary()))
        .return_key_type(ReturnKeyType::Search)
        .label(description)
        .on_change(move |text: &str| change(text.to_owned()));
    let field = match input_ref {
        Some(input) => field.element_ref(&input),
        None => field,
    };
    view()
        .w_full()
        .h(px(44.0))
        .flex_row()
        .items_center()
        .px(px(14.0))
        .gap(px(10.0))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(theme::line())
        .bg(theme::sheet())
        .focus_within(|s| {
            s.outline(px(2.0))
                .outline_color(theme::primary())
                .outline_offset(px(0.0))
        })
        .child(glyph(Lucide::Search, 16.0, theme::quiet))
        .child(field)
        .child(when(
            move || shortcut.is_some() && value.with(|text| text.is_empty()),
            move || {
                view()
                    .flex_shrink_0()
                    .h(px(22.0))
                    .px(px(6.0))
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(theme::line())
                    .bg(theme::raised())
                    .items_center()
                    .justify_center()
                    .child(
                        text(shortcut.unwrap_or_default())
                            .font_family(theme::mono())
                            .text_size(px(11.0))
                            .text_color(theme::quiet()),
                    )
            },
        ))
        .child(when(
            move || !value.with(|text| text.is_empty()),
            move || {
                small_icon_button(Lucide::X, clear_label)
                    .test_id(clear_id)
                    .on_press(move |_: &()| change(String::new()))
            },
        ))
        .into_element()
}

pub fn select_empty_state(message: &'static str) -> View {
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
    caption: impl Fn() -> String + 'static,
) -> nsh_base::SelectElement {
    nsh_base::select()
        .w(px(176.0))
        .placement(Placement::Bottom)
        .offset(px(6.0))
        .backdrop_style(|s| s.bg(rgba(0x09090b33)))
        .popup_style(|s| {
            s.min_w(px(252.0))
                .max_h(px(360.0))
                .p(px(6.0))
                .rounded(px(RADIUS_LG))
                .border_1()
                .border_color(theme::line())
                .bg(theme::popover())
                .shadow([BoxShadow {
                    offset_y: Points(8.0),
                    blur: Points(24.0),
                    spread: Points(-8.0),
                    color: rgba(0x09090b24).into(),
                    ..BoxShadow::default()
                }])
        })
        .search_class("focus:border-primary focus:bg-background")
        .search_style(|s| {
            s.w_full()
                .h(px(34.0))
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
                .caret_color(theme::primary())
        })
        .empty(select_empty_state("No matches"))
        .item_class("focus:bg-muted selected:bg-accent active:bg-secondary")
        .item_style(|s| {
            s.px(px(12.0))
                .py(px(9.0))
                .rounded(px(RADIUS_SM))
                .font_family(theme::sans())
                .text_size(px(13.0))
                .text_color(theme::ink())
        })
        .trigger(
            view()
                .test_id(trigger_id)
                .w(px(176.0))
                .h(px(44.0))
                .flex_row()
                .items_center()
                .justify_between()
                .px(px(12.0))
                .gap(px(8.0))
                .rounded(px(RADIUS_MD))
                .border_1()
                .border_color(theme::line())
                .bg(theme::sheet())
                .hover(|s| s.bg(theme::raised()))
                .active(pressed)
                .focus(focus)
                .child(
                    text(caption)
                        .flex_1()
                        .min_w(px(0.0))
                        .number_of_lines(1)
                        .font_family(theme::sans())
                        .text_size(px(13.0))
                        .text_color(theme::ink()),
                )
                .child(glyph(Lucide::ChevronDown, 15.0, theme::quiet)),
        )
}

pub fn inspector() -> nsh_base::SheetElement {
    nsh_base::sheet()
        .side(Placement::Right)
        .popup_style(|s| {
            s.w_full()
                .max_w(px(INSPECTOR_WIDTH))
                .h_full()
                .flex_col()
                .bg(theme::sheet())
                .border_l_1()
                .border_color(theme::line())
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
                        toast()
                            .transition_status(status)
                            .accessibility_label(Some(
                                format!("{}. Undo is available.", data.message).into(),
                            ))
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
                                text(data.message)
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .number_of_lines(1)
                                    .font_family(theme::sans())
                                    .text_size(px(13.0))
                                    .line_height(px(18.0))
                                    .text_color(theme::ink()),
                            )
                            .child(
                                small_action("Undo")
                                    .on_press(move |_: &()| state.undo_filters(id, &data)),
                            )
                            .child(
                                small_icon_button(Lucide::X, "Dismiss filters cleared message")
                                    .on_press(move |_: &()| state.toast.dismiss(id)),
                            )
                    },
                )),
        )
        .into_element()
}

pub fn small_link(
    value: impl Into<SharedString>,
    href: impl Into<SharedString>,
) -> nsh_base::LinkElement {
    nsh_base::link()
        .href(Some(href.into()))
        .w_full()
        .h(px(24.0))
        .items_center()
        .justify_start()
        .hit_slop(6.0)
        .hover(|s| s.opacity(0.68))
        .active(|s| s.opacity(0.42))
        .focus(focus)
        .child(
            view().w_full().items_start().child(
                text(value.into())
                    .font_family(theme::sans())
                    .text_size(px(12.0))
                    .text_left()
                    .text_color(theme::quiet()),
            ),
        )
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
        .focus(focus)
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
        .focus(focus)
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

/// Renders a tree-shaken Lucide UI glyph in the active theme colour.
pub fn glyph(icon: Glyph, size: f32, paint: fn() -> AdaptiveColor) -> AnyElement {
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
        svg(ImageSrc::from(recolored))
            .size(px(size))
            .flex_shrink_0()
            .accessibility_elements_hidden(true)
    })
    .into_element()
}
