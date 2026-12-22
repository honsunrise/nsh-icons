//! Publisher collection `wi` (Weather Icons).
//! 
//! The icon assets are OFL-1.1 (https://github.com/erikflowers/weather-icons/blob/c78b6af3853239d36e0dd7fa056d484b42ddd461/README.md), sourced from
//! https://github.com/erikflowers/weather-icons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_wi::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `bb80982bf1f43f2d57f9dd753e7413bf88beb9ed` (2.0.12);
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
    prefix: "wi",
    name: "Weather Icons",
    author: "Erik Flowers; icon designs originally by Lukas Bischoff",
    license: "OFL-1.1",
    license_url: "https://github.com/erikflowers/weather-icons/blob/c78b6af3853239d36e0dd7fa056d484b42ddd461/README.md",
    source: "https://github.com/erikflowers/weather-icons",
    license_file: "collections/licenses/wi.txt",
    palette: false,
    category: "",
    tags: &[],
    version: "2.0.12",
};

/// The `wi` collection (219 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-wi/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
