//! NSH adapters for Layered, Duotone, and Line Kubai icons.
//! Call animation helpers inside an NSH component's reactive owner.

use nsh_core::{
    element::{Image, ImageSrc},
    prelude::*,
};

use crate::{Icon, IconStyle, duotone, line};

/// A decorative 24-point layered icon with the upstream blue palette.
/// Use `.size(px(..))`, `.label(..).accessible(true)` and other NSH image setters.
pub fn icon(name: Icon) -> Image {
    icon_with(name, IconStyle::default())
}

/// A decorative 24-point layered icon with explicit colors. No runtime assets to register.
pub fn icon_with(name: Icon, style: IconStyle) -> Image {
    static_image(crate::data_uri(&name.svg(style)))
}

/// A decorative 24-point two-tone solid icon with the upstream accent palette.
pub fn duotone_icon(name: duotone::Icon) -> Image {
    duotone_icon_with(name, duotone::IconStyle::default())
}

/// A decorative 24-point two-tone solid icon with explicit colors.
pub fn duotone_icon_with(name: duotone::Icon, style: duotone::IconStyle) -> Image {
    static_image(crate::data_uri(&name.svg(style)))
}

/// A decorative 24-point line icon with the default outline style.
pub fn line_icon(name: line::Icon) -> Image {
    line_icon_with(name, line::IconStyle::default())
}

/// A decorative 24-point line icon with explicit stroke width, variant, and colors.
pub fn line_icon_with(name: line::Icon, style: line::IconStyle) -> Image {
    static_image(crate::data_uri(&name.svg(style)))
}

fn static_image(uri: String) -> Image {
    image(ImageSrc::from(uri))
        .size(px(24.0))
        .accessible(false)
        .fade_duration(0.0)
}

#[cfg(feature = "animation")]
use nsh_icons_core::animation::{
    AnimationSpec, PlaybackMode, PlaybackOptions, animated_frames_with_raster,
    apply_view_accessibility, hover_frames_with_playback,
};

#[cfg(feature = "animation")]
fn layered_playback_frames(name: Icon, style: IconStyle) -> Vec<ImageSrc> {
    let Some(motion_bytes) = name.motion_data() else {
        return vec![ImageSrc::from(crate::data_uri(&name.svg(style)))];
    };
    let motion = crate::render_layered_motion(&motion_bytes, style, name.tone());
    let mut out: Vec<ImageSrc> = motion
        .forward
        .iter()
        .map(|svg| ImageSrc::from(crate::data_uri(svg)))
        .collect();
    if let Some(reverse) = motion.reverse {
        out.extend(
            reverse
                .iter()
                .map(|svg| ImageSrc::from(crate::data_uri(svg))),
        );
    }
    out
}

/// Animates a layered icon toward the hover pose while `active` is true; false
/// reverses smoothly back to rest. Accepts an NSH signal or closure, e.g. a
/// parent button's hover/focus state. Respects the system's reduce-motion setting.
#[cfg(feature = "animation")]
pub fn animated_icon(name: Icon, style: IconStyle, active: impl IntoReactive<bool>) -> View {
    let rest_svg = name.svg(style);
    let raster = nsh_icons_core::needs_raster_supersample(&rest_svg);
    let initial = ImageSrc::from(crate::data_uri(&rest_svg));
    let Some(motion_bytes) = name.motion_data() else {
        return view().size(px(24.0)).accessible(false).child(
            image(initial)
                .size_full()
                .accessible(false)
                .fade_duration(0.0),
        );
    };
    let spec = crate::layered_motion_spec(&motion_bytes);
    animated_frames_with_raster(
        initial,
        raster,
        spec,
        move || layered_playback_frames(name, style),
        active,
    )
}

/// Self-triggered layered hover animation: pointer hover, keyboard focus or held press.
#[cfg(feature = "animation")]
pub fn hover_icon(name: Icon, style: IconStyle) -> View {
    hover_icon_with(name, style, PlaybackOptions::default())
}

/// Self-triggered layered hover animation with custom [`PlaybackOptions`].
#[cfg(feature = "animation")]
pub fn hover_icon_with(name: Icon, style: IconStyle, playback: PlaybackOptions) -> View {
    let rest_svg = name.svg(style);
    let raster = nsh_icons_core::needs_raster_supersample(&rest_svg);
    let initial = ImageSrc::from(crate::data_uri(&rest_svg));
    let Some(motion_bytes) = name.motion_data() else {
        return view().size(px(24.0)).accessible(false).child(
            image(initial)
                .size_full()
                .accessible(false)
                .fade_duration(0.0),
        );
    };
    let spec = crate::layered_motion_spec(&motion_bytes);
    hover_frames_with_playback(initial, raster, spec, playback, move || {
        layered_playback_frames(name, style)
    })
}

