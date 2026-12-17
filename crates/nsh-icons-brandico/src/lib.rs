//! Publisher collection `brandico` (Brandico).
//! 
//! The icon assets are CC-BY-SA-3.0 (https://raw.githubusercontent.com/fontello/brandico.font/13c5a1e8fcacbbc53c6fab2ae57a331a337899fe/README.md), sourced from
//! https://github.com/fontello/brandico.font. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_brandico::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `13c5a1e8fcacbbc53c6fab2ae57a331a337899fe`;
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
    prefix: "brandico",
    name: "Brandico",
    author: "Fontello",
    license: "CC-BY-SA-3.0",
    license_url: "https://raw.githubusercontent.com/fontello/brandico.font/13c5a1e8fcacbbc53c6fab2ae57a331a337899fe/README.md",
    source: "https://github.com/fontello/brandico.font",
    license_file: "collections/licenses/brandico.txt",
    palette: false,
    category: "Logos",
    tags: &[],
    version: "",
};

/// The `brandico` collection (45 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-brandico/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
