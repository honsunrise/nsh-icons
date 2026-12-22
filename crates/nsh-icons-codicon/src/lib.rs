//! Publisher collection `codicon` (VS Code Codicons).
//! 
//! The icon assets are CC-BY-4.0 (https://github.com/microsoft/vscode-codicons/blob/8d1826a9bce0a52283ecaeb63499c149e97a4f14/LICENSE), sourced from
//! https://github.com/microsoft/vscode-codicons/tree/8d1826a9bce0a52283ecaeb63499c149e97a4f14. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_codicon::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `43b423c3ded35014a55a6628197aa4d7689c6e06` (0.0.46-63);
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[], &["user"], &["debug"], &["action"], &["ai"], &["file"], &["navigation"], &["communication"], &["brand"], &["tool"], &["notification"], &["general"], &["text"], &["content"], &["symbol"], &["application"], &["development"], &["search"], &["status"], &["device"], &["window"], &["shape"], &["misc"], &["storage"], &["cloud"], &["git"], &["settings"], &["layout"], &["visualization"], &["security"], &["connection"], &["media"]];

const META: CollectionMeta = CollectionMeta {
    prefix: "codicon",
    name: "VS Code Codicons",
    author: "Microsoft Corporation",
    license: "CC-BY-4.0",
    license_url: "https://github.com/microsoft/vscode-codicons/blob/8d1826a9bce0a52283ecaeb63499c149e97a4f14/LICENSE",
    source: "https://github.com/microsoft/vscode-codicons/tree/8d1826a9bce0a52283ecaeb63499c149e97a4f14",
    license_file: "collections/licenses/codicon.txt",
    palette: false,
    category: "Development",
    tags: &[],
    version: "0.0.46-63",
};

/// The `codicon` collection (770 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-codicon/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
