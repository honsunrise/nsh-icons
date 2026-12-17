//! Publisher collection `doodle-icons` (Oreo Doodle Icons).
//! 
//! The icon assets are MIT (https://raw.githubusercontent.com/oreo-design/doodle-icons/f356216199f7e5bc08a18fa4a977757768a2b069/LICENSE), sourced from
//! https://github.com/oreo-design/doodle-icons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_doodle_icons::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `f356216199f7e5bc08a18fa4a977757768a2b069` (0.3.0);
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
    prefix: "doodle-icons",
    name: "Oreo Doodle Icons",
    author: "Nicole Tang",
    license: "MIT",
    license_url: "https://raw.githubusercontent.com/oreo-design/doodle-icons/f356216199f7e5bc08a18fa4a977757768a2b069/LICENSE",
    source: "https://github.com/oreo-design/doodle-icons",
    license_file: "collections/licenses/doodle-icons.txt",
    palette: false,
    category: "UI 24px",
    tags: &["Has Padding", "Uses Stroke"],
    version: "0.3.0",
};

/// The `doodle-icons` collection (204 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-doodle-icons/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
