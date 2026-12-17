//! Publisher collection `ci` (coolicons v4).
//! 
//! The icon assets are CC-BY-4.0 (https://github.com/krystonschwarze/coolicons/blob/v4.1/README.md), sourced from
//! https://github.com/krystonschwarze/coolicons/tree/v4.1. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_ci::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `42d70477683a0c44cd1732b32a9def8a94469c5a` (4.1);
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
    prefix: "ci",
    name: "coolicons v4",
    author: "Kryston Schwarze",
    license: "CC-BY-4.0",
    license_url: "https://github.com/krystonschwarze/coolicons/blob/v4.1/README.md",
    source: "https://github.com/krystonschwarze/coolicons/tree/v4.1",
    license_file: "collections/licenses/ci.txt",
    palette: false,
    category: "Archive / Unmaintained",
    tags: &["Precise Shapes", "Has Padding", "Uses Stroke"],
    version: "4.1",
};

/// The `ci` collection (442 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-ci/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
