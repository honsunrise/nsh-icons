//! Publisher collection `token-branded` (Web3 Icons Branded). This is part 1 of 2; use `nsh-icons-token-branded` for the complete collection.
//! 
//! The icon assets are MIT (https://github.com/0xa3k5/web3icons/blob/fcd2737648c6feafd7de16566360637e737e4776/LICENCE), sourced from
//! https://github.com/0xa3k5/web3icons. Retained license text and attribution are in `NOTICE` and
//! `THIRD-PARTY-LICENSE.txt`.
//! 
//! Generated directly from publisher release/commit `fcd2737648c6feafd7de16566360637e737e4776` (4.0.59);
//! do not edit by hand.
#![deny(missing_docs)]

use nsh_icons_core::{Collection, CollectionMeta};

const INDEX: &[u8] = include_bytes!("../data/index.bin");
const NAMES: &[u8] = include_bytes!("../data/names.bin");
const PAYLOAD: &[u8] = include_bytes!("../data/payload.bin");

const CATEGORY_SETS: &[&[&str]] = &[&[], &["tokens"], &["exchanges"], &["networks"], &["wallets"]];

const META: CollectionMeta = CollectionMeta {
    prefix: "token-branded",
    name: "Web3 Icons Branded",
    author: "0xa3k5",
    license: "MIT",
    license_url: "https://github.com/0xa3k5/web3icons/blob/fcd2737648c6feafd7de16566360637e737e4776/LICENCE",
    source: "https://github.com/0xa3k5/web3icons",
    license_file: "collections/licenses/token-branded.txt",
    palette: true,
    category: "",
    tags: &[],
    version: "4.0.59",
};

/// The `token-branded` collection (2641 icons, part 1 of 2).
pub static COLLECTION: Collection = Collection::new(META, CATEGORY_SETS, INDEX, NAMES, PAYLOAD);
