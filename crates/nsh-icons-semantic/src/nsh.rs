//! Native Shell reactive context, Rust helpers, and TSX icon rendering.

use nsh_core::prelude::*;
use nsh_icons_core::{
    DEFAULT_SIZE, PlaybackOptions, Rgb, apply_view_accessibility, hover_compiled_with,
    render_compiled_icon, render_svg_view, resolve_custom_animated, resolve_custom_svg,
    resolve_icon, svg_image_src,
};

use crate::{
    AnimatedIconSet, AnimatedSemanticIcon as AnimatedSemanticKey, IconSet,
    SemanticIcon as SemanticKey, active_animated_icon_set, active_icon_set, animated_uri_in,
    uri_in,
};

/// Reactive context value carrying the active [`IconSet`] for a component subtree.
#[derive(Clone, Copy, Debug)]
pub struct IconSetContext(pub Signal<IconSet>);

/// Reactive context value carrying the active [`AnimatedIconSet`] for a component subtree.
#[derive(Clone, Copy, Debug)]
pub struct AnimatedIconSetContext(pub Signal<AnimatedIconSet>);

/// Provides a reactive [`IconSet`] signal to descendant components and returns
/// the signal handle so callers can switch icon sets live at runtime.
pub fn provide_icon_set(initial: IconSet) -> Signal<IconSet> {
    let sig = signal(initial);
    provide_context(IconSetContext(sig));
    sig
}

/// Reads the nearest reactive [`IconSet`] signal provided via [`provide_icon_set`].
pub fn use_icon_set() -> Option<Signal<IconSet>> {
    use_context::<IconSetContext>().map(|ctx| ctx.0)
}

/// Resolves the effective [`IconSet`] in priority order:
/// explicit override -> nearest [`provide_icon_set`] context -> [`active_icon_set`].
pub fn effective_icon_set(explicit: Option<IconSet>) -> Option<IconSet> {
    explicit
        .or_else(|| use_icon_set().map(|sig| sig.get()))
        .or_else(active_icon_set)
}

/// Provides a reactive [`AnimatedIconSet`] signal to descendant components and
/// returns the signal handle so callers can switch animated icon sets live.
pub fn provide_animated_icon_set(initial: AnimatedIconSet) -> Signal<AnimatedIconSet> {
    let sig = signal(initial);
    provide_context(AnimatedIconSetContext(sig));
    sig
}

/// Reads the nearest reactive [`AnimatedIconSet`] signal provided via
/// [`provide_animated_icon_set`].
pub fn use_animated_icon_set() -> Option<Signal<AnimatedIconSet>> {
    use_context::<AnimatedIconSetContext>().map(|ctx| ctx.0)
}

/// Resolves the effective [`AnimatedIconSet`] in priority order:
/// explicit override -> nearest [`provide_animated_icon_set`] context -> [`active_animated_icon_set`].
pub fn effective_animated_icon_set(explicit: Option<AnimatedIconSet>) -> Option<AnimatedIconSet> {
    explicit
        .or_else(|| use_animated_icon_set().map(|sig| sig.get()))
        .or_else(active_animated_icon_set)
}

/// Rendering options for [`semantic_icon_with`].
#[derive(Clone, Debug, PartialEq)]
pub struct SemanticIconOptions {
    /// Optional explicit [`IconSet`] override; omitted uses context or active auto-detected set.
    pub set: Option<IconSet>,
    /// Width and height in points (defaults to `DEFAULT_SIZE`, `16.0`).
    pub size: f32,
    /// Optional explicit ink color override; omitted inherits surrounding text color.
    pub color: Option<Rgb>,
    /// Optional explicit stroke width for stroked collections.
    pub stroke_width: Option<f32>,
    /// Optional accessible label; omitted marks the icon decorative.
    pub label: Option<SharedString>,
    /// Play native hover/focus/press animation when the resolved icon carries motion.
    pub animated: bool,
    /// Playback parameters when `animated` is enabled.
    pub playback: PlaybackOptions,
}

