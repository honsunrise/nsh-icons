//! Monochrome Studio Light & Obsidian Dark theme tokens, plus live appearance toggle.
//! UI chrome stays strictly achromatic so colorful icon artwork and user-chosen inks lead.
use nsh_base::theme;
use nsh_core::element::{AdaptiveColor, SharedString};
use nsh_core::prelude::*;

fn pair(light: Rgba, dark: Rgba) -> AdaptiveColor {
    AdaptiveColor::new(light, dark)
}

/// Primary gallery canvas (crisp pure white in Light, deep neutral obsidian in Dark).
pub fn background() -> AdaptiveColor {
    pair(rgb(0xffffff), rgb(0x101011))
}

/// Quiet navigation rail surface.
pub fn sidebar() -> AdaptiveColor {
    pair(rgb(0xfafafa), rgb(0x141415))
}

/// Docked inspector, sheets, and elevated surfaces.
pub fn sheet() -> AdaptiveColor {
    pair(rgb(0xffffff), rgb(0x171718))
}

/// Floating popovers, menus, and tooltips.
pub fn popover() -> AdaptiveColor {
    pair(rgb(0xffffff), rgb(0x202022))
}

/// Recessed input wells, install command block, and segmented control tracks.
pub fn raised() -> AdaptiveColor {
    pair(rgb(0xf4f4f5), rgb(0x202022))
}

/// Control hover surface.
pub fn inset() -> AdaptiveColor {
    pair(rgb(0xebebed), rgb(0x28282b))
}

/// Primary foreground ink.
pub fn ink() -> AdaptiveColor {
    pair(rgb(0x171717), rgb(0xf5f5f5))
}

/// Secondary readable ink for icon names, metadata, and nav rows.
pub fn secondary_ink() -> AdaptiveColor {
    pair(rgb(0x525252), rgb(0xb4b4b8))
}

/// Primary foreground ink resolved to sRGB bytes for SVG rendering.
pub fn ink_rgb() -> [u8; 3] {
    let _appearance = dark();
    let rgb = color(ink()).to_rgb();
    let byte = |channel: f32| (channel.clamp(0.0, 1.0) * 255.0).round() as u8;
    [byte(rgb.r), byte(rgb.g), byte(rgb.b)]
}

/// Muted metadata, counts, and secondary icons.
pub fn quiet() -> AdaptiveColor {
    pair(rgb(0x71717a), rgb(0x99999f))
}

/// Crisp translucent hairline structural divider (8% opacity).
pub fn line() -> AdaptiveColor {
    pair(rgba(0x00000014), rgba(0xffffff14))
}

/// Stronger translucent boundary for slider tracks and keycaps.
pub fn line_strong() -> AdaptiveColor {
    pair(rgba(0x00000024), rgba(0xffffff26))
}

/// Inverted monochrome primary action fill (obsidian in Light, alabaster in Dark).
pub fn primary() -> AdaptiveColor {
    pair(rgb(0x171717), rgb(0xf5f5f5))
}

/// Primary action hover fill.
pub fn primary_hover() -> AdaptiveColor {
    pair(rgb(0x2e2e30), rgb(0xdedee0))
}

/// High-contrast ink on top of `primary()`.
pub fn primary_ink() -> AdaptiveColor {
    pair(rgb(0xffffff), rgb(0x171717))
}

/// Neutral soft wash for active sidebar rows and active filter buttons.
pub fn accent_soft() -> AdaptiveColor {
    pair(rgb(0xebebed), rgb(0x2b2b2e))
}

/// High-contrast ink paired with `accent_soft()`.
pub fn accent_ink() -> AdaptiveColor {
    pair(rgb(0x171717), rgb(0xfafafa))
}

/// Borderless icon tile hover surface.
pub fn tile_hover() -> AdaptiveColor {
    pair(rgb(0xf5f5f6), rgb(0x1c1c1e))
}

/// Borderless icon tile pressed surface.
pub fn tile_pressed() -> AdaptiveColor {
    pair(rgb(0xebebed), rgb(0x262629))
}

/// Inspected icon tile surface (shown only while inspector is open).
pub fn tile_selected() -> AdaptiveColor {
    pair(rgb(0xf0f0f2), rgb(0x222225))
}

/// Subtle monochrome border on the currently inspected icon tile.
pub fn selection_line() -> AdaptiveColor {
    pair(rgb(0xa1a1aa), rgb(0x71717a))
}

/// Restrained violet focus ring reserved exclusively for keyboard focus.
pub fn focus_ring() -> AdaptiveColor {
    pair(rgb(0x6d5ce7), rgb(0xa99bff))
}

/// Restrained emerald feedback for successful clipboard copies.
pub fn success() -> AdaptiveColor {
    pair(rgb(0x16834a), rgb(0x54cb83))
}

/// Active pill inside segmented tab controls (elevated white in Light, lifted charcoal in Dark).
pub fn tab_indicator() -> AdaptiveColor {
    pair(rgb(0xffffff), rgb(0x323236))
}

/// Borderless preview stage backing in the specimen inspector.
pub fn stage_bg() -> AdaptiveColor {
    pair(rgb(0xf6f6f7), rgb(0x1c1c1e))
}

/// Crisp neutral light backing for fixed-dark artwork on dark surfaces or low-contrast ink.
pub fn paper_stage() -> Rgba {
    rgb(0xf4f4f5)
}

/// Deep neutral dark backing for ultra-light custom ink on light surfaces.
pub fn dark_stage() -> Rgba {
    rgb(0x18181b)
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

/// Optical tracking (`letter_spacing`) calibrated by size for Inter UI typography:
/// negative tracking tightens display/title headings, subtle negative tracking aligns
/// 13-14px body copy, and slight positive tracking opens dense 11px micro labels.
pub mod type_scale {
    use nsh_core::prelude::*;

    pub const DISPLAY_TRACKING: f32 = -0.6;
    pub const TITLE_TRACKING: f32 = -0.4;
    pub const HEADING_TRACKING: f32 = -0.2;
    pub const UI_TRACKING: f32 = -0.08;
    pub const LABEL_TRACKING: f32 = 0.25;
    /// Optimal prose reading measure (~40ic CJK / ~60ch Latin).
    pub const PROSE_MAX_W: f32 = 620.0;
    /// OpenType feature set for Inter UI legibility (`I`/`l`/`1` disambiguation + single-story `a`).
    pub const SANS_FEATURES: &str = "\"kern\" 1, \"cv02\" 1, \"cv03\" 1, \"cv04\" 1, \"cv11\" 1";

    pub fn display_tracking() -> AbsoluteLength {
        px(DISPLAY_TRACKING).into()
    }

    pub fn title_tracking() -> AbsoluteLength {
        px(TITLE_TRACKING).into()
    }

    pub fn heading_tracking() -> AbsoluteLength {
        px(HEADING_TRACKING).into()
    }

    pub fn ui_tracking() -> AbsoluteLength {
        px(UI_TRACKING).into()
    }

    pub fn label_tracking() -> AbsoluteLength {
        px(LABEL_TRACKING).into()
    }
}

/// Applies the selected appearance mode (`Light`, `System`, or `Dark`).
pub fn set_appearance(next: Appearance) {
    nsh_core::element::set_color_scheme(next);
}
