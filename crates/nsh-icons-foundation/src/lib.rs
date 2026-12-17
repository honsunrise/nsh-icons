//! Publisher collection `foundation` (Foundation).
//! 
//! The icon assets are MIT (https://raw.githubusercontent.com/zurb/foundation-icons/74f63dc35d569a8b796e86add76a0a535f96f734/README.markdown), sourced from
//! https://github.com/zurb/foundation-icons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_foundation::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `74f63dc35d569a8b796e86add76a0a535f96f734`;
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[], &["general"], &["accessibility"], &["enclosed"], &["social"]];

const META: CollectionMeta = CollectionMeta {
    prefix: "foundation",
    name: "Foundation",
    author: "Zurb",
    license: "MIT",
    license_url: "https://raw.githubusercontent.com/zurb/foundation-icons/74f63dc35d569a8b796e86add76a0a535f96f734/README.markdown",
    source: "https://github.com/zurb/foundation-icons",
    license_file: "collections/licenses/foundation.txt",
    palette: false,
    category: "Archive / Unmaintained",
    tags: &["Has Padding"],
    version: "",
};

/// The `foundation` collection (150 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-foundation/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
