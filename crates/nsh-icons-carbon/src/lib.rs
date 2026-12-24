//! Publisher collection `carbon` (Carbon).
//! 
//! The icon assets are Apache-2.0 (https://raw.githubusercontent.com/carbon-design-system/carbon/1e17b61f5dc8873d68eabcc5c3cce2da41c4e5ba/LICENSE), sourced from
//! https://github.com/carbon-design-system/carbon. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_carbon::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `b676983f4e0ae6be892301676ffdafae900d7f9f`;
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
    prefix: "carbon",
    name: "Carbon",
    author: "IBM",
    license: "Apache-2.0",
    license_url: "https://raw.githubusercontent.com/carbon-design-system/carbon/1e17b61f5dc8873d68eabcc5c3cce2da41c4e5ba/LICENSE",
    source: "https://github.com/carbon-design-system/carbon",
    license_file: "collections/licenses/carbon.txt",
    palette: false,
    category: "UI 16px / 32px",
    tags: &["Precise Shapes", "Has Padding"],
    version: "",
};

/// The `carbon` collection (2781 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-carbon/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
