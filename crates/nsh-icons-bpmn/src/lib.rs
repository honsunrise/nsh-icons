//! Publisher collection `bpmn` (BPMN).
//! 
//! The icon assets are OFL-1.1 (https://raw.githubusercontent.com/bpmn-io/bpmn-font/d6ee8cdab50e1f5ff151d20fef7dd51a75e6024d/LICENSE), sourced from
//! https://github.com/bpmn-io/bpmn-font. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_bpmn::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `0517bf642b28562cfb95e74da75a52cbbe07dc8e` (0.13.0);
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
    prefix: "bpmn",
    name: "BPMN",
    author: "Camunda Services GmbH",
    license: "OFL-1.1",
    license_url: "https://raw.githubusercontent.com/bpmn-io/bpmn-font/d6ee8cdab50e1f5ff151d20fef7dd51a75e6024d/LICENSE",
    source: "https://github.com/bpmn-io/bpmn-font",
    license_file: "collections/licenses/bpmn.txt",
    palette: false,
    category: "",
    tags: &["Has Padding"],
    version: "0.13.0",
};

/// The `bpmn` collection (109 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-bpmn/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
