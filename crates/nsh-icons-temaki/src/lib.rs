//! Publisher collection `temaki` (Temaki).
//! 
//! The icon assets are CC0-1.0 (https://github.com/rapideditor/temaki/blob/ff12eb30f7f91b4c0e17594f8c548be29aa03f4b/LICENSE.md), sourced from
//! https://github.com/rapideditor/temaki. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_temaki::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `ff12eb30f7f91b4c0e17594f8c548be29aa03f4b` (5.13.0);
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
    prefix: "temaki",
    name: "Temaki",
    author: "Bryan Housel and RapidEditor contributors",
    license: "CC0-1.0",
    license_url: "https://github.com/rapideditor/temaki/blob/ff12eb30f7f91b4c0e17594f8c548be29aa03f4b/LICENSE.md",
    source: "https://github.com/rapideditor/temaki",
    license_file: "collections/licenses/temaki.txt",
    palette: false,
    category: "",
    tags: &[],
    version: "5.13.0",
};

/// The `temaki` collection (557 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-temaki/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
