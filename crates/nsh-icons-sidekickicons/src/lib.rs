//! Publisher collection `sidekickicons` (SidekickIcons).
//! 
//! The icon assets are MIT (https://github.com/ndri/sidekickicons/blob/90bf6564fde0d6027ec567b360f8e57a6602c588/LICENSE), sourced from
//! https://github.com/ndri/sidekickicons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_sidekickicons::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `1014e75ece9f25ea1d34905734e9ed41fb1bb931` (0.24.0);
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
    prefix: "sidekickicons",
    name: "SidekickIcons",
    author: "Andri Soone",
    license: "MIT",
    license_url: "https://github.com/ndri/sidekickicons/blob/90bf6564fde0d6027ec567b360f8e57a6602c588/LICENSE",
    source: "https://github.com/ndri/sidekickicons",
    license_file: "collections/licenses/sidekickicons.txt",
    palette: false,
    category: "",
    tags: &[],
    version: "0.24.0",
};

/// The `sidekickicons` collection (672 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-sidekickicons/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
