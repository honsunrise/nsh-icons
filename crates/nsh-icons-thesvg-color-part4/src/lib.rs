//! Publisher collection `thesvg-color` (theSVG Color). This is part 4 of 4; use `nsh-icons-thesvg-color` for the complete collection.
//! 
//! The icon assets are CC0-1.0 AND Apache-2.0 AND MIT AND BSD-3-Clause AND BSD-2-Clause AND MPL-2.0 AND CC-BY-4.0 AND CC-BY-3.0 AND CC-BY-2.5 AND CC-BY-SA-4.0 AND CC-BY-SA-3.0 AND CC-BY-SA-2.5 AND CC-BY-SA-2.0 AND CC-BY-ND-2.0 AND CC-BY-ND-4.0 AND CC-BY-NC-4.0 AND CC-BY-NC-SA-4.0 AND CC-BY-NC-SA-3.0 AND CC-BY-NC-ND-4.0 AND GPL-3.0 AND GPL-3.0-only AND GPL-3.0-or-later AND GPL-2.0 AND GPL-2.0-only AND GPL-2.0-or-later AND AGPL-3.0 AND AGPL-3.0-only AND AGPL-3.0-or-later AND LGPL-3.0 AND LGPL-2.1 AND Unlicense (https://github.com/glincker/thesvg/blob/82ece06f1410dded11763d87e901ab4bf5ada321/src/data/icons.json), sourced from
//! https://github.com/glincker/thesvg. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! Generated directly from publisher release/commit `82ece06f1410dded11763d87e901ab4bf5ada321` (3.1.0);
//! do not edit by hand.
#![deny(missing_docs)]

use nsh_icons_core::{Collection, CollectionMeta};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[]];

const NO_DERIVATIVES: &[&str] = &[
    "pycqa",
    "slint",
    "tauri",
];

const META: CollectionMeta = CollectionMeta {
    prefix: "thesvg-color",
    name: "theSVG Color",
    author: "thesvg.org",
    license: "CC0-1.0 AND Apache-2.0 AND MIT AND BSD-3-Clause AND BSD-2-Clause AND MPL-2.0 AND CC-BY-4.0 AND CC-BY-3.0 AND CC-BY-2.5 AND CC-BY-SA-4.0 AND CC-BY-SA-3.0 AND CC-BY-SA-2.5 AND CC-BY-SA-2.0 AND CC-BY-ND-2.0 AND CC-BY-ND-4.0 AND CC-BY-NC-4.0 AND CC-BY-NC-SA-4.0 AND CC-BY-NC-SA-3.0 AND CC-BY-NC-ND-4.0 AND GPL-3.0 AND GPL-3.0-only AND GPL-3.0-or-later AND GPL-2.0 AND GPL-2.0-only AND GPL-2.0-or-later AND AGPL-3.0 AND AGPL-3.0-only AND AGPL-3.0-or-later AND LGPL-3.0 AND LGPL-2.1 AND Unlicense",
    license_url: "https://github.com/glincker/thesvg/blob/82ece06f1410dded11763d87e901ab4bf5ada321/src/data/icons.json",
    source: "https://github.com/glincker/thesvg",
    license_file: "collections/licenses/thesvg-color.txt",
    palette: true,
    category: "",
    tags: &[],
    version: "3.1.0",
};

/// The `thesvg-color` collection (1356 icons, part 4 of 4).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD)
    .with_no_derivatives(NO_DERIVATIVES);
