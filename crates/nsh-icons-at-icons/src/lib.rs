//! Publisher collection `at-icons` (@icons).
//! 
//! The icon assets are MIT (https://raw.githubusercontent.com/Voxybuns/at-icons/625801c41bbdee4131cc0823e8688a5f0279e976/LICENSE), sourced from
//! https://github.com/Voxybuns/at-icons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_at_icons::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `625801c41bbdee4131cc0823e8688a5f0279e976`;
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[], &["animation"], &["control"], &["mesh"], &["node"], &["node2d"], &["node3d"]];

const META: CollectionMeta = CollectionMeta {
    prefix: "at-icons",
    name: "@icons",
    author: "Valentin Fossati",
    license: "MIT",
    license_url: "https://raw.githubusercontent.com/Voxybuns/at-icons/625801c41bbdee4131cc0823e8688a5f0279e976/LICENSE",
    source: "https://github.com/Voxybuns/at-icons",
    license_file: "collections/licenses/at-icons.txt",
    palette: false,
    category: "UI 16px / 32px",
    tags: &["Precise Shapes", "Has Padding"],
    version: "",
};

/// The `at-icons` collection (4230 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-at-icons/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
