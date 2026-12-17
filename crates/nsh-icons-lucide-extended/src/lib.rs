//! Publisher collection `lucide-extended` (Lucide Extended).
//! 
//! The icon assets are ISC (https://github.com/applifted/lucide-extended/blob/6b136abc0aa0880a82c9d6706fe9e0a3355857de/LICENSE), sourced from
//! https://github.com/applifted/lucide-extended. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_lucide_extended::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `6b136abc0aa0880a82c9d6706fe9e0a3355857de`;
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
    prefix: "lucide-extended",
    name: "Lucide Extended",
    author: "Applifted and Lucide Icons contributors",
    license: "ISC",
    license_url: "https://github.com/applifted/lucide-extended/blob/6b136abc0aa0880a82c9d6706fe9e0a3355857de/LICENSE",
    source: "https://github.com/applifted/lucide-extended",
    license_file: "collections/licenses/lucide-extended.txt",
    palette: false,
    category: "ui",
    tags: &["lucide", "interface"],
    version: "",
};

/// The `lucide-extended` collection (2900 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-lucide-extended/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
