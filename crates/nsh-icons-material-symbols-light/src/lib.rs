//! Publisher collection `material-symbols-light` (Material Symbols Light), merged from 2 data packages.
//! 
//! The icon assets are Apache-2.0 (https://github.com/google/material-design-icons/blob/10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7/LICENSE), sourced from
//! https://github.com/google/material-design-icons/tree/10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_material_symbols_light::{COLLECTION, Rgb, icon_with};
//! 
//! #[component]
//! fn IconPreview() -> impl IntoElement {
//!     let mut content = view();
//!     if let Some(icon) = COLLECTION.icons().next() {
//!         content = content.child(icon_with(icon, Rgb::new(0x25, 0x63, 0xeb)).size(px(24.0)));
//!     }
//!     content
//! }
//! # }
//! ```
//! 
//! `nsh` is a default feature; with `default-features = false` the package still
//! provides `Collection`, `Icon` and `Rgb` without the Native Shell adapter.
//! 
//! Generated directly from publisher release/commit `10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7`;
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const META: CollectionMeta = CollectionMeta {
    prefix: "material-symbols-light",
    name: "Material Symbols Light",
    author: "Google",
    license: "Apache-2.0",
    license_url: "https://github.com/google/material-design-icons/blob/10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7/LICENSE",
    source: "https://github.com/google/material-design-icons/tree/10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7",
    license_file: "collections/licenses/material-symbols-light.txt",
    palette: false,
    category: "UI",
    tags: &[],
    version: "",
};

const PARTS: &[&Collection] = &[
    &::nsh_icons_material_symbols_light_part1::COLLECTION,
    &::nsh_icons_material_symbols_light_part2::COLLECTION,
];

/// The complete `material-symbols-light` collection, merged from 2 data packages.
pub static COLLECTION: Collection = Collection::merged(META, PARTS);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-material-symbols-light/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
