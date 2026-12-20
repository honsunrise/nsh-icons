//! Publisher collection `thesvg-color` (theSVG Color), merged from 5 data packages.
//! 
//! The icon assets are CC0-1.0 AND Apache-2.0 AND MIT AND BSD-3-Clause AND BSD-2-Clause AND MPL-2.0 AND CC-BY-4.0 AND CC-BY-3.0 AND CC-BY-2.5 AND CC-BY-SA-4.0 AND CC-BY-SA-3.0 AND CC-BY-SA-2.5 AND CC-BY-SA-2.0 AND CC-BY-ND-2.0 AND CC-BY-ND-4.0 AND CC-BY-NC-4.0 AND CC-BY-NC-SA-4.0 AND CC-BY-NC-SA-3.0 AND CC-BY-NC-ND-4.0 AND GPL-3.0 AND GPL-3.0-only AND GPL-3.0-or-later AND GPL-2.0 AND GPL-2.0-only AND GPL-2.0-or-later AND AGPL-3.0 AND AGPL-3.0-only AND AGPL-3.0-or-later AND LGPL-3.0 AND LGPL-2.1 AND Unlicense (https://github.com/glincker/thesvg/blob/82ece06f1410dded11763d87e901ab4bf5ada321/src/data/icons.json), sourced from
//! https://github.com/glincker/thesvg. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_thesvg_color::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `82ece06f1410dded11763d87e901ab4bf5ada321` (3.1.0);
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const META: CollectionMeta = CollectionMeta {
    prefix: "thesvg-color",
    name: "theSVG Color",
    author: "thesvg.org",
    license: "CC0-1.0 AND Apache-2.0 AND MIT AND BSD-3-Clause AND BSD-2-Clause AND MPL-2.0 AND CC-BY-4.0 AND CC-BY-3.0 AND CC-BY-2.5 AND CC-BY-SA-4.0 AND CC-BY-SA-3.0 AND CC-BY-SA-2.5 AND CC-BY-SA-2.0 AND CC-BY-ND-2.0 AND CC-BY-ND-4.0 AND CC-BY-NC-4.0 AND CC-BY-NC-SA-4.0 AND CC-BY-NC-SA-3.0 AND CC-BY-NC-ND-4.0 AND GPL-3.0 AND GPL-3.0-only AND GPL-3.0-or-later AND GPL-2.0 AND GPL-2.0-only AND GPL-2.0-or-later AND AGPL-3.0 AND AGPL-3.0-only AND AGPL-3.0-or-later AND LGPL-3.0 AND LGPL-2.1 AND Unlicense",
    license_url: "https://github.com/glincker/thesvg/blob/82ece06f1410dded11763d87e901ab4bf5ada321/src/data/icons.json",
    source: "https://github.com/glincker/thesvg",
    license_file: "collections/licenses/thesvg-color.txt",
    palette: true,
    category: "",
    tags: &[],
    version: "3.1.0",
};

const PARTS: &[&Collection] = &[
    &::nsh_icons_thesvg_color_part1::COLLECTION,
    &::nsh_icons_thesvg_color_part2::COLLECTION,
    &::nsh_icons_thesvg_color_part3::COLLECTION,
    &::nsh_icons_thesvg_color_part4::COLLECTION,
    &::nsh_icons_thesvg_color_part5::COLLECTION,
];

/// The complete `thesvg-color` collection, merged from 5 data packages.
pub static COLLECTION: Collection = Collection::merged(META, PARTS);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-thesvg-color/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