/// Animates a two-tone solid (Duotone) icon using its upstream hover choreography
/// (`OneShot` when it ends at rest, or `Phased` direct return when it holds an
/// offset pose while `active` stays true).
#[cfg(feature = "animation")]
pub fn duotone_animated_icon(
    name: duotone::Icon,
    style: duotone::IconStyle,
    active: impl IntoReactive<bool>,
) -> View {
    let spec = name.motion_spec();
    let rest_svg = name.svg(style);
    let raster = nsh_icons_core::needs_raster_supersample(&rest_svg) || name.uses_mask();
    let initial = ImageSrc::from(crate::data_uri(&rest_svg));
    animated_frames_with_raster(
        initial,
        raster,
        spec,
        move || {
            name.playback_frames(style)
                .iter()
                .map(|svg| ImageSrc::from(crate::data_uri(svg)))
                .collect()
        },
        active,
    )
}

/// Self-triggered two-tone solid hover animation.
#[cfg(feature = "animation")]
pub fn duotone_hover_icon(name: duotone::Icon, style: duotone::IconStyle) -> View {
    duotone_hover_icon_with(name, style, PlaybackOptions::default())
}

/// Self-triggered two-tone solid hover animation with custom [`PlaybackOptions`].
#[cfg(feature = "animation")]
pub fn duotone_hover_icon_with(
    name: duotone::Icon,
    style: duotone::IconStyle,
    playback: PlaybackOptions,
) -> View {
    let spec = name.motion_spec();
    let rest_svg = name.svg(style);
    let raster = nsh_icons_core::needs_raster_supersample(&rest_svg) || name.uses_mask();
    let initial = ImageSrc::from(crate::data_uri(&rest_svg));
    hover_frames_with_playback(initial, raster, spec, playback, move || {
        name.playback_frames(style)
            .iter()
            .map(|svg| ImageSrc::from(crate::data_uri(svg)))
            .collect()
    })
}

/// Animates a Line icon using its upstream spring/keyframe physics.
///
/// One-shot effects play their full cycle and settle back to rest whenever
/// `active` becomes `true`. Looping effects (`name.loops() == true`, such as
/// `wifi` or `globe`) repeat while `active` stays `true` and settle cleanly at
/// rest once `active` turns `false`.
#[cfg(feature = "animation")]
pub fn line_animated_icon(
    name: line::Icon,
    style: line::IconStyle,
    active: impl IntoReactive<bool>,
) -> View {
    let duration_ms = name.duration_ms(style.variant) as f32;
    let mode = if name.loops() {
        PlaybackMode::Loop { duration_ms }
    } else {
        PlaybackMode::OneShot {
            duration_ms,
            reset_on_end: true,
        }
    };
    let spec = AnimationSpec::new(mode, 61);
    let rest_svg = name.svg(style);
    let raster =
        nsh_icons_core::needs_raster_supersample(&rest_svg) || name.uses_mask_for_style(style);
    let initial = ImageSrc::from(crate::data_uri(&rest_svg));
    animated_frames_with_raster(
        initial,
        raster,
        spec,
        move || {
            name.frames(style)
                .iter()
                .map(|svg| ImageSrc::from(crate::data_uri(svg)))
                .collect()
        },
        active,
    )
}

/// Self-triggered Line hover animation.
#[cfg(feature = "animation")]
pub fn line_hover_icon(name: line::Icon, style: line::IconStyle) -> View {
    line_hover_icon_with(name, style, PlaybackOptions::default())
}

/// Self-triggered Line hover animation with custom [`PlaybackOptions`].
#[cfg(feature = "animation")]
pub fn line_hover_icon_with(
    name: line::Icon,
    style: line::IconStyle,
    playback: PlaybackOptions,
) -> View {
    let duration_ms = name.duration_ms(style.variant) as f32;
    let mode = if name.loops() {
        PlaybackMode::Loop { duration_ms }
    } else {
        PlaybackMode::OneShot {
            duration_ms,
            reset_on_end: true,
        }
    };
    let spec = AnimationSpec::new(mode, 61);
    let rest_svg = name.svg(style);
    let raster =
        nsh_icons_core::needs_raster_supersample(&rest_svg) || name.uses_mask_for_style(style);
    let initial = ImageSrc::from(crate::data_uri(&rest_svg));
    hover_frames_with_playback(initial, raster, spec, playback, move || {
        name.frames(style)
            .iter()
            .map(|svg| ImageSrc::from(crate::data_uri(svg)))
            .collect()
    })
}

