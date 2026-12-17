//! Publisher collection `gis` (Font-GIS).
//! 
//! The icon assets are CC-BY-4.0 (https://github.com/Viglino/font-gis/blob/c3b99d144cf2feefa65fc2e0167c167d7bc27bac/LICENSE-CC-BY.md), sourced from
//! https://github.com/Viglino/font-gis. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_gis::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `c3b99d144cf2feefa65fc2e0167c167d7bc27bac`;
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[]];

const META: CollectionMeta = CollectionMeta {
    prefix: "gis",
    name: "Font-GIS",
    author: "Jean-Marc Viglino",
    license: "CC-BY-4.0",
    license_url: "https://github.com/Viglino/font-gis/blob/c3b99d144cf2feefa65fc2e0167c167d7bc27bac/LICENSE-CC-BY.md",
    source: "https://github.com/Viglino/font-gis",
    license_file: "collections/licenses/gis.txt",
    palette: true,
    category: "gis",
    tags: &["map", "gis"],
    version: "",
};

/// The `gis` collection (367 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-gis/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
