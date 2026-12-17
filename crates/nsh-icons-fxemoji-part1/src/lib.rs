//! Publisher collection `fxemoji` (Firefox OS Emoji). This is part 1 of 2; use `nsh-icons-fxemoji` for the complete collection.
//! 
//! The icon assets are CC-BY-4.0 (https://raw.githubusercontent.com/mozilla/fxemoji/270af343bee346d8221f87806d2b1eee0438431a/LICENSE.md), sourced from
//! https://github.com/mozilla/fxemoji. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! Generated directly from publisher release/commit `270af343bee346d8221f87806d2b1eee0438431a` (0.0.2);
//! do not edit by hand.
#![deny(missing_docs)]

use nsh_icons_core::{Collection, CollectionMeta};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[], &["flags"], &["objects"], &["symbols"], &["nature"], &["people"], &["places"]];

const META: CollectionMeta = CollectionMeta {
    prefix: "fxemoji",
    name: "Firefox OS Emoji",
    author: "Mozilla",
    license: "CC-BY-4.0",
    license_url: "https://raw.githubusercontent.com/mozilla/fxemoji/270af343bee346d8221f87806d2b1eee0438431a/LICENSE.md",
    source: "https://github.com/mozilla/fxemoji",
    license_file: "collections/licenses/fxemoji.txt",
    palette: true,
    category: "Emoji",
    tags: &[],
    version: "0.0.2",
};

/// The `fxemoji` collection (482 icons, part 1 of 2).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);
