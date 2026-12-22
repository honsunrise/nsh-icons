//! Publisher collection `openmoji` (OpenMoji), merged from 2 data packages.
//! 
//! The icon assets are CC-BY-SA-4.0 (https://github.com/hfg-gmuend/openmoji/blob/3e01de523ddefe9c5e46a7765b15efef04bf9002/LICENSE.txt), sourced from
//! https://github.com/hfg-gmuend/openmoji. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_openmoji::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `122132b88b586f31f75e50794908a81c9718314e` (17.0.0);
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const META: CollectionMeta = CollectionMeta {
    prefix: "openmoji",
    name: "OpenMoji",
    author: "OpenMoji (HfG Schwäbisch Gmünd)",
    license: "CC-BY-SA-4.0",
    license_url: "https://github.com/hfg-gmuend/openmoji/blob/3e01de523ddefe9c5e46a7765b15efef04bf9002/LICENSE.txt",
    source: "https://github.com/hfg-gmuend/openmoji",
    license_file: "collections/licenses/openmoji.txt",
    palette: true,
    category: "emoji",
    tags: &["emoji", "colour"],
    version: "17.0.0",
};

const PARTS: &[&Collection] = &[
    &::nsh_icons_openmoji_part1::COLLECTION,
    &::nsh_icons_openmoji_part2::COLLECTION,
];

/// The complete `openmoji` collection, merged from 2 data packages.
pub static COLLECTION: Collection = Collection::merged(META, PARTS);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-openmoji/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
