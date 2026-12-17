//! Publisher collection `arcticons` (Arcticons). This is part 1 of 2; use `nsh-icons-arcticons` for the complete collection.
//! 
//! The icon assets are CC-BY-SA-4.0 (https://raw.githubusercontent.com/Arcticons-Team/Arcticons/4352d0e53c991111c5bca22d116aba227196ad7c/README.md), sourced from
//! https://github.com/Arcticons-Team/Arcticons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! Generated directly from publisher release/commit `4352d0e53c991111c5bca22d116aba227196ad7c`;
//! do not edit by hand.
#![deny(missing_docs)]

use nsh_icons_core::{Collection, CollectionMeta};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[]];

const META: CollectionMeta = CollectionMeta {
    prefix: "arcticons",
    name: "Arcticons",
    author: "Donnnno",
    license: "CC-BY-SA-4.0",
    license_url: "https://raw.githubusercontent.com/Arcticons-Team/Arcticons/4352d0e53c991111c5bca22d116aba227196ad7c/README.md",
    source: "https://github.com/Arcticons-Team/Arcticons",
    license_file: "collections/licenses/arcticons.txt",
    palette: false,
    category: "High Detail",
    tags: &["Precise Shapes", "Has Padding"],
    version: "",
};

/// The `arcticons` collection (13164 icons, part 1 of 2).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);
