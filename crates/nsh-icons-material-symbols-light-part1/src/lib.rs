//! Publisher collection `material-symbols-light` (Material Symbols Light). This is part 1 of 2; use `nsh-icons-material-symbols-light` for the complete collection.
//! 
//! The icon assets are Apache-2.0 (https://github.com/google/material-design-icons/blob/10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7/LICENSE), sourced from
//! https://github.com/google/material-design-icons/tree/10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! Generated directly from publisher release/commit `10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7`;
//! do not edit by hand.
#![deny(missing_docs)]

use nsh_icons_core::{Collection, CollectionMeta};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[]];

const META: CollectionMeta = CollectionMeta {
    prefix: "material-symbols-light",
    name: "Material Symbols Light",
    author: "Google",
    license: "Apache-2.0",
    license_url: "https://github.com/google/material-design-icons/blob/10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7/LICENSE",
    source: "https://github.com/google/material-design-icons/tree/10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7",
    license_file: "collections/licenses/material-symbols-light.txt",
    palette: false,
    category: "UI",
    tags: &[],
    version: "",
};

/// The `material-symbols-light` collection (16503 icons, part 1 of 2).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);
