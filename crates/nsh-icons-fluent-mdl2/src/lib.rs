//! Publisher collection `fluent-mdl2` (Fluent UI MDL2 Icons).
//! 
//! The icon assets are MIT (https://github.com/microsoft/fluentui/blob/6d3e9d686434d69ac8fc9ca4c4a93f3afaa3d676/packages/react-icons-mdl2/LICENSE), sourced from
//! https://github.com/microsoft/fluentui/tree/6d3e9d686434d69ac8fc9ca4c4a93f3afaa3d676/packages/react-icons-mdl2. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_fluent_mdl2::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `1.4.10` (1.4.10);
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
    prefix: "fluent-mdl2",
    name: "Fluent UI MDL2 Icons",
    author: "Microsoft Corporation",
    license: "MIT",
    license_url: "https://github.com/microsoft/fluentui/blob/6d3e9d686434d69ac8fc9ca4c4a93f3afaa3d676/packages/react-icons-mdl2/LICENSE",
    source: "https://github.com/microsoft/fluentui/tree/6d3e9d686434d69ac8fc9ca4c4a93f3afaa3d676/packages/react-icons-mdl2",
    license_file: "collections/licenses/fluent-mdl2.txt",
    palette: false,
    category: "UI",
    tags: &[],
    version: "1.4.10",
};

/// The `fluent-mdl2` collection (1736 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-fluent-mdl2/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
