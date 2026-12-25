//! Publisher collection `heroicons-animated` (Heroicons Animated).
//! 
//! The icon assets are MIT (https://github.com/Aniket-508/heroicons-animated/blob/8cbdcf9dfc2bea00c6696d9b3b9c6ad03c95b7e9/LICENSE), sourced from
//! https://github.com/Aniket-508/heroicons-animated. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_heroicons_animated::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `9530923ed7ba015d0e8eb270cf5a54c54f06eeb4` (0.1.0);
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
    prefix: "heroicons-animated",
    name: "Heroicons Animated",
    author: "Aniket Pawar",
    license: "MIT",
    license_url: "https://github.com/Aniket-508/heroicons-animated/blob/8cbdcf9dfc2bea00c6696d9b3b9c6ad03c95b7e9/LICENSE",
    source: "https://github.com/Aniket-508/heroicons-animated",
    license_file: "collections/licenses/heroicons-animated.txt",
    palette: false,
    category: "ui",
    tags: &["animated", "heroicons", "interface"],
    version: "0.1.0",
};

/// The `heroicons-animated` collection (316 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-heroicons-animated/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
