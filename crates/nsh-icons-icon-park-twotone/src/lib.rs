//! Publisher collection `icon-park-twotone` (IconPark Two Tone).
//! 
//! The icon assets are Apache-2.0 (https://github.com/bytedance/IconPark/blob/bed2e8d1e451ffc66cbc4def3ba54fcc1f318d9e/LICENSE), sourced from
//! https://www.npmjs.com/package/@icon-park/svg/v/1.4.2. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_icon_park_twotone::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `1.4.2` (1.4.2);
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[], &["Clothes"], &["Health"], &["Office"], &["Travel"], &["Music"], &["Charts"], &["Character"], &["Abstract"], &["Hardware"], &["Edit"], &["Money"], &["Others"], &["Peoples"], &["Brand"], &["Arrows"], &["Makeups"], &["Base"], &["Sports"], &["Safe"], &["Time"], &["Connect"], &["Emoji"], &["Foods"], &["Build"], &["Constellation"], &["Game"], &["Baby"], &["Hands"], &["Animals"], &["Energy"], &["Life"], &["Operate"], &["Components"], &["Weather"], &["Measurement"], &["Communicate"], &["Datas"], &["Graphics"], &["Industry"]];

const META: CollectionMeta = CollectionMeta {
    prefix: "icon-park-twotone",
    name: "IconPark Two Tone",
    author: "ByteDance",
    license: "Apache-2.0",
    license_url: "https://github.com/bytedance/IconPark/blob/bed2e8d1e451ffc66cbc4def3ba54fcc1f318d9e/LICENSE",
    source: "https://www.npmjs.com/package/@icon-park/svg/v/1.4.2",
    license_file: "collections/licenses/icon-park-twotone.txt",
    palette: true,
    category: "UI",
    tags: &[],
    version: "1.4.2",
};

/// The `icon-park-twotone` collection (2658 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-icon-park-twotone/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
