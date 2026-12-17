//! License-approved publisher icon collections for NSH, offline.
//!
//! Each set is a feature-gated data package. Enable the
//! prefixes you need, or `all` for the complete approved corpus:
//!
//! ```toml
//! nsh-icons-catalog = { path = "...", features = ["all", "nsh"] }
//! ```
//!
//! Look up a collection by prefix, then an icon by its exact catalog name:
//!
//! ```ignore
//! use nsh_icons_catalog::collection;
//!
//! let set = collection("mdi").expect("mdi is enabled");
//! let icon = set.icon("account").expect("mdi contains account");
//! let markup = icon.static_svg(); // exact SVG with a visible still pose
//! ```
//!
//! [`ALL_COLLECTIONS`] is sorted by prefix. Its positions are stable for a
//! given generated revision, so indices into it can be serialised.

#![deny(missing_docs)]

mod generated;

pub use generated::*;
pub use nsh_icons_core::*;

/// Looks up an enabled collection by its catalog prefix.
///
/// Returns `None` when the collection's feature is not enabled.
pub fn collection(prefix: &str) -> Option<&'static Collection> {
    ALL_COLLECTIONS
        .binary_search_by(|collection| collection.prefix.cmp(prefix))
        .ok()
        .map(|index| ALL_COLLECTIONS[index])
}
