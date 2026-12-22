//! Publisher collection `openmoji` (OpenMoji). This is part 2 of 2; use `nsh-icons-openmoji` for the complete collection.
//! 
//! The icon assets are CC-BY-SA-4.0 (https://github.com/hfg-gmuend/openmoji/blob/3e01de523ddefe9c5e46a7765b15efef04bf9002/LICENSE.txt), sourced from
//! https://github.com/hfg-gmuend/openmoji. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! Generated directly from publisher release/commit `122132b88b586f31f75e50794908a81c9718314e` (17.0.0);
//! do not edit by hand.
#![deny(missing_docs)]

use nsh_icons_core::{Collection, CollectionMeta};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[], &["activities"], &["extras-openmoji"], &["symbols"], &["objects"], &["travel-places"], &["extras-unicode"], &["smileys-emotion"], &["food-drink"], &["people-body"], &["animals-nature"], &["component"], &["flags"]];

const META: CollectionMeta = CollectionMeta {
    prefix: "openmoji",
    name: "OpenMoji",
    author: "OpenMoji (HfG Schwäbisch Gmünd)",
    license: "CC-BY-SA-4.0",
    license_url: "https://github.com/hfg-gmuend/openmoji/blob/3e01de523ddefe9c5e46a7765b15efef04bf9002/LICENSE.txt",
    source: "https://github.com/hfg-gmuend/openmoji",
    license_file: "collections/licenses/openmoji.txt",
    palette: true,
    category: "emoji",
    tags: &["emoji", "colour"],
    version: "17.0.0",
};

/// The `openmoji` collection (1064 icons, part 2 of 2).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);
