//! Publisher collection `wordpress` (WordPress Icons).
//! 
//! The icon assets are GPL-2.0-or-later (https://github.com/WordPress/gutenberg/blob/fc783ffd81e6c578d240f97a1a37f5431f81b8a3/LICENSE.md), sourced from
//! https://github.com/WordPress/gutenberg. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_wordpress::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `fc783ffd81e6c578d240f97a1a37f5431f81b8a3` (24.3.1);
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
    prefix: "wordpress",
    name: "WordPress Icons",
    author: "WordPress contributors",
    license: "GPL-2.0-or-later",
    license_url: "https://github.com/WordPress/gutenberg/blob/fc783ffd81e6c578d240f97a1a37f5431f81b8a3/LICENSE.md",
    source: "https://github.com/WordPress/gutenberg",
    license_file: "collections/licenses/wordpress.txt",
    palette: false,
    category: "",
    tags: &[],
    version: "24.3.1",
};

/// The `wordpress` collection (348 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-wordpress/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
