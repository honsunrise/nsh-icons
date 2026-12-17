//! Publisher collection `noto-v1` (Noto Emoji v1).
//! 
//! The icon assets are Apache-2.0 (https://github.com/googlefonts/noto-emoji/blob/ca22132c45adb022c1a6c6bed96df76cf0c4fb18/LICENSE), sourced from
//! https://github.com/googlefonts/noto-emoji/tree/ca22132c45adb022c1a6c6bed96df76cf0c4fb18. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_noto_v1::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `ca22132c45adb022c1a6c6bed96df76cf0c4fb18` (v2017-05-18-cook-color-fix);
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
    prefix: "noto-v1",
    name: "Noto Emoji v1",
    author: "Google Inc.",
    license: "Apache-2.0",
    license_url: "https://github.com/googlefonts/noto-emoji/blob/ca22132c45adb022c1a6c6bed96df76cf0c4fb18/LICENSE",
    source: "https://github.com/googlefonts/noto-emoji/tree/ca22132c45adb022c1a6c6bed96df76cf0c4fb18",
    license_file: "collections/licenses/noto-v1.txt",
    palette: true,
    category: "Emoji",
    tags: &[],
    version: "v2017-05-18-cook-color-fix",
};

/// The `noto-v1` collection (2115 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-noto-v1/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
