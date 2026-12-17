//! Publisher collection `struq` (Struq Icons).
//! 
//! The icon assets are MIT (https://www.npmjs.com/package/@struq/icons/v/1.1.2), sourced from
//! https://struq.nl/iconen. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_struq::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `1.1.2` (1.1.2);
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[], &["navigation"], &["people"], &["platform"], &["files"], &["knowledge"], &["conversation"], &["work"], &["status"], &["editor"], &["actions"], &["layout"], &["media"]];

const META: CollectionMeta = CollectionMeta {
    prefix: "struq",
    name: "Struq Icons",
    author: "Roy Heilbron (Struq)",
    license: "MIT",
    license_url: "https://www.npmjs.com/package/@struq/icons/v/1.1.2",
    source: "https://struq.nl/iconen",
    license_file: "collections/licenses/struq.txt",
    palette: false,
    category: "UI 24px",
    tags: &["Has Padding", "Uses Stroke"],
    version: "1.1.2",
};

/// The `struq` collection (300 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-struq/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
