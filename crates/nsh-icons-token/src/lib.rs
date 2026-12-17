//! Publisher collection `token` (Web3 Icons).
//! 
//! The icon assets are MIT (https://github.com/0xa3k5/web3icons/blob/fcd2737648c6feafd7de16566360637e737e4776/LICENCE), sourced from
//! https://github.com/0xa3k5/web3icons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_token::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `fcd2737648c6feafd7de16566360637e737e4776` (4.0.59);
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[], &["tokens"], &["exchanges"], &["networks"], &["wallets"]];

const META: CollectionMeta = CollectionMeta {
    prefix: "token",
    name: "Web3 Icons",
    author: "0xa3k5",
    license: "MIT",
    license_url: "https://github.com/0xa3k5/web3icons/blob/fcd2737648c6feafd7de16566360637e737e4776/LICENCE",
    source: "https://github.com/0xa3k5/web3icons",
    license_file: "collections/licenses/token.txt",
    palette: false,
    category: "",
    tags: &[],
    version: "4.0.59",
};

/// The `token` collection (1831 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-token/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
