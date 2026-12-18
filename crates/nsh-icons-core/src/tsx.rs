//! `<Icon>`: the TSX component exported by the `nsh-icons-core` nshm.
//!
//! Renders any collection specifier (`icon("home")` from `nsh-icons-lucide`,
//! `nsh-icons-tabler`, or `nsh-icons-kubai`), any compile-time `Glyph`
//! constant, or any SVG `data:` URI / URL drawn with `currentColor`.

use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use crate::{Rgb, glyph, registry, svg as svg_util};

/// Props accepted by the TSX `<Icon />` component.
#[derive(Debug, Clone, PartialEq, Props)]
pub struct IconProps {
    /// Icon source: a tree-shaken `data:image/svg+xml,...` constant, a collection
    /// specifier (`nsh-icon://<prefix>/<name>`), or any SVG URL.
    pub icon: Prop<SharedString>,
    /// Width and height in points (defaults to `16.0`, matching body text line height).
    #[prop(default = 16.0)]
    pub size: Prop<f32>,
    /// Line width in the icon's own units for stroked icons (for example Lucide's `2.0`).
    pub stroke_width: Prop<Option<f32>>,
    /// Optional explicit `#rrggbb` color override for `currentColor`; omitted inherits text color.
    pub color: Prop<Option<SharedString>>,
    /// Accessible label for standalone semantic icons; omitted hides decorative icons from screen readers.
    pub label: Prop<Option<SharedString>>,
    /// Play native hover/focus/press animation when the resolved icon carries SMIL or CSS motion.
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

fn render_static_markup(markup: &str, size: f32, label: Option<SharedString>) -> AnyElement {
    let src_img = crate::nsh::svg_image_src(markup);
    if crate::svg::needs_raster_supersample(markup) {
        return image(src_img)
            .size(px(size))
            .flex_shrink_0()
            .object_fit(nsh_core::ResizeMode::Contain)
            .fade_duration(0.0)
            .accessible(label.is_some())
            .accessibility_elements_hidden(label.is_none())
            .role(AccessibilityRole::Image)
            .label(label.unwrap_or_default())
            .into_element();
    }
    svg(src_img)
        .size(px(size))
        .flex_shrink_0()
        .accessible(label.is_some())
        .accessibility_elements_hidden(label.is_none())
        .role(AccessibilityRole::Image)
        .label(label.unwrap_or_default())
        .into_element()
}

/// Renders an NSH vector icon in TSX.
///
/// Tint it with a `text-*` class (`class="text-primary"`) or an explicit `color="#2563eb"` prop.
/// Pass `animated` on any standard animated SVG collection (`line-md`, `lucide-animated`,
/// `heroicons-animated`, `animateicons`, `meteocons`, `svg-spinners`, etc.) to enable native
/// hover playback across all platforms. Custom multi-style resolvers (such as `nsh-icons-kubai`)
/// render static poses through `<Icon />`; use `<KubaiIcon animated />`,
/// `<KubaiDuotoneIcon animated />`, or `<KubaiLineIcon animated />` for Kubai's multi-variant
/// sampled animations.
#[component]
pub fn Icon(props: IconProps) -> impl IntoElement {
    dynamic(move || {
        let src = props.icon.get();
        let explicit_color = props
            .color
            .get()
            .and_then(|hex| Rgb::from_hex(hex.as_str()).ok());
        let stroke_width = props.stroke_width.get();
        let size = props.size.get();
        let label = props.label.get();

        if let Some(found) = registry::resolve_icon(&src) {
            let no_derivatives = found.is_no_derivatives();
            let effective_color = if no_derivatives { None } else { explicit_color };
            if props.animated.get() && found.is_animated() {
                let mut raw = found.svg();
                let mut still = found.static_svg();
                if !no_derivatives && effective_color.is_none() {
                    if let Some(norm) = svg_util::normalize_monochrome(&raw) {
                        raw = norm;
                    }
                    if let Some(norm) = svg_util::normalize_monochrome(&still) {
                        still = norm;
                    }
                }
                if !no_derivatives
                    && let Some(width) = stroke_width
                {
                    if let Some(updated) = glyph::with_stroke_width(&raw, width) {
                        raw = updated;
                    }
                    if let Some(updated) = glyph::with_stroke_width(&still, width) {
                        still = updated;
                    }
                }
                let playback = crate::PlaybackOptions {
                    repeat: props
                        .repeat
                        .get()
                        .map_or(crate::RepeatMode::Auto, |r| crate::RepeatMode::parse(r.as_str())),
                    speed: props.speed.get(),
                    start_frame: props.start_frame.get().unwrap_or(0.0),
                    end_frame: props.end_frame.get().unwrap_or(1.0),
                };
                let animated = if playback.is_default() {
                    crate::animation::hover_svg(raw, still, effective_color)
                } else {
                    crate::animation::hover_svg_with(raw, still, effective_color, playback)
                }
                .size(px(size))
                .flex_shrink_0();
                return crate::animation::apply_view_accessibility(animated, label).into_element();
            }

            let mut markup = match effective_color {
                Some(rgb) => found.static_svg_with(rgb),
                None => {
                    let raw = found.static_svg();
                    if no_derivatives {
                        raw
                    } else {
                        svg_util::normalize_monochrome(&raw).unwrap_or(raw)
                    }
                }
            };
            if !no_derivatives
                && let Some(width) = stroke_width
                && let Some(updated) = glyph::with_stroke_width(&markup, width)
            {
                markup = updated;
            }
            return render_static_markup(&markup, size, label);
        }

        if let Some(markup) = registry::resolve_custom_svg(&src, explicit_color, stroke_width) {
            return render_static_markup(&markup, size, label);
        }

        let mut resolved = src.to_string();
        if let Some(width) = stroke_width {
            if let Some(updated) = glyph::with_stroke_width(&resolved, width) {
                resolved = updated;
            }
        }
        if resolved.trim_start().starts_with("<svg") {
            let markup = match explicit_color {
                Some(rgb) => svg_util::recolor(&resolved, rgb),
                None => resolved,
            };
            return render_static_markup(&markup, size, label);
        }
        let image_src = if let Some(rgb) = explicit_color {
            if resolved.starts_with("data:image/svg+xml,") {
                ImageSrc::from(svg_util::recolor_data_uri(&resolved, rgb))
            } else {
                ImageSrc::from(resolved)
            }
        } else {
            ImageSrc::from(resolved)
        };
        svg(image_src)
            .size(px(size))
            .flex_shrink_0()
            .accessible(label.is_some())
            .accessibility_elements_hidden(label.is_none())
            .role(AccessibilityRole::Image)
            .label(label.unwrap_or_default())
            .into_element()
    })
}
