//! Publisher collection `eos-icons` (EOS Icons).
//! 
//! The icon assets are MIT (https://gitlab.com/SUSE-UIUX/eos-icons/-/blob/a21c4b9ba5667f103abc620975fec5ec98078d85/LICENSE), sourced from
//! https://gitlab.com/SUSE-UIUX/eos-icons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_eos_icons::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `a21c4b9ba5667f103abc620975fec5ec98078d85` (5.4.0);
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[], &["Filled"], &["Outlined"], &["Animated"]];

const META: CollectionMeta = CollectionMeta {
    prefix: "eos-icons",
    name: "EOS Icons",
    author: "SUSE UX/UI team (SUSE Software Solutions Germany GmbH)",
    license: "MIT",
    license_url: "https://gitlab.com/SUSE-UIUX/eos-icons/-/blob/a21c4b9ba5667f103abc620975fec5ec98078d85/LICENSE",
    source: "https://gitlab.com/SUSE-UIUX/eos-icons",
    license_file: "collections/licenses/eos-icons.txt",
    palette: false,
    category: "UI 24px",
    tags: &[],
    version: "5.4.0",
};

/// The `eos-icons` collection (253 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-eos-icons/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
