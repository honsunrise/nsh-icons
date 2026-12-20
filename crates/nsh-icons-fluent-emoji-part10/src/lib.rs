//! Publisher collection `fluent-emoji` (Fluent Emoji). This is part 10 of 16; use `nsh-icons-fluent-emoji` for the complete collection.
//! 
//! The icon assets are MIT (https://github.com/microsoft/fluentui-emoji/blob/1ffb34c752ecf5d402f04cfb4b392c77f57c54bc/LICENSE), sourced from
//! https://github.com/microsoft/fluentui-emoji/tree/1ffb34c752ecf5d402f04cfb4b392c77f57c54bc. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! Generated directly from publisher release/commit `1ffb34c752ecf5d402f04cfb4b392c77f57c54bc`;
//! do not edit by hand.
#![deny(missing_docs)]

use nsh_icons_core::{Collection, CollectionMeta};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[], &["Activities"], &["Symbols"], &["Objects"], &["Travel & Places"], &["Smileys & Emotion"], &["Food & Drink"], &["People & Body"], &["Animals & Nature"], &["Flags"]];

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

/// The `fluent-emoji` collection (201 icons, part 10 of 16).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);
