//! Zero-asset semantic icon intersection across 22 curated, actively maintained
//! NSH UI icon sets (243 static icons across 22 sets, 147 animated icons across 5 sets).
//!
//! Every [`SemanticIcon`] variant is guaranteed to map to a verified upstream
//! icon in every [`IconSet`] (a total intersection with zero missing entries).
//! Applications reference canonical semantic icons once and switch icon packs
//! at startup, at runtime, or purely via dependency installation without
//! modifying icon call sites.
//!
//! This crate embeds **zero icon artwork**. Install only the concrete
//! `nsh-icons-*` crate(s) your application wants to render.
//!
//! ```
//! use nsh_icons_semantic::{IconSet, SemanticIcon};
//!
//! assert_eq!(SemanticIcon::Home.name_in(IconSet::Lucide), "house");
//! assert_eq!(SemanticIcon::Home.name_in(IconSet::Tabler), "home");
//! assert_eq!(SemanticIcon::Home.name_in(IconSet::Fluent), "home-24-regular");
//! assert_eq!(
//!     SemanticIcon::Search.uri_in(IconSet::Phosphor),
//!     "nsh-icon://ph/magnifying-glass"
//! );
//! ```

#![deny(missing_docs)]

mod animated;
mod catalog;
mod runtime;
mod sets;

#[cfg(feature = "nsh")]
mod nsh;
#[cfg(feature = "nsh")]
pub mod tsx;

pub use animated::{
    ANIMATED_SEMANTIC_URI_PREFIX, AnimatedIconSet, AnimatedSemanticIcon, active_animated_icon_set,
    animated_uri, animated_uri_in, available_animated_icon_sets, clear_active_animated_icon_set,
    configured_animated_icon_set, resolve_animated, resolve_animated_in, resolve_animated_svg,
    resolve_animated_svg_in, set_active_animated_icon_set,
};
pub use catalog::{SemanticCategory, SemanticIcon};
pub use nsh_icons_core::{Icon, Rgb};
pub use runtime::{
    SEMANTIC_URI_PREFIX, active_icon_set, available_icon_sets, clear_active_icon_set,
    configured_icon_set, resolve, resolve_in, resolve_svg, resolve_svg_in, set_active_icon_set,
    uri, uri_in,
};
pub use sets::IconSet;

#[cfg(feature = "nsh")]
pub use nsh::{
    AnimatedIconSetContext, AnimatedSemanticIconOptions, IconSetContext, SemanticIconOptions,
    animated_semantic_icon, animated_semantic_icon_in, animated_semantic_icon_with,
    effective_animated_icon_set, effective_icon_set, labeled_animated_semantic_icon,
    labeled_semantic_icon, provide_animated_icon_set, provide_icon_set, semantic_icon,
    semantic_icon_in, semantic_icon_with, use_animated_icon_set, use_icon_set,
};

/// Native module entry point registering `<SemanticIcon />`, `<AnimatedSemanticIcon />`,
/// and the `nsh-icon://semantic/<key>` and `nsh-icon://semantic-animated/<key>`
/// auto-resolving URI schemes for TSX apps.
#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-semantic/native")]
fn native(registry: &mut nsh_core::prelude::Registry) {
    registry.register::<tsx::SemanticIcon>();
    registry.register::<tsx::AnimatedSemanticIcon>();
    nsh_icons_core::register_custom_resolver(SEMANTIC_URI_PREFIX, resolve_semantic_svg);
    nsh_icons_core::register_custom_animated_resolver(
        SEMANTIC_URI_PREFIX,
        resolve_semantic_animated_elem,
    );
    nsh_icons_core::register_custom_resolver(
        ANIMATED_SEMANTIC_URI_PREFIX,
        resolve_animated_semantic_svg,
    );
    nsh_icons_core::register_custom_animated_resolver(
        ANIMATED_SEMANTIC_URI_PREFIX,
        resolve_animated_semantic_elem,
    );
}

#[cfg(feature = "nsh")]
fn resolve_semantic_svg(
    name: &str,
    color: Option<nsh_icons_core::Rgb>,
    stroke_width: Option<f32>,
) -> Option<String> {
    let icon = SemanticIcon::from_key(name)?;
    resolve_svg(icon, color, stroke_width)
}

#[cfg(feature = "nsh")]
fn resolve_semantic_animated_elem(
    name: &str,
    color: Option<nsh_icons_core::Rgb>,
    stroke_width: Option<f32>,
    size: f32,
    label: Option<nsh_core::prelude::SharedString>,
    playback: nsh_icons_core::PlaybackOptions,
) -> Option<nsh_core::prelude::AnyElement> {
    let icon = SemanticIcon::from_key(name)?;
    let set = active_icon_set()?;
    Some(nsh::render_uri_resolved(
        &uri_in(set, icon),
        color,
        stroke_width,
        size,
        label,
        true,
        playback,
    ))
}

#[cfg(feature = "nsh")]
fn resolve_animated_semantic_svg(
    name: &str,
    color: Option<nsh_icons_core::Rgb>,
    stroke_width: Option<f32>,
) -> Option<String> {
    let icon = AnimatedSemanticIcon::from_key(name)?;
    resolve_animated_svg(icon, color, stroke_width)
}

#[cfg(feature = "nsh")]
fn resolve_animated_semantic_elem(
    name: &str,
    color: Option<nsh_icons_core::Rgb>,
    stroke_width: Option<f32>,
    size: f32,
    label: Option<nsh_core::prelude::SharedString>,
    playback: nsh_icons_core::PlaybackOptions,
) -> Option<nsh_core::prelude::AnyElement> {
    let icon = AnimatedSemanticIcon::from_key(name)?;
    let set = active_animated_icon_set()?;
    Some(nsh::render_uri_resolved(
        &animated_uri_in(set, icon),
        color,
        stroke_width,
        size,
        label,
        true,
        playback,
    ))
}
