//! Publisher collection `iconoven` (IconOven).
//! 
//! The icon assets are MIT (https://iconoven.com/licence/icons), sourced from
//! https://iconoven.com/icons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_iconoven::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `1.0.1` (1.0.1);
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[], &["education"], &["automotive"], &["symbols"], &["security"], &["devices"], &["cyber"], &["accessibility"], &["users"], &["music"], &["finance"], &["ai"], &["gaming"], &["beauty"], &["nature"], &["photography"], &["charts"], &["social"], &["religion"], &["family"], &["legal"], &["signs"], &["commerce"], &["business"], &["time"], &["development"], &["logistics"], &["tools"], &["home"], &["kitchen"], &["weather"], &["travel"], &["space"], &["transport"], &["architecture"], &["culture"], &["interface"], &["science"], &["emoji"], &["editor"], &["health"], &["medical"], &["sports"], &["maps"], &["construction"], &["marine"], &["fashion"], &["celebrations"], &["animals"], &["media"], &["food"], &["agriculture"], &["arrows"], &["communication"], &["office"], &["energy"], &["files"], &["brand"]];

const META: CollectionMeta = CollectionMeta {
    prefix: "iconoven",
    name: "IconOven",
    author: "Appic Marketing LLC (IconOven)",
    license: "MIT",
    license_url: "https://iconoven.com/licence/icons",
    source: "https://iconoven.com/icons",
    license_file: "collections/licenses/iconoven.txt",
    palette: false,
    category: "UI 24px",
    tags: &["Precise Shapes", "Has Padding", "Uses Stroke"],
    version: "1.0.1",
};

/// The `iconoven` collection (13094 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-iconoven/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
