//! Publisher collection `pajamas` (Gitlab SVGs).
//! 
//! The icon assets are MIT (https://gitlab.com/gitlab-org/gitlab-services/design.gitlab.com/-/blob/90a1552aa95a4b1c0617179ba97ff6f6f20d0f84/packages/gitlab-svgs/LICENSE), sourced from
//! https://gitlab.com/gitlab-org/gitlab-services/design.gitlab.com. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_pajamas::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `13b108a5b9525cf6a9d9424719f258fc625e6733`;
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
    prefix: "pajamas",
    name: "Gitlab SVGs",
    author: "GitLab Inc.",
    license: "MIT",
    license_url: "https://gitlab.com/gitlab-org/gitlab-services/design.gitlab.com/-/blob/90a1552aa95a4b1c0617179ba97ff6f6f20d0f84/packages/gitlab-svgs/LICENSE",
    source: "https://gitlab.com/gitlab-org/gitlab-services/design.gitlab.com",
    license_file: "collections/licenses/pajamas.txt",
    palette: false,
    category: "UI Other / Mixed Grid",
    tags: &[],
    version: "",
};

/// The `pajamas` collection (515 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-pajamas/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
