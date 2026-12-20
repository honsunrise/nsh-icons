//! Publisher collection `selfhst` (selfh.st/icons). This is part 1 of 2; use `nsh-icons-selfhst` for the complete collection.
//! 
//! The icon assets are CC-BY-4.0 (https://github.com/selfhst/icons/blob/2102cc3ccf73394541eab751c1bc8f35deb79e06/LICENSE), sourced from
//! https://github.com/selfhst/icons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! Generated directly from publisher release/commit `2102cc3ccf73394541eab751c1bc8f35deb79e06` (4.0.3);
//! do not edit by hand.
#![deny(missing_docs)]

use nsh_icons_core::{Collection, CollectionMeta};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[]];

const META: CollectionMeta = CollectionMeta {
    prefix: "selfhst",
    name: "selfh.st/icons",
    author: "selfh.st",
    license: "CC-BY-4.0",
    license_url: "https://github.com/selfhst/icons/blob/2102cc3ccf73394541eab751c1bc8f35deb79e06/LICENSE",
    source: "https://github.com/selfhst/icons",
    license_file: "collections/licenses/selfhst.txt",
    palette: true,
    category: "",
    tags: &[],
    version: "4.0.3",
};

/// The `selfhst` collection (6245 icons, part 1 of 2).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);
