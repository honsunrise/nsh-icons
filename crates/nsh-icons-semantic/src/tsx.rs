//! `<SemanticIcon>` and `<AnimatedSemanticIcon>`: TSX components exported by
//! the `nsh-icons-semantic` nshm.
//!
//! Resolves canonical kebab-case semantic icon keys (for example `"search"` or
//! `"arrow-left"`) through the explicit `set` prop, nearest reactive context,
//! or active auto-detected curated icon set.

use nsh_core::prelude::*;
use nsh_icons_core::{PlaybackOptions, RepeatMode, Rgb};

use crate::{
    AnimatedIconSet, AnimatedSemanticIcon as AnimatedSemanticKey, IconSet,
    SemanticIcon as SemanticKey, active_animated_icon_set, active_icon_set, nsh,
    use_animated_icon_set, use_icon_set,
};

/// Props accepted by the TSX `<SemanticIcon />` component.
#[derive(Debug, Clone, PartialEq, Props)]
pub struct SemanticIconProps {
    /// Canonical kebab-case semantic icon key (for example `"search"` or `"arrow-left"`).
    pub name: Prop<SharedString>,
    /// Optional curated icon set prefix override (for example `"lucide"`, `"tabler"`, `"kubai-line"`).
    /// Omitted resolves via nearest context or the active auto-detected curated set.
    pub set: Prop<Option<SharedString>>,
    /// Width and height in points (defaults to `16.0`).
    #[prop(default = 16.0)]
    pub size: Prop<f32>,
    /// Line width in the icon's own units for stroked icons.
    pub stroke_width: Prop<Option<f32>>,
    /// Optional explicit `#rrggbb` color override; omitted inherits surrounding text color.
    pub color: Prop<Option<SharedString>>,
    /// Accessible label for standalone semantic icons; omitted marks the icon decorative.
    pub label: Prop<Option<SharedString>>,
    /// Play native hover/focus/press animation when the resolved icon carries motion.
    #[prop(default = false)]
    pub animated: Prop<bool>,
    /// Playback repeat mode (`"auto"`, `"once"`, or `"loop"`) when `animated` is enabled.
    pub repeat: Prop<Option<SharedString>>,
    /// Playback speed multiplier (default `1.0`) when `animated` is enabled.
    #[prop(default = 1.0)]
    pub speed: Prop<f32>,
    /// Optional normalized start frame (`0.0..=1.0`) when `animated` is enabled.
    pub start_frame: Prop<Option<f32>>,
    /// Optional normalized end frame (`0.0..=1.0`) when `animated` is enabled.
    pub end_frame: Prop<Option<f32>>,
}

/// Renders a canonical semantic icon in TSX, resolving automatically to the
/// active or installed curated icon set.
#[component]
pub fn SemanticIcon(props: SemanticIconProps) -> impl IntoElement {
    let context_set = use_icon_set();
    dynamic(move || {
        let size = props.size.get();
        let name = props.name.get();
        let Some(key) = SemanticKey::from_key(name.as_str()) else {
            return view().size(px(size)).flex_shrink_0().into_element();
        };
        let explicit_set = props
            .set
            .get()
            .and_then(|prefix| IconSet::from_prefix(prefix.as_str()));
        let resolved_set = explicit_set
            .or_else(|| context_set.map(|sig| sig.get()))
            .or_else(active_icon_set);
        let explicit_color = props
            .color
            .get()
            .and_then(|hex| Rgb::from_hex(hex.as_str()).ok());
        let playback = PlaybackOptions {
            repeat: props
                .repeat
                .get()
                .map_or(RepeatMode::Auto, |r| RepeatMode::parse(r.as_str())),
            speed: props.speed.get(),
            start_frame: props.start_frame.get().unwrap_or(0.0),
            end_frame: props.end_frame.get().unwrap_or(1.0),
        };
        nsh::render_resolved(
            resolved_set,
            key,
            explicit_color,
            props.stroke_width.get(),
            size,
            props.label.get(),
            props.animated.get(),
            playback,
        )
    })
}

/// Props accepted by the TSX `<AnimatedSemanticIcon />` component.
#[derive(Debug, Clone, PartialEq, Props)]
pub struct AnimatedSemanticIconProps {
    /// Canonical kebab-case animated semantic icon key (for example `"search"` or `"bell"`).
    pub name: Prop<SharedString>,
    /// Optional curated animated icon set prefix override
    /// (`"kubai-line"`, `"animateicons"`, or `"heroicons-animated"`).
    pub set: Prop<Option<SharedString>>,
    /// Width and height in points (defaults to `16.0`).
    #[prop(default = 16.0)]
    pub size: Prop<f32>,
    /// Line width in the icon's own units for stroked icons.
    pub stroke_width: Prop<Option<f32>>,
    /// Optional explicit `#rrggbb` color override; omitted inherits surrounding text color.
    pub color: Prop<Option<SharedString>>,
    /// Accessible label for standalone icons; omitted marks the icon decorative.
    pub label: Prop<Option<SharedString>>,
    /// Play native hover/focus/press animation (defaults to `true`).
    #[prop(default = true)]
    pub animated: Prop<bool>,
    /// Playback repeat mode (`"auto"`, `"once"`, or `"loop"`).
    pub repeat: Prop<Option<SharedString>>,
    /// Playback speed multiplier (default `1.0`).
    #[prop(default = 1.0)]
    pub speed: Prop<f32>,
    /// Optional normalized start frame (`0.0..=1.0`).
    pub start_frame: Prop<Option<f32>>,
    /// Optional normalized end frame (`0.0..=1.0`).
    pub end_frame: Prop<Option<f32>>,
}

/// Renders a canonical animated semantic icon in TSX with native hover
/// animation enabled by default across all 5 curated animated sets.
#[component]
pub fn AnimatedSemanticIcon(props: AnimatedSemanticIconProps) -> impl IntoElement {
    let context_set = use_animated_icon_set();
    dynamic(move || {
        let size = props.size.get();
        let name = props.name.get();
        let Some(key) = AnimatedSemanticKey::from_key(name.as_str()) else {
            return view().size(px(size)).flex_shrink_0().into_element();
        };
        let explicit_set = props
            .set
            .get()
            .and_then(|prefix| AnimatedIconSet::from_prefix(prefix.as_str()));
        let resolved_set = explicit_set
            .or_else(|| context_set.map(|sig| sig.get()))
            .or_else(active_animated_icon_set);
        let explicit_color = props
            .color
            .get()
            .and_then(|hex| Rgb::from_hex(hex.as_str()).ok());
        let playback = PlaybackOptions {
            repeat: props
                .repeat
                .get()
                .map_or(RepeatMode::Auto, |r| RepeatMode::parse(r.as_str())),
            speed: props.speed.get(),
            start_frame: props.start_frame.get().unwrap_or(0.0),
            end_frame: props.end_frame.get().unwrap_or(1.0),
        };
        nsh::render_animated_resolved(
            resolved_set,
            key,
            explicit_color,
            props.stroke_width.get(),
            size,
            props.label.get(),
            props.animated.get(),
            playback,
        )
    })
}
