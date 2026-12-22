//! Publisher collection `formkit` (FormKit Icons).
//! 
//! The icon assets are MIT (https://raw.githubusercontent.com/formkit/formkit/990590a376c965e7a8fbd6f7061bc5b7528528f0/LICENSE), sourced from
//! https://github.com/formkit/formkit. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_formkit::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `922642ee49989216c281e5cc8442ce01dc5986a0` (2.10.0);
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[], &["application"], &["payment"], &["brand"], &["directional"], &["crypto"], &["input"], &["currency"], &["file"]];

const META: CollectionMeta = CollectionMeta {
    prefix: "formkit",
    name: "FormKit Icons",
    author: "FormKit, Inc",
    license: "MIT",
    license_url: "https://raw.githubusercontent.com/formkit/formkit/990590a376c965e7a8fbd6f7061bc5b7528528f0/LICENSE",
    source: "https://github.com/formkit/formkit",
    license_file: "collections/licenses/formkit.txt",
    palette: false,
    category: "UI 16px / 32px",
    tags: &["Precise Shapes"],
    version: "2.10.0",
};

/// The `formkit` collection (144 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-formkit/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