impl Default for SemanticIconOptions {
    fn default() -> Self {
        Self {
            set: None,
            size: DEFAULT_SIZE,
            color: None,
            stroke_width: None,
            label: None,
            animated: false,
            playback: PlaybackOptions::default(),
        }
    }
}

/// Rendering options for [`animated_semantic_icon_with`].
#[derive(Clone, Debug, PartialEq)]
pub struct AnimatedSemanticIconOptions {
    /// Optional explicit [`AnimatedIconSet`] override; omitted uses context or active set.
    pub set: Option<AnimatedIconSet>,
    /// Width and height in points (defaults to `DEFAULT_SIZE`, `16.0`).
    pub size: f32,
    /// Optional explicit ink color override; omitted inherits surrounding text color.
    pub color: Option<Rgb>,
    /// Optional explicit stroke width for stroked collections.
    pub stroke_width: Option<f32>,
    /// Optional accessible label; omitted marks the icon decorative.
    pub label: Option<SharedString>,
    /// Play native hover/focus/press animation (defaults to `true`).
    pub animated: bool,
    /// Playback parameters when `animated` is enabled.
    pub playback: PlaybackOptions,
}

impl Default for AnimatedSemanticIconOptions {
    fn default() -> Self {
        Self {
            set: None,
            size: DEFAULT_SIZE,
            color: None,
            stroke_width: None,
            label: None,
            animated: true,
            playback: PlaybackOptions::default(),
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_uri_resolved(
    target: &str,
    color: Option<Rgb>,
    stroke_width: Option<f32>,
    size: f32,
    label: Option<SharedString>,
    animated: bool,
    playback: PlaybackOptions,
) -> AnyElement {
    if let Some(found) = resolve_icon(target) {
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
        if animated && compiled.is_animated() {
            let elem =
                hover_compiled_with(compiled, effective_color, effective_stroke, size, playback)
                    .size(px(size))
                    .flex_shrink_0();
            return apply_view_accessibility(elem, label).into_element();
        }
        return render_compiled_icon(&compiled, effective_color, effective_stroke, size, label);
    }
    if animated
        && let Some(elem) =
            resolve_custom_animated(target, color, stroke_width, size, label.clone(), playback)
    {
        return elem;
    }
    if let Some(markup) = resolve_custom_svg(target, color, stroke_width) {
        let raster = nsh_icons_core::needs_raster_supersample(&markup);
        if target.starts_with("nsh-icon://kubai/") {
            let unit = size / 31.0;
            let box_size = 36.0 * unit;
            let offset = -2.5 * unit;
            let inner = view()
                .size(px(box_size))
                .absolute()
                .left(px(offset))
                .top(px(offset))
                .pointer_events(nsh_core::PointerEvents::None)
                .child(render_svg_view(
                    svg_image_src(&markup),
                    raster,
                    box_size,
                    None,
                ));
            return apply_view_accessibility(
                view()
                    .size(px(size))
                    .relative()
                    .flex_shrink_0()
                    .child(inner),
                label,
            )
            .into_element();
        }
        return render_svg_view(svg_image_src(&markup), raster, size, label);
    }
    view().size(px(size)).flex_shrink_0().into_element()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_resolved(
    set: Option<IconSet>,
    icon: SemanticKey,
    color: Option<Rgb>,
    stroke_width: Option<f32>,
    size: f32,
    label: Option<SharedString>,
    animated: bool,
    playback: PlaybackOptions,
) -> AnyElement {
    let Some(resolved_set) = set else {
        return view().size(px(size)).flex_shrink_0().into_element();
    };
    let target = uri_in(resolved_set, icon);
    render_uri_resolved(
        &target,
        color,
        stroke_width,
        size,
        label,
        animated,
        playback,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_animated_resolved(
    set: Option<AnimatedIconSet>,
    icon: AnimatedSemanticKey,
    color: Option<Rgb>,
    stroke_width: Option<f32>,
    size: f32,
    label: Option<SharedString>,
    animated: bool,
    playback: PlaybackOptions,
) -> AnyElement {
    let Some(resolved_set) = set else {
        return view().size(px(size)).flex_shrink_0().into_element();
    };
    let target = animated_uri_in(resolved_set, icon);
    render_uri_resolved(
        &target,
        color,
        stroke_width,
        size,
        label,
        animated,
        playback,
    )
}

/// Renders a decorative [`SemanticIcon`](crate::SemanticIcon) reactively using
/// the nearest [`provide_icon_set`] context or [`active_icon_set`].
pub fn semantic_icon(icon: SemanticKey) -> AnyElement {
    semantic_icon_with(icon, SemanticIconOptions::default())
}

/// Renders a decorative [`SemanticIcon`](crate::SemanticIcon) from an explicit [`IconSet`].
pub fn semantic_icon_in(set: IconSet, icon: SemanticKey) -> AnyElement {
    semantic_icon_with(
        icon,
        SemanticIconOptions {
            set: Some(set),
            ..SemanticIconOptions::default()
        },
    )
}

/// Renders a labeled semantic icon with an accessible name.
pub fn labeled_semantic_icon(icon: SemanticKey, label: impl Into<SharedString>) -> AnyElement {
    semantic_icon_with(
        icon,
        SemanticIconOptions {
            label: Some(label.into()),
            ..SemanticIconOptions::default()
        },
    )
}

/// Renders a [`SemanticIcon`](crate::SemanticIcon) with full size, ink, stroke,
/// accessibility, and animation options.
pub fn semantic_icon_with(icon: SemanticKey, options: SemanticIconOptions) -> AnyElement {
    let context_set = use_icon_set();
    dynamic(move || {
        let resolved_set = options
            .set
            .or_else(|| context_set.map(|sig| sig.get()))
            .or_else(active_icon_set);
        render_resolved(
            resolved_set,
            icon,
            options.color,
            options.stroke_width,
            options.size,
            options.label.clone(),
            options.animated,
            options.playback,
        )
    })
    .into_element()
}

/// Renders a decorative [`AnimatedSemanticIcon`](crate::AnimatedSemanticIcon)
/// reactively with native hover animation enabled by default.
pub fn animated_semantic_icon(icon: AnimatedSemanticKey) -> AnyElement {
    animated_semantic_icon_with(icon, AnimatedSemanticIconOptions::default())
}

/// Renders a decorative [`AnimatedSemanticIcon`](crate::AnimatedSemanticIcon)
/// from an explicit [`AnimatedIconSet`] with native hover animation enabled.
pub fn animated_semantic_icon_in(set: AnimatedIconSet, icon: AnimatedSemanticKey) -> AnyElement {
    animated_semantic_icon_with(
        icon,
        AnimatedSemanticIconOptions {
            set: Some(set),
            ..AnimatedSemanticIconOptions::default()
        },
    )
}

/// Renders a labeled animated semantic icon with an accessible name.
pub fn labeled_animated_semantic_icon(
    icon: AnimatedSemanticKey,
    label: impl Into<SharedString>,
) -> AnyElement {
    animated_semantic_icon_with(
        icon,
        AnimatedSemanticIconOptions {
            label: Some(label.into()),
            ..AnimatedSemanticIconOptions::default()
        },
    )
}

/// Renders an [`AnimatedSemanticIcon`](crate::AnimatedSemanticIcon) with full
/// size, ink, stroke, accessibility, and playback options.
pub fn animated_semantic_icon_with(
    icon: AnimatedSemanticKey,
    options: AnimatedSemanticIconOptions,
) -> AnyElement {
    let context_set = use_animated_icon_set();
    dynamic(move || {
        let resolved_set = options
            .set
            .or_else(|| context_set.map(|sig| sig.get()))
            .or_else(active_animated_icon_set);
        render_animated_resolved(
            resolved_set,
            icon,
            options.color,
            options.stroke_width,
            options.size,
            options.label.clone(),
            options.animated,
            options.playback,
        )
    })
    .into_element()
}
