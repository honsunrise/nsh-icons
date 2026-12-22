//! Publisher collection `iconmind` (IconMind), merged from 2 data packages.
//! 
//! The icon assets are MIT (https://github.com/Iconmind/iconmind/blob/766809663e68c89e771fe3c03f911aff3dcb4e66/LICENSE), sourced from
//! https://github.com/Iconmind/iconmind. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_iconmind::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `03ed07a01c02468280e1bbb75859efc84434b83e` (0.8.5);
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const META: CollectionMeta = CollectionMeta {
    prefix: "iconmind",
    name: "IconMind",
    author: "IconMind contributors",
    license: "MIT",
    license_url: "https://github.com/Iconmind/iconmind/blob/766809663e68c89e771fe3c03f911aff3dcb4e66/LICENSE",
    source: "https://github.com/Iconmind/iconmind",
    license_file: "collections/licenses/iconmind.txt",
    palette: false,
    category: "ui",
    tags: &["interface", "outline"],
    version: "0.8.5",
};

const PARTS: &[&Collection] = &[
    &::nsh_icons_iconmind_part1::COLLECTION,
    &::nsh_icons_iconmind_part2::COLLECTION,
];

/// The complete `iconmind` collection, merged from 2 data packages.
pub static COLLECTION: Collection = Collection::merged(META, PARTS);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-iconmind/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
