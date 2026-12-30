//! `<Icon>`: the TSX component exported by the `nsh-icons-core` nshm.
//!
//! Renders any collection specifier (`icon("home")` from `nsh-icons-lucide`,
//! `nsh-icons-tabler`, or `nsh-icons-kubai`), any compile-time `Glyph`
//! constant, or any SVG `data:` URI / URL drawn with `currentColor`.

use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

use crate::{Rgb, glyph, registry, render, svg_lite};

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
    crate::nsh::render_static_svg_markup(markup, size, label)
}

/// Renders an NSH vector icon in TSX.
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
            let compiled = found.compiled();
            let effective_color = if compiled.is_no_derivatives() {
                None
            } else {
                explicit_color
            };
            let effective_stroke = if compiled.is_no_derivatives() {
                None
            } else {
                stroke_width
            };
            if props.animated.get() && compiled.is_animated() {
                let playback = crate::PlaybackOptions {
                    repeat: props.repeat.get().map_or(crate::RepeatMode::Auto, |r| {
                        crate::RepeatMode::parse(r.as_str())
                    }),
                    speed: props.speed.get(),
                    start_frame: props.start_frame.get().unwrap_or(0.0),
                    end_frame: props.end_frame.get().unwrap_or(1.0),
                };
                let animated = crate::animation::hover_compiled_with(
                    compiled,
                    effective_color,
                    effective_stroke,
                    size,
                    playback,
                )
                .size(px(size))
                .flex_shrink_0();
                return crate::animation::apply_view_accessibility(animated, label).into_element();
            }

            return crate::nsh::render_compiled_icon(
                &compiled,
                effective_color,
                effective_stroke,
                size,
                label,
            );
        }

        if props.animated.get() {
            let playback = crate::PlaybackOptions {
                repeat: props.repeat.get().map_or(crate::RepeatMode::Auto, |r| {
                    crate::RepeatMode::parse(r.as_str())
                }),
                speed: props.speed.get(),
                start_frame: props.start_frame.get().unwrap_or(0.0),
                end_frame: props.end_frame.get().unwrap_or(1.0),
            };
            if let Some(elem) = registry::resolve_custom_animated(
                &src,
                explicit_color,
                stroke_width,
                size,
                label.clone(),
                playback,
            ) {
                return elem;
            }
        }

        if let Some(markup) = registry::resolve_custom_svg(&src, explicit_color, stroke_width) {
            if is_kubai_layered_bleed(&src, &markup) {
                let unit = size / 31.0;
                let box_size = 36.0 * unit;
                let offset = -2.5 * unit;
                let inner = view()
                    .size(px(box_size))
                    .absolute()
                    .left(px(offset))
                    .top(px(offset))
                    .pointer_events(nsh_core::PointerEvents::None)
                    .child(render_static_markup(&markup, box_size, None));
                return crate::animation::apply_view_accessibility(
                    view()
                        .size(px(size))
                        .relative()
                        .flex_shrink_0()
                        .child(inner),
                    label,
                )
                .into_element();
            }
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
                Some(rgb) => render::replace_current_color_fast(&resolved, rgb),
                None => resolved,
            };
            return render_static_markup(&markup, size, label);
        }
        let image_src = if let Some(rgb) = explicit_color {
            if resolved.starts_with("data:image/svg+xml,") {
                ImageSrc::from(svg_lite::recolor_data_uri(&resolved, rgb))
            } else {
                ImageSrc::from(resolved)
            }
        } else {
            ImageSrc::from(resolved)
        };
        crate::nsh::render_svg_view(image_src, false, size, label)
    })
}

fn is_kubai_layered_bleed(src: &str, markup: &str) -> bool {
    src.starts_with("nsh-icon://kubai/")
        || ((src.starts_with("nsh-icon://semantic/")
            || src.starts_with("nsh-icon://semantic-animated/"))
            && markup.contains("viewBox=\"-2.5 -5.5 36 36\""))
}

#[cfg(test)]
mod tests {
    use super::is_kubai_layered_bleed;

    #[test]
    fn kubai_layered_bleed_matches_direct_and_semantic_uris() {
        let layered = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-2.5 -5.5 36 36" width="96" height="96"></svg>"#;
        let standard = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"></svg>"#;
        assert!(is_kubai_layered_bleed("nsh-icon://kubai/search", layered));
        assert!(is_kubai_layered_bleed(
            "nsh-icon://semantic/search",
            layered
        ));
        assert!(is_kubai_layered_bleed(
            "nsh-icon://semantic-animated/search",
            layered
        ));
        assert!(!is_kubai_layered_bleed(
            "nsh-icon://semantic/search",
            standard
        ));
        assert!(!is_kubai_layered_bleed(
            "nsh-icon://kubai-duotone/search",
            standard
        ));
    }
}
