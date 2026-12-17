//! Publisher collection `ps` (PrestaShop Icon Font).
//! 
//! The icon assets are CC-BY-NC-4.0 (https://github.com/PrestaShop/prestashop-icon-font/blob/3e36134c27a5cb73696e066fa90e7a10231b9f49/README.md), sourced from
//! https://github.com/PrestaShop/prestashop-icon-font. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_ps::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `3e36134c27a5cb73696e066fa90e7a10231b9f49`;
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
    prefix: "ps",
    name: "PrestaShop Icon Font",
    author: "PrestaShop",
    license: "CC-BY-NC-4.0",
    license_url: "https://github.com/PrestaShop/prestashop-icon-font/blob/3e36134c27a5cb73696e066fa90e7a10231b9f49/README.md",
    source: "https://github.com/PrestaShop/prestashop-icon-font",
    license_file: "collections/licenses/ps.txt",
    palette: false,
    category: "ui",
    tags: &["prestashop", "non-commercial"],
    version: "",
};

/// The `ps` collection (479 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-ps/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
