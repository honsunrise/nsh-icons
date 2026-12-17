//! Publisher collection `glyphs-poly` (Glyphs Poly).
//! 
//! The icon assets are MIT (https://github.com/gorango/glyphs/blob/771993addf00d5a7080fadb763f0da72ddc0f716/license), sourced from
//! https://github.com/gorango/glyphs. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! The package re-exports the runtime API, so one dependency is enough.
//! Build NSH elements inside a component on the engine thread:
//! 
//! ```rust
//! # #[cfg(feature = "nsh")]
//! # mod example {
//! use nsh_core::prelude::*;
//! use nsh_icons_glyphs_poly::{COLLECTION, Rgb, icon_with};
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
//! Generated directly from publisher release/commit `771993addf00d5a7080fadb763f0da72ddc0f716` (0.8.12);
//! do not edit by hand.
#![deny(missing_docs)]

pub use nsh_icons_core::{Collection, CollectionMeta, Glyph, Icon, Rgb, icon_set};

#[cfg(feature = "nsh")]
pub use nsh_icons_core::{icon, icon_with, labeled_icon, svg_icon};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[], &["font"], &["sign"], &["medical"], &["design"], &["alert", "measure"], &["measure"], &["multimedia"], &["editor"], &["medical", "transport"], &["business"], &["transport"], &["arrow"], &["human"], &["nature"], &["file"], &["arrow", "editor"], &["arrow", "contact", "interface"], &["arrow", "contact"], &["arrow", "multimedia"], &["arrow", "interface"], &["arrow", "location"], &["contact", "font"], &["tool"], &["shape"], &["design", "medical"], &["system"], &["interface"], &["game"], &["device", "system"], &["device"], &["home"], &["alert", "education"], &["alert"], &["place"], &["location", "nature"], &["weather"], &["education"], &["editor", "education", "interface"], &["education", "interface"], &["business", "file"], &["business", "medical"], &["medical", "place"], &["device", "multimedia"], &["medical", "nature", "spiritual"], &["interface", "shape"], &["shape", "weather"], &["interface", "system", "tool"], &["contact"], &["alert", "contact"], &["location"], &["editor", "file"], &["medical", "shape"], &["spiritual"], &["game", "shape"], &["location", "sign"], &["business", "font"], &["design", "multimedia"], &["human", "interface"], &["device", "game"], &["home", "place"], &["editor", "human"], &["education", "place"], &["game", "human", "interface", "shape"], &["human", "medical"], &["editor", "measure"], &["medical", "sign"], &["design", "file"], &["contact", "file"], &["home", "system"], &["design", "location"], &["education", "location"], &["font", "interface"], &["contact", "device"], &["arrow", "system"], &["nature", "spiritual"], &["file", "medical"], &["education", "file"], &["contact", "editor", "file"], &["sign", "transport"], &["arrow", "nature"], &["editor", "multimedia"], &["human", "sign"], &["device", "editor"], &["design", "editor"], &["design", "shape"], &["business", "design"], &["nature", "weather"], &["interface", "shape", "weather"], &["business", "editor", "interface"], &["multimedia", "system"], &["device", "measure"], &["home", "shape"], &["location", "weather"]];

const META: CollectionMeta = CollectionMeta {
    prefix: "glyphs-poly",
    name: "Glyphs Poly",
    author: "Goran Spasojevic",
    license: "MIT",
    license_url: "https://github.com/gorango/glyphs/blob/771993addf00d5a7080fadb763f0da72ddc0f716/license",
    source: "https://github.com/gorango/glyphs",
    license_file: "collections/licenses/glyphs-poly.txt",
    palette: false,
    category: "ui",
    tags: &["interface"],
    version: "0.8.12",
};

/// The `glyphs-poly` collection (860 icons).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);

#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-icons-glyphs-poly/native")]
fn native(_registry: &mut nsh_core::prelude::Registry) {
    nsh_icons_core::register_collection(&COLLECTION);
}
