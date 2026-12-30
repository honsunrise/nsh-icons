//! Runtime collection registry used by `nshm` TSX icon modules.
//!
//! Each generated `nsh-icons-<prefix>` crate registers its static [`Collection`]
//! during `#[native_module]` initialization so TSX apps can reference every
//! collection via `nsh-icon://<prefix>/<name>` without bundling
//! hundreds of thousands of SVG strings into JavaScript.

use std::sync::{OnceLock, RwLock};

#[cfg(feature = "nsh")]
use crate::PlaybackOptions;
use crate::{Collection, Icon, Rgb};
#[cfg(feature = "nsh")]
use nsh_core::prelude::{AnyElement, SharedString};

/// URI prefix used by TSX collection helpers (`icon("home")` -> `"nsh-icon://tabler/home"`).
pub const COLLECTION_URI_SCHEME: &str = "nsh-icon://";

/// Custom SVG resolver for multi-style icon crates (such as `nsh-icons-kubai`)
/// invoked when `<Icon />` receives `nsh-icon://<prefix>/<name>`.
pub type CustomIconResolver =
    fn(name: &str, color: Option<Rgb>, stroke_width: Option<f32>) -> Option<String>;

/// Custom animated element resolver for multi-style icon crates (such as `nsh-icons-kubai`)
/// invoked when `<Icon animated />` or `<SemanticIcon animated />` receives `nsh-icon://<prefix>/<name>`.
#[cfg(feature = "nsh")]
pub type CustomAnimatedIconResolver = fn(
    name: &str,
    color: Option<Rgb>,
    stroke_width: Option<f32>,
    size: f32,
    label: Option<SharedString>,
    playback: PlaybackOptions,
) -> Option<AnyElement>;

fn registry() -> &'static RwLock<Vec<&'static Collection>> {
    static COLLECTIONS: OnceLock<RwLock<Vec<&'static Collection>>> = OnceLock::new();
    COLLECTIONS.get_or_init(|| RwLock::new(Vec::new()))
}

fn custom_resolvers() -> &'static RwLock<Vec<(&'static str, CustomIconResolver)>> {
    static RESOLVERS: OnceLock<RwLock<Vec<(&'static str, CustomIconResolver)>>> = OnceLock::new();
    RESOLVERS.get_or_init(|| RwLock::new(Vec::new()))
}

#[cfg(feature = "nsh")]
fn custom_animated_resolvers() -> &'static RwLock<Vec<(&'static str, CustomAnimatedIconResolver)>> {
    static RESOLVERS: OnceLock<RwLock<Vec<(&'static str, CustomAnimatedIconResolver)>>> =
        OnceLock::new();
    RESOLVERS.get_or_init(|| RwLock::new(Vec::new()))
}

/// Registers a static [`Collection`] for runtime `nsh-icon://<prefix>/<name>` lookup.
///
/// Calling this multiple times with the same collection prefix is a no-op.
pub fn register_collection(collection: &'static Collection) {
    let mut guard = registry()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if !guard
        .iter()
        .any(|existing| existing.prefix == collection.prefix)
    {
        guard.push(collection);
    }
}

/// Registers a custom SVG resolver for runtime `nsh-icon://<prefix>/<name>` lookup.
///
/// Calling this multiple times with the same prefix is a no-op.
pub fn register_custom_resolver(prefix: &'static str, resolver: CustomIconResolver) {
    let mut guard = custom_resolvers()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if !guard.iter().any(|(existing, _)| *existing == prefix) {
        guard.push((prefix, resolver));
    }
}

/// Registers a custom animated element resolver for runtime `nsh-icon://<prefix>/<name>` lookup.
///
/// Calling this multiple times with the same prefix is a no-op.
#[cfg(feature = "nsh")]
pub fn register_custom_animated_resolver(
    prefix: &'static str,
    resolver: CustomAnimatedIconResolver,
) {
    let mut guard = custom_animated_resolvers()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if !guard.iter().any(|(existing, _)| *existing == prefix) {
        guard.push((prefix, resolver));
    }
}

/// Looks up an icon from a registered collection using `nsh-icon://<prefix>/<name>`.
pub fn resolve_icon(specifier: &str) -> Option<Icon> {
    let rest = specifier.strip_prefix(COLLECTION_URI_SCHEME)?;
    let (prefix, name) = rest.split_once('/')?;
    if prefix.is_empty() || name.is_empty() {
        return None;
    }
    let guard = registry()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let collection = guard
        .iter()
        .copied()
        .find(|collection| collection.prefix == prefix)?;
    collection.icon(name)
}

/// Looks up rendered SVG markup from a registered custom resolver using `nsh-icon://<prefix>/<name>`.
pub fn resolve_custom_svg(
    specifier: &str,
    color: Option<Rgb>,
    stroke_width: Option<f32>,
) -> Option<String> {
    let rest = specifier.strip_prefix(COLLECTION_URI_SCHEME)?;
    let (prefix, name) = rest.split_once('/')?;
    if prefix.is_empty() || name.is_empty() {
        return None;
    }
    let resolver = {
        let guard = custom_resolvers()
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard
            .iter()
            .find(|(existing, _)| *existing == prefix)
            .map(|(_, f)| *f)?
    };
    resolver(name, color, stroke_width)
}

/// Renders an animated element from a registered custom animated resolver using `nsh-icon://<prefix>/<name>`.
#[cfg(feature = "nsh")]
pub fn resolve_custom_animated(
    specifier: &str,
    color: Option<Rgb>,
    stroke_width: Option<f32>,
    size: f32,
    label: Option<SharedString>,
    playback: PlaybackOptions,
) -> Option<AnyElement> {
    let rest = specifier.strip_prefix(COLLECTION_URI_SCHEME)?;
    let (prefix, name) = rest.split_once('/')?;
    if prefix.is_empty() || name.is_empty() {
        return None;
    }
    let resolver = {
        let guard = custom_animated_resolvers()
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard
            .iter()
            .find(|(existing, _)| *existing == prefix)
            .map(|(_, f)| *f)?
    };
    resolver(name, color, stroke_width, size, label, playback)
}

/// Returns all collections currently registered for runtime lookup.
pub fn registered_collections() -> Vec<&'static Collection> {
    registry()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// Returns all custom resolver prefixes currently registered for runtime lookup.
pub fn registered_custom_prefixes() -> Vec<&'static str> {
    custom_resolvers()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .iter()
        .map(|(prefix, _)| *prefix)
        .collect()
}

/// Returns all custom animated resolver prefixes currently registered for runtime lookup.
#[cfg(feature = "nsh")]
pub fn registered_custom_animated_prefixes() -> Vec<&'static str> {
    custom_animated_resolvers()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .iter()
        .map(|(prefix, _)| *prefix)
        .collect()
}
