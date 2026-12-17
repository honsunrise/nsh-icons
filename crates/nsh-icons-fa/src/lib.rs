//! Publisher collection `fa` (Font Awesome 4).
//! 
//! The icon assets are OFL-1.1 (https://github.com/FortAwesome/Font-Awesome/blob/a8386aae19e200ddb0f6845b5feeee5eb7013687/README.md#license), sourced from
//! https://github.com/FortAwesome/Font-Awesome/tree/a8386aae19e200ddb0f6845b5feeee5eb7013687. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_fa::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `a8386aae19e200ddb0f6845b5feeee5eb7013687` (4.7.0);
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[], &["Brand Icons"], &["Web Application Icons"], &["Text Editor Icons"], &["Medical Icons", "Transportation Icons"], &["Accessibility Icons", "Web Application Icons"], &["Directional Icons"], &["Chart Icons", "Web Application Icons"], &["Directional Icons", "Web Application Icons"], &["Directional Icons", "Video Player Icons"], &["Transportation Icons", "Web Application Icons"], &["Video Player Icons"], &["Brand Icons", "Currency Icons"], &["Brand Icons", "Web Application Icons"], &["Brand Icons", "Payment Icons"], &["Form Control Icons", "Web Application Icons"], &["Spinner Icons", "Web Application Icons"], &["Currency Icons"], &["Payment Icons", "Web Application Icons"], &["Text Editor Icons", "Web Application Icons"], &["File Type Icons", "Text Editor Icons"], &["File Type Icons", "Web Application Icons"], &["Gender Icons"], &["Medical Icons"], &["Hand Icons", "Web Application Icons"], &["Directional Icons", "Hand Icons"], &["Medical Icons", "Web Application Icons"], &["Currency Icons", "Web Application Icons"], &["Form Control Icons", "Medical Icons", "Web Application Icons"], &["Video Player Icons", "Web Application Icons"], &["Transportation Icons"], &["Accessibility Icons", "Medical Icons", "Transportation Icons", "Web Application Icons"], &["Brand Icons", "Video Player Icons"]];

const META: CollectionMeta = CollectionMeta {
    prefix: "fa",
    name: "Font Awesome 4",
    author: "Dave Gandy",
    license: "OFL-1.1",
    license_url: "https://github.com/FortAwesome/Font-Awesome/blob/a8386aae19e200ddb0f6845b5feeee5eb7013687/README.md#license",
    source: "https://github.com/FortAwesome/Font-Awesome/tree/a8386aae19e200ddb0f6845b5feeee5eb7013687",
    license_file: "collections/licenses/fa.txt",
    palette: false,
    category: "UI",
    tags: &[],
    version: "4.7.0",
};

/// The `fa` collection (786 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-fa/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
