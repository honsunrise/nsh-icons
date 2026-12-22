//! Publisher collection `keyline-icons` (Keyline Icons). This is part 1 of 2; use `nsh-icons-keyline-icons` for the complete collection.
//! 
//! The icon assets are MIT (https://github.com/keyline-icons/keyline-icons/blob/5ae153c43f1015f52d75549d2c053e6afd9423da/LICENSE), sourced from
//! https://github.com/keyline-icons/keyline-icons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! Generated directly from publisher release/commit `27ee701951019fb6d876265d748f9a92c7467ec7` (0.0.1);
//! do not edit by hand.
#![deny(missing_docs)]

use nsh_icons_core::{Collection, CollectionMeta};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[]];

const META: CollectionMeta = CollectionMeta {
    prefix: "keyline-icons",
    name: "Keyline Icons",
    author: "Keyline Icons",
    license: "MIT",
    license_url: "https://github.com/keyline-icons/keyline-icons/blob/5ae153c43f1015f52d75549d2c053e6afd9423da/LICENSE",
    source: "https://github.com/keyline-icons/keyline-icons",
    license_file: "collections/licenses/keyline-icons.txt",
    palette: false,
    category: "ui",
    tags: &["interface", "multi-style"],
    version: "0.0.1",
};

/// The `keyline-icons` collection (20685 icons, part 1 of 2).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);
