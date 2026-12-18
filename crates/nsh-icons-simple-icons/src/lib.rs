//! Publisher collection `simple-icons` (Simple Icons).
//! 
//! The icon assets are CC0-1.0 AND Apache-2.0 AND MIT AND BSD-3-Clause AND MPL-2.0 AND CC-BY-4.0 AND CC-BY-3.0 AND CC-BY-2.5 AND CC-BY-SA-4.0 AND CC-BY-SA-3.0 AND CC-BY-SA-2.5 AND CC-BY-SA-2.0 AND CC-BY-ND-4.0 AND CC-BY-NC-4.0 AND CC-BY-NC-SA-4.0 AND CC-BY-NC-SA-3.0 AND CC-BY-NC-ND-4.0 AND GPL-3.0-only AND GPL-3.0-or-later AND GPL-2.0-only AND GPL-2.0-or-later AND AGPL-3.0-only AND AGPL-3.0-or-later AND Unlicense (https://github.com/simple-icons/simple-icons/blob/9e2437ce2d46aa8054d8a00ac63370a44cf5e71a/data/simple-icons.json), sourced from
//! https://github.com/simple-icons/simple-icons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_simple_icons::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `9e2437ce2d46aa8054d8a00ac63370a44cf5e71a` (16.37.0);
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[]];

const NO_DERIVATIVES: &[&str] = &[
    "gamebanana",
    "jpeg",
    "pycqa",
    "slint",
    "tauri",
];

const META: CollectionMeta = CollectionMeta {
    prefix: "simple-icons",
    name: "Simple Icons",
    author: "Simple Icons contributors",
    license: "CC0-1.0 AND Apache-2.0 AND MIT AND BSD-3-Clause AND MPL-2.0 AND CC-BY-4.0 AND CC-BY-3.0 AND CC-BY-2.5 AND CC-BY-SA-4.0 AND CC-BY-SA-3.0 AND CC-BY-SA-2.5 AND CC-BY-SA-2.0 AND CC-BY-ND-4.0 AND CC-BY-NC-4.0 AND CC-BY-NC-SA-4.0 AND CC-BY-NC-SA-3.0 AND CC-BY-NC-ND-4.0 AND GPL-3.0-only AND GPL-3.0-or-later AND GPL-2.0-only AND GPL-2.0-or-later AND AGPL-3.0-only AND AGPL-3.0-or-later AND Unlicense",
    license_url: "https://github.com/simple-icons/simple-icons/blob/9e2437ce2d46aa8054d8a00ac63370a44cf5e71a/data/simple-icons.json",
    source: "https://github.com/simple-icons/simple-icons",
    license_file: "collections/licenses/simple-icons.txt",
    palette: false,
    category: "",
    tags: &[],
    version: "16.37.0",
};

/// The `simple-icons` collection (3447 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD)
    .with_no_derivatives(NO_DERIVATIVES);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-simple-icons/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
