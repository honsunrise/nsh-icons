//! Publisher collection `duo-icons` (Duoicons).
//! 
//! The icon assets are MIT (https://raw.githubusercontent.com/fernandcf/duo-icons/82883aabbf6841f84b9ee8979382c5fb8ad96b3f/LICENSE), sourced from
//! https://github.com/fernandcf/duo-icons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_duo_icons::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `82883aabbf6841f84b9ee8979382c5fb8ad96b3f` (1.1.4);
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
    prefix: "duo-icons",
    name: "Duoicons",
    author: "fernandcf",
    license: "MIT",
    license_url: "https://raw.githubusercontent.com/fernandcf/duo-icons/82883aabbf6841f84b9ee8979382c5fb8ad96b3f/LICENSE",
    source: "https://github.com/fernandcf/duo-icons",
    license_file: "collections/licenses/duo-icons.txt",
    palette: false,
    category: "UI 24px",
    tags: &["Precise Shapes", "Has Padding"],
    version: "1.1.4",
};

/// The `duo-icons` collection (91 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-duo-icons/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
