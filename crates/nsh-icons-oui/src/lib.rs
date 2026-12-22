//! Publisher collection `oui` (OpenSearch UI Icons).
//! 
//! The icon assets are Apache-2.0 (https://github.com/opensearch-project/oui/blob/aac55187d59acbcb4e91f7d10d417b0572094c5e/LICENSE.txt), sourced from
//! https://github.com/opensearch-project/oui. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_oui::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `b74ae708a3d324e9e66aa54cdaa4e34bf41771a5` (2.0.0);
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
    prefix: "oui",
    name: "OpenSearch UI Icons",
    author: "OpenSearch Contributors",
    license: "Apache-2.0",
    license_url: "https://github.com/opensearch-project/oui/blob/aac55187d59acbcb4e91f7d10d417b0572094c5e/LICENSE.txt",
    source: "https://github.com/opensearch-project/oui",
    license_file: "collections/licenses/oui.txt",
    palette: false,
    category: "ui",
    tags: &["opensearch", "interface"],
    version: "2.0.0",
};

/// The `oui` collection (505 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-oui/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
