//! Publisher collection `fluent-emoji` (Fluent Emoji), merged from 16 data packages.
//! 
//! The icon assets are MIT (https://github.com/microsoft/fluentui-emoji/blob/1ffb34c752ecf5d402f04cfb4b392c77f57c54bc/LICENSE), sourced from
//! https://github.com/microsoft/fluentui-emoji/tree/1ffb34c752ecf5d402f04cfb4b392c77f57c54bc. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_fluent_emoji::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `1ffb34c752ecf5d402f04cfb4b392c77f57c54bc`;
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const META: CollectionMeta = CollectionMeta {
    prefix: "fluent-emoji",
    name: "Fluent Emoji",
    author: "Microsoft Corporation",
    license: "MIT",
    license_url: "https://github.com/microsoft/fluentui-emoji/blob/1ffb34c752ecf5d402f04cfb4b392c77f57c54bc/LICENSE",
    source: "https://github.com/microsoft/fluentui-emoji/tree/1ffb34c752ecf5d402f04cfb4b392c77f57c54bc",
    license_file: "collections/licenses/fluent-emoji.txt",
    palette: true,
    category: "Emoji",
    tags: &[],
    version: "",
};

const PARTS: &[&Collection] = &[
    &::nsh_icons_fluent_emoji_part1::COLLECTION,
    &::nsh_icons_fluent_emoji_part2::COLLECTION,
    &::nsh_icons_fluent_emoji_part3::COLLECTION,
    &::nsh_icons_fluent_emoji_part4::COLLECTION,
    &::nsh_icons_fluent_emoji_part5::COLLECTION,
    &::nsh_icons_fluent_emoji_part6::COLLECTION,
    &::nsh_icons_fluent_emoji_part7::COLLECTION,
    &::nsh_icons_fluent_emoji_part8::COLLECTION,
    &::nsh_icons_fluent_emoji_part9::COLLECTION,
    &::nsh_icons_fluent_emoji_part10::COLLECTION,
    &::nsh_icons_fluent_emoji_part11::COLLECTION,
    &::nsh_icons_fluent_emoji_part12::COLLECTION,
    &::nsh_icons_fluent_emoji_part13::COLLECTION,
    &::nsh_icons_fluent_emoji_part14::COLLECTION,
    &::nsh_icons_fluent_emoji_part15::COLLECTION,
    &::nsh_icons_fluent_emoji_part16::COLLECTION,
];

/// The complete `fluent-emoji` collection, merged from 16 data packages.
pub static COLLECTION: Collection = Collection::merged(META, PARTS);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-fluent-emoji/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