/// Props for the TSX `<KubaiIcon />` component exported by the `nsh-icons-kubai` nshm.
#[derive(Debug, Clone, PartialEq, Props)]
pub struct KubaiIconProps {
    /// Upstream kebab-case icon name (for example `"folder"`, or an imported constant like `Folder`).
    pub icon: Prop<SharedString>,
    /// Width and height in points (defaults to `24.0`).
    #[prop(default = 24.0)]
    pub size: Prop<f32>,
    /// Optional `#rrggbb` accent color (defaults to Kubai's upstream blue).
    pub accent: Prop<Option<SharedString>>,
    /// Palette variant: `"color"` (default) or `"soft"`.
    pub variant: Prop<Option<SharedString>>,
    /// Play Kubai's 61-pose sampled hover animation when the `animation` feature is enabled.
    #[prop(default = false)]
    pub animated: Prop<bool>,
    /// Accessible label for standalone icons; omitted marks the icon decorative.
    pub label: Prop<Option<SharedString>>,
}

/// Renders a Kubai Layered icon in TSX with Color/Soft palette styling and optional hover animation.
#[component]
pub fn KubaiIcon(props: KubaiIconProps) -> impl IntoElement {
    dynamic(move || {
        let name = props.icon.get();
        let Some(glyph) = Icon::from_name(name.as_str()) else {
            return view().size(px(props.size.get())).into_element();
        };
        let mut style = IconStyle::default();
        if let Some(hex) = props.accent.get() {
            if let Ok(rgb) = crate::Rgb::from_hex(hex.as_str()) {
                style.accent = rgb;
            }
        }
        if let Some(variant) = props.variant.get() {
            if variant.as_str().eq_ignore_ascii_case("soft") {
                style.variant = crate::Variant::Soft;
            }
        }
        let size = props.size.get();
        let label = props.label.get();
        let (box_size, offset) = crate::layered_bleed_bounds(size);
        #[cfg(feature = "animation")]
        if props.animated.get() {
            let inner = hover_icon(glyph, style)
                .size(px(box_size))
                .absolute()
                .left(px(offset))
                .top(px(offset));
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
        let markup = glyph.svg(style);
        let raster = nsh_icons_core::needs_raster_supersample(&markup);
        let inner = view()
            .size(px(box_size))
            .absolute()
            .left(px(offset))
            .top(px(offset))
            .pointer_events(nsh_core::PointerEvents::None)
            .child(nsh_icons_core::render_svg_view(
                ImageSrc::from(crate::data_uri(&markup)),
                raster,
                box_size,
                None,
            ));
        nsh_icons_core::apply_view_accessibility(
            view()
                .size(px(size))
                .relative()
                .flex_shrink_0()
                .child(inner),
            label,
        )
        .into_element()
    })
}

/// Props for the TSX `<KubaiDuotoneIcon />` component.
#[derive(Debug, Clone, PartialEq, Props)]
pub struct KubaiDuotoneIconProps {
    /// Upstream kebab-case icon name (for example `"folder"`).
    pub icon: Prop<SharedString>,
    /// Width and height in points (defaults to `24.0`).
    #[prop(default = 24.0)]
    pub size: Prop<f32>,
    /// Optional `#rrggbb` primary accent color (defaults to `#5A76F2`).
    pub accent: Prop<Option<SharedString>>,
    /// Optional `#rrggbb` light-tone override (defaults to 40% accent over white).
    pub light: Prop<Option<SharedString>>,
    /// Play Kubai's two-tone hover animation when the `animation` feature is enabled.
    #[prop(default = false)]
    pub animated: Prop<bool>,
    /// Accessible label for standalone icons; omitted marks the icon decorative.
    pub label: Prop<Option<SharedString>>,
}

/// Renders a Kubai Two-tone solid (Duotone) icon in TSX with optional hover animation.
#[component]
pub fn KubaiDuotoneIcon(props: KubaiDuotoneIconProps) -> impl IntoElement {
    dynamic(move || {
        let name = props.icon.get();
        let Some(glyph) = duotone::Icon::from_name(name.as_str()) else {
            return view().size(px(props.size.get())).into_element();
        };
        let mut style = duotone::IconStyle::default();
        if let Some(hex) = props.accent.get() {
            if let Ok(rgb) = crate::Rgb::from_hex(hex.as_str()) {
                style.accent = rgb;
            }
        }
        if let Some(hex) = props.light.get() {
            if let Ok(rgb) = crate::Rgb::from_hex(hex.as_str()) {
                style.light = Some(rgb);
            }
        }
        let size = props.size.get();
        let label = props.label.get();
        #[cfg(feature = "animation")]
        if props.animated.get() {
            return apply_view_accessibility(
                duotone_hover_icon(glyph, style).size(px(size)),
                label,
            )
            .into_element();
        }
        let markup = glyph.svg(style);
        let raster = nsh_icons_core::needs_raster_supersample(&markup);
        nsh_icons_core::render_svg_view(
            ImageSrc::from(crate::data_uri(&markup)),
            raster,
            size,
            label,
        )
    })
}

/// Props for the TSX `<KubaiLineIcon />` component.
#[derive(Debug, Clone, PartialEq, Props)]
pub struct KubaiLineIconProps {
    /// Upstream kebab-case icon name (for example `"folder"`).
    pub icon: Prop<SharedString>,
    /// Width and height in points (defaults to `24.0`).
    #[prop(default = 24.0)]
    pub size: Prop<f32>,
    /// Optional `#rrggbb` ink color.
    pub color: Prop<Option<SharedString>>,
    /// Optional `#rrggbb` surface background for `line-duo` / `solid-tint` mixing.
    pub background: Prop<Option<SharedString>>,
    /// Stroke width on the 24×24 grid (defaults to `2.0`).
    #[prop(default = 2.0)]
    pub stroke_width: Prop<f32>,
    /// Line variant: `"outline"` (default), `"line-duo"`, `"fill"`, or `"solid-tint"`.
    pub variant: Prop<Option<SharedString>>,
    /// Style Engine preset (`"round"`, `"neutral"`, `"crisp"`, `"sharp"`) or `0..=100` slider point.
    pub shape: Prop<Option<SharedString>>,
    /// Optional fine-grained corner roundness (`0..=100`, where `100` is designed roundness and `0` is sharp).
    pub corners: Prop<Option<f32>>,
    /// Optional fine-grained corner curve smoothing (`0..=100`, where `100` is continuous curve and `0` is circular arc).
    pub curves: Prop<Option<f32>>,
    /// Optional fine-grained inter-part clear spacing (`0..=100`, where `100` is designed spacing and `0` is tightest).
    pub spacing: Prop<Option<f32>>,
    /// Optional fine-grained line end style (`"round"` or `"flat"`).
    pub line_ends: Prop<Option<SharedString>>,
    /// Play Kubai's spring/keyframe hover animation when the `animation` feature is enabled.
    #[prop(default = false)]
    pub animated: Prop<bool>,
    /// Accessible label for standalone icons; omitted marks the icon decorative.
    pub label: Prop<Option<SharedString>>,
}

/// Renders a Kubai Line icon in TSX with optical stroke selection, 4 variants, continuous Style Engine shaping, and optional hover animation.
#[component]
pub fn KubaiLineIcon(props: KubaiLineIconProps) -> impl IntoElement {
    dynamic(move || {
        let name = props.icon.get();
        let Some(glyph) = line::Icon::from_name(name.as_str()) else {
            return view().size(px(props.size.get())).into_element();
        };
        let mut style = line::IconStyle::default();
        if let Some(hex) = props.color.get() {
            if let Ok(rgb) = crate::Rgb::from_hex(hex.as_str()) {
                style.color = rgb;
            }
        }
        if let Some(hex) = props.background.get() {
            if let Ok(rgb) = crate::Rgb::from_hex(hex.as_str()) {
                style.background = rgb;
            }
        }
        let sw = props.stroke_width.get();
        if sw.is_finite() && sw > 0.0 {
            style.stroke_width = sw;
        }
        if let Some(variant) = props.variant.get() {
            if let Some(parsed) = line::Variant::from_name(variant.as_str()) {
                style.variant = parsed;
            }
        }
        if let Some(shape_spec) = props.shape.get() {
            if let Some(parsed) = line::LineShape::parse(shape_spec.as_str()) {
                style.shape = parsed;
            }
        }
        let mut custom = style.shape;
        let mut axis_overridden = false;
        if let Some(c) = props.corners.get()
            && c.is_finite()
        {
            custom.corner = (c / 100.0).clamp(0.0, 1.0);
            axis_overridden = true;
        }
        if let Some(sm) = props.curves.get()
            && sm.is_finite()
        {
            custom.smooth = (sm / 100.0).clamp(0.0, 1.0);
            axis_overridden = true;
        }
        if let Some(sp) = props.spacing.get()
            && sp.is_finite()
        {
            custom.space = (sp / 100.0).clamp(0.0, 1.0);
            axis_overridden = true;
        }
        if let Some(ends) = props.line_ends.get()
            && let Some(cap) = line::LineCap::from_name(ends.as_str())
        {
            custom.cap = cap;
            axis_overridden = true;
        }
        if axis_overridden {
            style.shape =
                line::LineShape::new(custom.corner, custom.smooth, custom.space, custom.cap);
        }
        let size = props.size.get();
        let label = props.label.get();
        #[cfg(feature = "animation")]
        if props.animated.get() {
            return apply_view_accessibility(line_hover_icon(glyph, style).size(px(size)), label)
                .into_element();
        }
        let markup = glyph.svg(style);
        let raster = nsh_icons_core::needs_raster_supersample(&markup);
        nsh_icons_core::render_svg_view(
            ImageSrc::from(crate::data_uri(&markup)),
            raster,
            size,
            label,
        )
    })
}
