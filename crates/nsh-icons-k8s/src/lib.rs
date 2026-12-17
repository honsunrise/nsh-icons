//! Publisher collection `k8s` (Kubernetes Icons).
//! 
//! The icon assets are Apache-2.0 (https://github.com/kubernetes/community/blob/307ae50e8e4246de172f195c73e3f026b4f0c7ff/icons/README.md), sourced from
//! https://github.com/kubernetes/community/tree/main/icons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_k8s::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `307ae50e8e4246de172f195c73e3f026b4f0c7ff`;
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[], &["Control Plane"], &["Resources"], &["Infrastructure"]];

const META: CollectionMeta = CollectionMeta {
    prefix: "k8s",
    name: "Kubernetes Icons",
    author: "The Kubernetes Authors",
    license: "Apache-2.0",
    license_url: "https://github.com/kubernetes/community/blob/307ae50e8e4246de172f195c73e3f026b4f0c7ff/icons/README.md",
    source: "https://github.com/kubernetes/community/tree/main/icons",
    license_file: "collections/licenses/k8s.txt",
    palette: true,
    category: "Programming",
    tags: &["Precise Shapes"],
    version: "",
};

/// The `k8s` collection (39 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-k8s/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
