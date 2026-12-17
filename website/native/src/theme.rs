//! Neutral Daylight & Carbon Dark Studio theme tokens, plus live appearance toggle.
use nsh_base::theme;
use nsh_core::element::{AdaptiveColor, SharedString};
use nsh_core::prelude::*;

/// The workbench floor (sidebar and canvas surround).
pub fn background() -> AdaptiveColor {
    theme().background
}

/// Elevated card surface and inspector panel.
pub fn sheet() -> AdaptiveColor {
    theme().card
}

/// Primary foreground ink.
pub fn ink() -> AdaptiveColor {
    theme().foreground
}

/// Primary foreground ink resolved to sRGB bytes for SVG rendering.
pub fn ink_rgb() -> [u8; 3] {
    let _appearance = dark();
    let rgb = color(ink()).to_rgb();
    let byte = |channel: f32| (channel.clamp(0.0, 1.0) * 255.0).round() as u8;
    [byte(rgb.r), byte(rgb.g), byte(rgb.b)]
}

/// Secondary muted slate / zinc text.
pub fn quiet() -> AdaptiveColor {
    theme().muted_foreground
}

/// Crisp 1px neutral hairline border.
pub fn line() -> AdaptiveColor {
    theme().border
}

/// Recessed control well and code block surface.
pub fn raised() -> AdaptiveColor {
    theme().secondary
}

/// Hover / active surface.
pub fn inset() -> AdaptiveColor {
    theme().muted
}

/// Primary accent ink (Cobalt Blue).
pub fn primary() -> AdaptiveColor {
    theme().primary
}

/// High-contrast ink on top of `primary()`.
pub fn primary_ink() -> AdaptiveColor {
    theme().primary_foreground
}

/// Soft blue wash for active selections.
pub fn accent_soft() -> AdaptiveColor {
    theme().accent
}

/// Saturated accent ink paired with `accent_soft()`.
pub fn accent_ink() -> AdaptiveColor {
    theme().accent_foreground
}

/// Crisp neutral light backing for fixed-dark artwork on dark surfaces or low-contrast ink.
pub fn paper_stage() -> Rgba {
    rgb(0xf4f4f5)
}

/// Deep neutral dark backing for ultra-light custom ink on light surfaces.
pub fn dark_stage() -> Rgba {
    rgb(0x18181b)
}

/// Subtle popover surface.
pub fn popover() -> AdaptiveColor {
    theme().popover
}

pub fn sans() -> SharedString {
    theme()
        .font_sans
        .clone()
        .unwrap_or_else(|| crate::assets::SANS.family.into())
}

pub fn mono() -> SharedString {
    theme()
        .font_mono
        .clone()
        .unwrap_or_else(|| crate::assets::MONO.family.into())
}

/// Switches between Daylight and Carbon Dark Studio.
pub fn toggle_appearance() {
    let next = if dark() {
        Appearance::Light
    } else {
        Appearance::Dark
    };
    nsh_core::element::set_color_scheme(next);
}
