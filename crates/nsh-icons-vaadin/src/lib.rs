//! Publisher collection `vaadin` (Vaadin Icons).
//! 
//! The icon assets are CC-BY-4.0 (https://github.com/vaadin/web-components/blob/d0153f53a6d938b7ae4e6fb8ab76d3c5ad010be3/packages/icons/README.md), sourced from
//! https://github.com/vaadin/web-components. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_vaadin::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `13a063d1bafd53c777d2bae4802949108023aa68` (25.4.0-alpha6);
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
    prefix: "vaadin",
    name: "Vaadin Icons",
    author: "Vaadin Ltd",
    license: "CC-BY-4.0",
    license_url: "https://github.com/vaadin/web-components/blob/d0153f53a6d938b7ae4e6fb8ab76d3c5ad010be3/packages/icons/README.md",
    source: "https://github.com/vaadin/web-components",
    license_file: "collections/licenses/vaadin.txt",
    palette: false,
    category: "",
    tags: &[],
    version: "25.4.0-alpha6",
};

/// The `vaadin` collection (636 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-vaadin/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
