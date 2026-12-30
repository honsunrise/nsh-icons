//! Runtime active icon-set selection, auto-detection, and URI/SVG resolution.

use core::sync::atomic::{AtomicU8, Ordering};

use nsh_icons_core::{
    COLLECTION_URI_SCHEME, Icon, RenderOptions, Rgb, emit_compiled_svg, registered_collections,
    registered_custom_prefixes, resolve_custom_svg, resolve_icon,
};

use crate::{IconSet, SemanticIcon};

/// Custom URI prefix handled by the `nsh-icons-semantic` native resolver
/// (`"nsh-icon://semantic/<key>"`).
pub const SEMANTIC_URI_PREFIX: &str = "semantic";

const UNSET: u8 = u8::MAX;
static ACTIVE_SET: AtomicU8 = AtomicU8::new(UNSET);

/// Sets the process-wide active [`IconSet`] used by semantic icon resolution.
pub fn set_active_icon_set(set: IconSet) {
    ACTIVE_SET.store(set as u8, Ordering::Relaxed);
}

/// Clears the explicit active [`IconSet`], restoring automatic detection of
/// whichever curated icon set is registered in `nsh-icons-core`.
pub fn clear_active_icon_set() {
    ACTIVE_SET.store(UNSET, Ordering::Relaxed);
}

/// Returns the explicitly configured active [`IconSet`], if any.
pub fn configured_icon_set() -> Option<IconSet> {
    let raw = ACTIVE_SET.load(Ordering::Relaxed);
    if raw == UNSET {
        None
    } else {
        IconSet::from_u8(raw)
    }
}

/// Returns all curated [`IconSet`]s currently registered in `nsh-icons-core`
/// (both standard collections and custom resolvers such as `kubai-line`),
/// ordered by [`IconSet::ALL`].
pub fn available_icon_sets() -> Vec<IconSet> {
    let collections = registered_collections();
    let custom = registered_custom_prefixes();
    IconSet::ALL
        .iter()
        .copied()
        .filter(|set| {
            let prefix = set.prefix();
            collections.iter().any(|c| c.prefix == prefix) || custom.contains(&prefix)
        })
        .collect()
}

/// Returns the effective active [`IconSet`]: the explicitly configured set if
/// present, otherwise the first curated set registered in `nsh-icons-core`.
pub fn active_icon_set() -> Option<IconSet> {
    configured_icon_set().or_else(|| available_icon_sets().into_iter().next())
}

/// Formats the `nsh-icon://<prefix>/<name>` URI for `icon` in a specific `set`.
pub fn uri_in(set: IconSet, icon: SemanticIcon) -> String {
    format!(
        "{}{}/{}",
        COLLECTION_URI_SCHEME,
        set.prefix(),
        icon.name_in(set)
    )
}

/// Formats the `nsh-icon://<prefix>/<name>` URI for `icon` using [`active_icon_set`].
pub fn uri(icon: SemanticIcon) -> Option<String> {
    let set = active_icon_set()?;
    Some(uri_in(set, icon))
}

/// Resolves a compiled collection [`Icon`] from a specific `set` registered in
/// `nsh-icons-core`.
///
/// Returns `None` if `set` is not registered or is backed by a custom SVG
/// resolver (such as [`IconSet::KubaiLine`]); use [`resolve_svg_in`] for
/// uniform SVG resolution across all curated sets.
pub fn resolve_in(set: IconSet, icon: SemanticIcon) -> Option<Icon> {
    resolve_icon(&uri_in(set, icon))
}

/// Resolves a compiled collection [`Icon`] using [`active_icon_set`].
pub fn resolve(icon: SemanticIcon) -> Option<Icon> {
    let set = active_icon_set()?;
    resolve_in(set, icon)
}

/// Resolves static SVG markup for `icon` in a specific `set`, uniformly
/// supporting both standard `Collection` crates and custom resolvers like
/// `kubai-line`.
pub fn resolve_svg_in(
    set: IconSet,
    icon: SemanticIcon,
    color: Option<Rgb>,
    stroke_width: Option<f32>,
) -> Option<String> {
    let target = uri_in(set, icon);
    if let Some(found) = resolve_icon(&target) {
        let compiled = found.compiled();
        let effective_color = if compiled.is_no_derivatives() {
            None
        } else {
            color
        };
        let effective_stroke = if compiled.is_no_derivatives() {
            None
        } else {
            stroke_width
        };
        return Some(emit_compiled_svg(
            &compiled,
            RenderOptions {
                time_ms: None,
                time_secs: None,
                color: effective_color,
                stroke_width: effective_stroke,
                apply_bleed: false,
                white_tint_mask: false,
            },
        ));
    }
    resolve_custom_svg(&target, color, stroke_width)
}

/// Resolves static SVG markup for `icon` using [`active_icon_set`].
pub fn resolve_svg(
    icon: SemanticIcon,
    color: Option<Rgb>,
    stroke_width: Option<f32>,
) -> Option<String> {
    let set = active_icon_set()?;
    resolve_svg_in(set, icon, color, stroke_width)
}
