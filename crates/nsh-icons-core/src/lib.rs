//! Lightweight Stage 2 offline icon runtime and Native Shell module (`nshm`)
//! powered by [`vecanim`].
//!
//! A [`Collection`] is a `static` value exported by one of the generated
//! `nsh-icons-*` data packages. Its icons are stored as a sorted index plus
//! per-icon zlib-compressed `VA01` compiled payloads, so neither names nor icon
//! scenes are decoded eagerly and **no XML, CSS, SMIL, or `tiny-skia` dependency
//! is linked into the default runtime**.
//!
//! On native targets, Stage 2 rasterizes compiled [`IrScene`] payloads directly
//! via `vecanim`'s pure-Rust `#![no_std]` scanline rasterizer into RGBA textures
//! without `usvg` or SVG formatting; on Web (`wasm32`) and for `Copy SVG` /
//! [`Icon::static_svg`], canonical SVG is emitted directly from the evaluated
//! scene graph.
//!
//! Enable the optional `compiler` feature (off by default) to compile arbitrary
//! raw SVG strings or Lottie JSON into `VA01` at runtime via `vecanim-compiler`.
//!
//! ```
//! use nsh_icons_core::Rgb;
//!
//! let color = Rgb::new(0x25, 0x63, 0xeb);
//! assert_eq!(color.hex(), "#2563eb");
//! ```

#![deny(missing_docs)]

pub mod animation;
mod collection;
mod glyph;
mod icon;
mod registry;
pub mod render;
mod svg_lite;

#[cfg(feature = "nsh")]
mod nsh;
#[cfg(feature = "nsh")]
pub mod tsx;

pub use animation::{AnimationSpec, Easing, PlaybackMode, PlaybackOptions, RepeatMode, RestAnchor};
pub use collection::{Collection, CollectionMeta, Icons};
pub use glyph::{Glyph, with_stroke_width};
pub use icon::Icon;
pub use registry::{
    COLLECTION_URI_SCHEME, CustomIconResolver, register_collection, register_custom_resolver,
    registered_collections, registered_custom_prefixes, resolve_custom_svg, resolve_icon,
};
#[cfg(feature = "nsh")]
pub use registry::{
    CustomAnimatedIconResolver, register_custom_animated_resolver,
    registered_custom_animated_prefixes, resolve_custom_animated,
};
pub use render::{RenderOptions, emit_compiled_svg, rasterize_compiled_rgba};
pub use svg_lite::{ensure_view_box, needs_raster_supersample};
pub use vecanim;
pub use vecanim_ir::{
    self, AssetFlags as IconFlags, ColorError, CompiledAsset as CompiledIcon, IrAnimHeader,
    IrError, IrPayload, IrScene, Rgb,
};

#[cfg(feature = "compiler")]
pub use vecanim_compiler::{
    CompileError, CompileOptions, LottieOptions, compile_lottie, compile_lottie_to_bytes,
    compile_svg, compile_svg_to_bytes, compile_svg_with_static,
    svg::{
        SvgCapabilities, analyze_svg_capabilities, is_white_only_svg, normalize_monochrome,
        recolor_adaptive, supports_color_adaptive,
    },
    svg_anim,
};

#[cfg(feature = "nsh")]
pub use animation::{
    PlaybackHooks, animated_compiled, animated_compiled_with_hooks, animated_frames,
    animated_frames_with_hooks, animated_frames_with_raster, animated_icon, animated_icon_with,
    apply_view_accessibility, hover_compiled, hover_compiled_with, hover_frames,
    hover_frames_with_raster, hover_icon, hover_icon_with, reactive_keyed_svg_view,
    reactive_svg_view, replay_compiled, replay_frames, scrub_compiled_reactive, scrub_frames,
    scrub_frames_reactive, scrub_frames_with_hooks, scrub_frames_with_raster,
};

#[cfg(all(feature = "nsh", feature = "compiler"))]
pub use animation::{
    animated_svg, animated_svg_with, animated_svg_with_hooks, hover_svg, hover_svg_with,
    replay_svg, scrub_svg, scrub_svg_reactive, scrub_svg_with_hooks,
};

#[cfg(feature = "nsh")]
pub use nsh::{
    DEFAULT_SIZE, icon, icon_with, icon_with_stroke, labeled_icon, render_compiled_icon,
    render_icon, render_icon_with_stroke, render_svg_view, svg_icon, svg_image_src,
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
