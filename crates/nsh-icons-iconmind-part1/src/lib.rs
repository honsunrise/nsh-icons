//! Publisher collection `iconmind` (IconMind). This is part 1 of 2; use `nsh-icons-iconmind` for the complete collection.
//! 
//! The icon assets are MIT (https://github.com/Iconmind/iconmind/blob/766809663e68c89e771fe3c03f911aff3dcb4e66/LICENSE), sourced from
//! https://github.com/Iconmind/iconmind. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! Generated directly from publisher release/commit `766809663e68c89e771fe3c03f911aff3dcb4e66`;
//! do not edit by hand.
#![deny(missing_docs)]

use nsh_icons_core::{Collection, CollectionMeta};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[]];

const META: CollectionMeta = CollectionMeta {
    prefix: "iconmind",
    name: "IconMind",
    author: "IconMind contributors",
    license: "MIT",
    license_url: "https://github.com/Iconmind/iconmind/blob/766809663e68c89e771fe3c03f911aff3dcb4e66/LICENSE",
    source: "https://github.com/Iconmind/iconmind",
    license_file: "collections/licenses/iconmind.txt",
    palette: false,
    category: "ui",
    tags: &["interface", "outline"],
    version: "",
};

/// The `iconmind` collection (28214 icons, part 1 of 2).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);
