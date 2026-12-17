//! Publisher collection `dashicons` (Dashicons).
//! 
//! The icon assets are GPL-2.0-or-later (https://raw.githubusercontent.com/WordPress/dashicons/628951563b9c0f0d293af8e40c9b0b3da5e2880d/package.json), sourced from
//! https://github.com/WordPress/dashicons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_dashicons::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `628951563b9c0f0d293af8e40c9b0b3da5e2880d` (0.9.0);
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
    prefix: "dashicons",
    name: "Dashicons",
    author: "WordPress",
    license: "GPL-2.0-or-later",
    license_url: "https://raw.githubusercontent.com/WordPress/dashicons/628951563b9c0f0d293af8e40c9b0b3da5e2880d/package.json",
    source: "https://github.com/WordPress/dashicons",
    license_file: "collections/licenses/dashicons.txt",
    palette: false,
    category: "Archive / Unmaintained",
    tags: &["Precise Shapes", "Has Padding"],
    version: "0.9.0",
};

/// The `dashicons` collection (342 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-dashicons/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
