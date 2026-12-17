//! Publisher collection `arcticons` (Arcticons), merged from 2 data packages.
//! 
//! The icon assets are CC-BY-SA-4.0 (https://raw.githubusercontent.com/Arcticons-Team/Arcticons/4352d0e53c991111c5bca22d116aba227196ad7c/README.md), sourced from
//! https://github.com/Arcticons-Team/Arcticons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_arcticons::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `4352d0e53c991111c5bca22d116aba227196ad7c`;
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const META: CollectionMeta = CollectionMeta {
    prefix: "arcticons",
    name: "Arcticons",
    author: "Donnnno",
    license: "CC-BY-SA-4.0",
    license_url: "https://raw.githubusercontent.com/Arcticons-Team/Arcticons/4352d0e53c991111c5bca22d116aba227196ad7c/README.md",
    source: "https://github.com/Arcticons-Team/Arcticons",
    license_file: "collections/licenses/arcticons.txt",
    palette: false,
    category: "High Detail",
    tags: &["Precise Shapes", "Has Padding"],
    version: "",
};

const PARTS: &[&Collection] = &[
    &::nsh_icons_arcticons_part1::COLLECTION,
    &::nsh_icons_arcticons_part2::COLLECTION,
];

/// The complete `arcticons` collection, merged from 2 data packages.
pub static COLLECTION: Collection = Collection::merged(META, PARTS);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-arcticons/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
