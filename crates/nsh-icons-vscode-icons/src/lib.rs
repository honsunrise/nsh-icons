//! Publisher collection `vscode-icons` (VSCode Icons).
//! 
//! The icon assets are CC-BY-SA-4.0 (https://github.com/vscode-icons/vscode-icons/blob/866d4f48701ba71e39d309e9e519bcf2eaf1c3e2/README.md), sourced from
//! https://github.com/vscode-icons/vscode-icons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_vscode_icons::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `866d4f48701ba71e39d309e9e519bcf2eaf1c3e2` (13.0.0);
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
    prefix: "vscode-icons",
    name: "VSCode Icons",
    author: "Roberto Huertas and contributors",
    license: "CC-BY-SA-4.0",
    license_url: "https://github.com/vscode-icons/vscode-icons/blob/866d4f48701ba71e39d309e9e519bcf2eaf1c3e2/README.md",
    source: "https://github.com/vscode-icons/vscode-icons",
    license_file: "collections/licenses/vscode-icons.txt",
    palette: true,
    category: "",
    tags: &[],
    version: "13.0.0",
};

/// The `vscode-icons` collection (1664 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-vscode-icons/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
