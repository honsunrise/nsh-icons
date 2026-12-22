//! Publisher collection `garden` (Garden SVG Icons).
//! 
//! The icon assets are Apache-2.0 (https://github.com/zendeskgarden/svg-icons/blob/da21897c6b68ad8870efb180d774eb9289915b4f/LICENSE.md), sourced from
//! https://github.com/zendeskgarden/svg-icons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_garden::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `22ae28f9ee05849feab0e1c690a98c60ef82817b` (9.0.0-next.0);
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
    prefix: "garden",
    name: "Garden SVG Icons",
    author: "Zendesk, Inc.",
    license: "Apache-2.0",
    license_url: "https://github.com/zendeskgarden/svg-icons/blob/da21897c6b68ad8870efb180d774eb9289915b4f/LICENSE.md",
    source: "https://github.com/zendeskgarden/svg-icons",
    license_file: "collections/licenses/garden.txt",
    palette: false,
    category: "ui",
    tags: &["interface", "zendesk"],
    version: "9.0.0-next.0",
};

/// The `garden` collection (464 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-garden/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
