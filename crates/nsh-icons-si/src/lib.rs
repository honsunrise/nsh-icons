//! Publisher collection `si` (Sargam Icons).
//! 
//! The icon assets are MIT (https://github.com/planetabhi/sargam-icons/blob/fa55e536a8682acf19fec9795c208665fe0a9ff6/LICENSE.txt), sourced from
//! https://github.com/planetabhi/sargam-icons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_si::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `fa55e536a8682acf19fec9795c208665fe0a9ff6` (1.6.7);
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
    prefix: "si",
    name: "Sargam Icons",
    author: "Abhimanyu Rana (@planetabhi)",
    license: "MIT",
    license_url: "https://github.com/planetabhi/sargam-icons/blob/fa55e536a8682acf19fec9795c208665fe0a9ff6/LICENSE.txt",
    source: "https://github.com/planetabhi/sargam-icons",
    license_file: "collections/licenses/si.txt",
    palette: false,
    category: "",
    tags: &[],
    version: "1.6.7",
};

/// The `si` collection (1299 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-si/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
