//! Publisher collection `streamline-cyber-color` (Streamline Cyber Color).
//! 
//! The icon assets are CC-BY-4.0 (https://github.com/webalys-hq/streamline-vectors/blob/52d750c9ce051e51cb181b7a78932120c48541d0/README.md#open-source-license), sourced from
//! https://github.com/webalys-hq/streamline-vectors/tree/52d750c9ce051e51cb181b7a78932120c48541d0. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_streamline_cyber_color::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `52d750c9ce051e51cb181b7a78932120c48541d0`;
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[], &["entertainment"], &["computer-devices-programming"], &["users-people"], &["interface-essential"], &["transportation"], &["health"], &["food-drink"], &["mail-chat-smiley"], &["school-science"], &["map-travel-wayfinding"], &["money-business"], &["shopping-shipping"], &["sport"], &["images-videos"], &["phone"], &["ecology"], &["database-network"]];

const META: CollectionMeta = CollectionMeta {
    prefix: "streamline-cyber-color",
    name: "Streamline Cyber Color",
    author: "Streamline (Webalys)",
    license: "CC-BY-4.0",
    license_url: "https://github.com/webalys-hq/streamline-vectors/blob/52d750c9ce051e51cb181b7a78932120c48541d0/README.md#open-source-license",
    source: "https://github.com/webalys-hq/streamline-vectors/tree/52d750c9ce051e51cb181b7a78932120c48541d0",
    license_file: "collections/licenses/streamline-cyber-color.txt",
    palette: true,
    category: "UI",
    tags: &[],
    version: "",
};

/// The `streamline-cyber-color` collection (500 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-streamline-cyber-color/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
