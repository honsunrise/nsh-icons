//! Offline runtime and Native Shell module (`nshm`) for publisher icon collections.
//!
//! A [`Collection`] is a `static` value exported by one of the generated
//! `nsh-icons-*` data packages. Its icons are stored as a sorted index plus
//! per-icon zlib-compressed SVG documents, so neither names nor the SVG corpus
//! are decoded eagerly. [`Icon::svg`] returns the complete upstream document;
//! [`Icon::static_svg`] returns the same document with SVG animation removed
//! and a visible still pose for native renderers.
//!
//! Custom crates can also expose compile-time [`Glyph`] constants for
//! dead-code-eliminated Rust builds and tree-shaken TSX bundles, alongside
//! [`icon_set!`] for bounded runtime lookup.
//!
//! ```
//! use nsh_icons_core::Rgb;
//!
//! let color = Rgb::new(0x25, 0x63, 0xeb);
//! assert_eq!(color.hex(), "#2563eb");
//! ```
//!
//! With the `nsh` feature (on by default), [`icon`], [`icon_with`],
//! [`svg_icon`], [`labeled_icon`] and the TSX component [`tsx::Icon`] render
//! vector icons natively on every NSH platform.

#![deny(missing_docs)]

pub mod animation;
mod collection;
mod color;
mod glyph;
mod icon;
mod registry;
mod svg;
pub mod svg_anim;

#[cfg(feature = "nsh")]
mod nsh;
#[cfg(feature = "nsh")]
pub mod tsx;

pub use animation::{AnimationSpec, Easing, PlaybackMode, PlaybackOptions, RepeatMode};
pub use collection::{Collection, CollectionMeta, Icons};
pub use color::{ColorError, Rgb};
pub use glyph::{Glyph, with_stroke_width};
pub use icon::Icon;
pub use svg::{
    SvgCapabilities, analyze_svg_capabilities, ensure_view_box, is_white_only_svg,
    needs_raster_supersample, normalize_monochrome, recolor_adaptive, supports_color_adaptive,
};
pub use registry::{
    COLLECTION_URI_SCHEME, CustomIconResolver, register_collection, register_custom_resolver,
    registered_collections, resolve_custom_svg, resolve_icon,
};

#[cfg(feature = "nsh")]
pub use animation::{
    PlaybackHooks, animated_frames, animated_frames_with_hooks, animated_frames_with_raster,
    animated_icon, animated_icon_with, animated_svg, animated_svg_with, animated_svg_with_hooks,
    apply_view_accessibility, hover_frames, hover_frames_with_raster, hover_icon, hover_icon_with,
    hover_svg, hover_svg_with, replay_frames, replay_svg, scrub_frames, scrub_frames_with_raster,
    scrub_svg,
};
#[cfg(feature = "nsh")]
pub use nsh::{
    DEFAULT_SIZE, icon, icon_with, icon_with_stroke, labeled_icon, render_icon, render_svg_view,
    svg_icon, svg_image_src,
};

/// Native module entry point for TSX apps importing `<Icon />` from `"nsh-icons-core"`.
#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-core")]
fn native(registry: &mut nsh_core::prelude::Registry) {
    registry.register::<tsx::Icon>();
}

/// Declares a bounded runtime lookup table holding only the listed [`Glyph`]
/// constants, so unused icons stay out of the compiled binary.
///
/// ```
/// use nsh_icons_core::{Glyph, icon_set};
///
/// struct Demo;
/// impl Demo {
///     const DOT: Glyph = Glyph::new("dot", "data:image/svg+xml,%3Csvg/%3E");
///     const LINE: Glyph = Glyph::new("line", "data:image/svg+xml,%3Csvg/%3E");
/// }
///
/// icon_set!(pub DemoIcons, [Demo::DOT, Demo::LINE]);
/// assert_eq!(DemoIcons::ALL.len(), 2);
/// assert_eq!(DemoIcons::get("line"), Some(Demo::LINE));
/// assert_eq!(DemoIcons::get("missing"), None);
/// ```
#[macro_export]
macro_rules! icon_set {
    ($vis:vis $name:ident, [$($set:ident :: $icon:ident),* $(,)?]) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        $vis struct $name;

        impl $name {
            /// The listed icons in declaration order.
            pub const ALL: &'static [$crate::Glyph] = &[$($set::$icon),*];

            /// Returns the first listed icon matching `name`, if present.
            pub fn get(name: &str) -> ::core::option::Option<$crate::Glyph> {
                Self::ALL.iter().copied().find(|icon| icon.name() == name)
            }
        }
    };
}
