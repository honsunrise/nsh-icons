//! Native Shell adapters and `nshm` registration powered by Stage 2 `VA01` rendering.

use nsh_core::{
    element::{ImageSrc, IntoReactive, Reactive, Svg},
    prelude::*,
};
use vecanim_ir::{CompiledAsset as CompiledIcon, Rgb};

use crate::{
    Icon,
    render::{RenderOptions, emit_compiled_svg},
    svg_lite,
};

#[cfg(not(target_arch = "wasm32"))]
use vecanim_ir::{AssetFlags as IconFlags, IrPayload};

#[cfg(not(target_arch = "wasm32"))]
use crate::render::rasterize_compiled_rgba;

/// Default point size of [`svg_icon`] and [`labeled_icon`], matching body text line height.
pub const DEFAULT_SIZE: f32 = 16.0;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn stage2_px_size(size_pt: f32) -> u32 {
    (size_pt.max(1.0) * 3.0).ceil().clamp(24.0, 512.0) as u32
}

/// Builds a vector [`ImageSrc`] from raw SVG markup, ensuring the SVG XML namespace
/// and `viewBox` are present while preserving authored intrinsic dimensions.
pub fn svg_image_src(markup: &str) -> ImageSrc {
    let with_ns = svg_lite::ensure_svg_xmlns(markup);
    let with_vb = svg_lite::ensure_view_box_cow(&with_ns);
    ImageSrc::svg_markup(&with_vb)
}

/// A decorative collection icon that inherits the surrounding text colour.
pub fn icon(icon: Icon) -> Svg {
    svg(svg_image_src(&icon.static_svg()))
        .flex_shrink_0()
        .accessibility_elements_hidden(true)
}

/// A decorative collection icon with `currentColor` replaced by an explicit colour.
pub fn icon_with(icon: Icon, color: Rgb) -> Svg {
    svg(svg_image_src(&icon.static_svg_with(color)))
        .flex_shrink_0()
        .accessibility_elements_hidden(true)
}

/// A decorative collection icon with an explicit `stroke-width` and optional explicit colour.
pub fn icon_with_stroke(icon: Icon, color: Option<Rgb>, stroke_width: f32) -> Svg {
    let compiled = icon.compiled();
    let markup = emit_compiled_svg(
        &compiled,
        RenderOptions {
            time_ms: None,
            time_secs: None,
            color,
            stroke_width: Some(stroke_width),
            apply_bleed: false,
            white_tint_mask: false,
        },
    );
    svg(svg_image_src(&markup))
        .flex_shrink_0()
        .accessibility_elements_hidden(true)
}

/// Builds an inline NSH style setting `tintColor: "currentColor"` so `image(...)`
/// raster templates inherit live parent `text_color` (including theme switches).
pub(crate) fn current_color_tint_style() -> nsh_core::element::Style {
    nsh_core::element::Style::from_decls([nsh_core::StyleDecl::Set(
        nsh_core::StyleKey::TintColor,
        nsh_core::PropertyValue::CurrentColor,
    )])
}

/// Renders any SVG [`ImageSrc`] at `size` points using the unified cross-platform
/// anti-aliasing and capability backend.
pub fn render_svg_view(
    src: impl IntoReactive<ImageSrc>,
    raster: bool,
    size: f32,
    label: Option<SharedString>,
) -> AnyElement {
    render_svg_view_with_tint(src, raster, false, size, label)
}

pub(crate) fn render_svg_view_with_tint(
    src: impl IntoReactive<ImageSrc>,
    raster: bool,
    tint_current_color: bool,
    size: f32,
    label: Option<SharedString>,
) -> AnyElement {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = tint_current_color;
        let child = if raster {
            let factor = crate::animation::WEB_AA_SUPERSAMPLE;
            let off = 0.5 - factor * 0.5;
            svg(src)
                .test_id(crate::animation::WEB_AA_SVG_TEST_ID)
                .absolute()
                .top(relative(off))
                .left(relative(off))
                .size(relative(factor))
                .scale(1.0 / factor)
                .accessible(false)
        } else {
            svg(src).absolute().inset_0().size_full().accessible(false)
        };
        let container = view()
            .size(px(size))
            .flex_shrink_0()
            .relative()
            .child(child);
        crate::animation::apply_view_accessibility(container, label).into_element()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if raster {
            let img = image(src)
                .size(px(size))
                .flex_shrink_0()
                .object_fit(nsh_core::ResizeMode::Contain)
                .fade_duration(0.0)
                .accessible(label.is_some())
                .accessibility_elements_hidden(label.is_none())
                .role(AccessibilityRole::Image)
                .label(label.unwrap_or_default());
            if tint_current_color {
                img.inline_style(current_color_tint_style()).into_element()
            } else {
                img.into_element()
            }
        } else {
            svg(src)
                .size(px(size))
                .flex_shrink_0()
                .accessible(label.is_some())
                .accessibility_elements_hidden(label.is_none())
                .role(AccessibilityRole::Image)
                .label(label.unwrap_or_default())
                .into_element()
        }
    }
}

/// Builds a Stage 2 [`ImageSrc`] for a compiled `VA01` icon at `size_pt` points, returning
/// `(src, uses_raster_image, tint_current_color)`.
pub(crate) fn compiled_frame_image_src(
    compiled: &CompiledIcon,
    opts: RenderOptions,
    size_pt: f32,
    allow_rgba: bool,
) -> (ImageSrc, bool, bool) {
    let eff_color = if compiled.supports_color() {
        opts.color
    } else {
        None
    };

    #[cfg(not(target_arch = "wasm32"))]
    {
        if allow_rgba
            && matches!(compiled.payload, IrPayload::Vector(_))
            && (eff_color.is_some() || !compiled.flags.contains(IconFlags::MIXED_CURRENT_COLOR))
        {
            let white_tint = eff_color.is_none()
                && compiled.is_pure_current_color()
                && !compiled.is_no_derivatives();
            let px_size = stage2_px_size(size_pt);
            if let Some(pixels) = rasterize_compiled_rgba(
                compiled,
                px_size,
                RenderOptions {
                    color: eff_color,
                    white_tint_mask: white_tint,
                    ..opts
                },
            ) {
                return (ImageSrc::rgba(px_size, px_size, pixels), true, white_tint);
            }
        }
        let markup = emit_compiled_svg(
            compiled,
            RenderOptions {
                color: eff_color,
                white_tint_mask: false,
                ..opts
            },
        );
        let raster = compiled.needs_raster();
        let tint = raster && eff_color.is_none() && compiled.is_pure_current_color();
        (svg_image_src(&markup), raster, tint)
    }

    #[cfg(target_arch = "wasm32")]
    {
        let _ = (size_pt, allow_rgba);
        let markup = emit_compiled_svg(
            compiled,
            RenderOptions {
                color: eff_color,
                white_tint_mask: false,
                ..opts
            },
        );
        let raster = compiled.needs_raster();
        let tint = eff_color.is_none() && compiled.is_pure_current_color();
        (ImageSrc::svg_markup(&markup), raster, tint)
    }
}

/// Renders a compiled `VA01` icon directly via Stage 2 `tiny-skia` rasterization on native
/// (zero XML/`usvg` parsing) and canonical vector SVG on Web.
pub fn render_compiled_icon(
    compiled: &CompiledIcon,
    color: Option<Rgb>,
    stroke_width: Option<f32>,
    size: f32,
    label: Option<SharedString>,
) -> AnyElement {
    let (src, raster, tint) = compiled_frame_image_src(
        compiled,
        RenderOptions {
            time_ms: None,
            time_secs: None,
            color,
            stroke_width,
            apply_bleed: false,
            white_tint_mask: false,
        },
        size,
        true,
    );
    render_svg_view_with_tint(src, raster, tint, size, label)
}

/// Renders raw SVG markup at `size` points.
pub(crate) fn render_static_svg_markup(
    markup: &str,
    size: f32,
    label: Option<SharedString>,
) -> AnyElement {
    let raster = svg_lite::needs_raster_supersample(markup);
    render_svg_view_with_tint(svg_image_src(markup), raster, false, size, label)
}

/// Renders a collection icon's static pose at `size` points via Stage 2 `VA01` rendering.
pub fn render_icon(icon: Icon, color: Option<Rgb>, size: f32) -> AnyElement {
    let compiled = icon.compiled();
    render_compiled_icon(&compiled, color, None, size, None)
}

/// Like [`render_icon`], also applying an explicit `stroke_width` when positive/finite
/// and permitted by the icon's license.
pub fn render_icon_with_stroke(
    icon: Icon,
    color: Option<Rgb>,
    stroke_width: f32,
    size: f32,
) -> AnyElement {
    let compiled = icon.compiled();
    render_compiled_icon(&compiled, color, Some(stroke_width), size, None)
}

/// A decorative icon at [`DEFAULT_SIZE`] points in the inherited text colour,
/// hidden from screen readers.
pub fn svg_icon(src: impl IntoReactive<ImageSrc>) -> Svg {
    svg(src)
        .size(px(DEFAULT_SIZE))
        .flex_shrink_0()
        .accessibility_elements_hidden(true)
}

/// An icon that stands alone and conveys meaning: screen readers announce `label` as an image.
pub fn labeled_icon(src: impl IntoReactive<ImageSrc>, label: impl Into<SharedString>) -> Svg {
    svg(src)
        .size(px(DEFAULT_SIZE))
        .flex_shrink_0()
        .accessible(true)
        .role(AccessibilityRole::Image)
        .label(label.into())
}

impl IntoReactive<ImageSrc> for Icon {
    fn into_reactive(self) -> Reactive<ImageSrc> {
        Reactive::Static(svg_image_src(&self.static_svg()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Collection, CollectionMeta};
    use vecanim_compiler::{CompileOptions, compile_svg_to_bytes};

    fn make_compiled_collection(
        prefix: &'static str,
        entries: &[(&'static str, &str, bool)],
        nd_names: &'static [&'static str],
    ) -> &'static Collection {
        let mut names = Vec::new();
        let mut payload = Vec::new();
        let mut idx = Vec::with_capacity(entries.len() * 24);
        for &(name, raw_svg, no_deriv) in entries {
            let compiled = compile_svg_to_bytes(
                raw_svg,
                CompileOptions {
                    no_derivatives: no_deriv,
                    prefer_vector: true,
                },
            )
            .expect("compile test svg");
            let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
            std::io::Write::write_all(&mut enc, &compiled).unwrap();
            let comp = enc.finish().unwrap();

            let name_off = names.len() as u32;
            names.extend_from_slice(name.as_bytes());
            let raw_off = payload.len() as u32;
            payload.extend_from_slice(&comp);

            idx.extend_from_slice(&name_off.to_le_bytes());
            idx.extend_from_slice(&(name.len() as u16).to_le_bytes());
            idx.extend_from_slice(&0u16.to_le_bytes());
            idx.extend_from_slice(&raw_off.to_le_bytes());
            idx.extend_from_slice(&(comp.len() as u32).to_le_bytes());
            idx.extend_from_slice(&0u32.to_le_bytes());
            idx.extend_from_slice(&0u32.to_le_bytes());
        }
        Box::leak(Box::new(
            Collection::new(
                CollectionMeta {
                    prefix,
                    name: "Test",
                    author: "Test",
                    license: "MIT",
                    license_url: "",
                    source: "",
                    license_file: "",
                    palette: false,
                    category: "",
                    tags: &[],
                    version: "",
                },
                &[&[]],
                Box::leak(idx.into_boxed_slice()),
                Box::leak(names.into_boxed_slice()),
                Box::leak(payload.into_boxed_slice()),
            )
            .with_no_derivatives(nd_names),
        ))
    }

    #[test]
    fn icon_into_reactive_preserves_authored_intrinsic_dimensions() {
        let markup = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="currentColor"><path d="M2 12h20"/></svg>"#;
        assert_eq!(svg_image_src(markup), ImageSrc::svg_markup(markup));
        let no_vb = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" fill="currentColor"><path d="M2 12h20"/></svg>"#;
        assert_eq!(
            svg_image_src(no_vb),
            ImageSrc::svg_markup(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" fill="currentColor" viewBox="0 0 24 24"><path d="M2 12h20"/></svg>"#
            ),
        );
        let no_ns = r#"<svg viewBox="0 0 24 24" fill="none"><path d="M2 12h20"/></svg>"#;
        assert_eq!(
            svg_image_src(no_ns),
            ImageSrc::svg_markup(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M2 12h20"/></svg>"#
            ),
        );

        let col = make_compiled_collection("test", &[("demo", markup, false)], &[]);
        let icon = col.icon("demo").expect("demo icon");
        let static_svg = icon.static_svg();
        assert!(static_svg.contains(r#"width="24" height="24" viewBox="0 0 24 24""#));
        assert!(static_svg.contains(r#"fill="currentColor""#));
    }

    #[test]
    fn with_stroke_width_updates_decimal_stroke_for_collection_markup() {
        let markup = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2"><path d="M2 12h20"/></svg>"#;
        let updated = crate::with_stroke_width(markup, 1.73).expect("stroke replaced");
        assert!(
            updated.contains("stroke-width=\"1.73\""),
            "updated: {updated}"
        );
    }

    #[test]
    fn no_derivatives_icons_refuse_recolor_and_normalization() {
        let markup = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M2 12h20"/></svg>"#;
        let col = make_compiled_collection(
            "simple-icons",
            &[("cc0icon", markup, false), ("jpeg", markup, true)],
            &["jpeg"],
        );

        let cc0 = col.icon("cc0icon").expect("cc0 icon");
        let jpeg = col.icon("jpeg").expect("nd icon");
        assert!(!cc0.is_no_derivatives());
        assert!(cc0.supports_color());
        assert!(
            cc0.static_svg_with(Rgb::new(0x25, 0x63, 0xeb))
                .contains("#2563eb")
        );
        assert!(cc0.static_svg().contains("currentColor"));

        assert!(jpeg.is_no_derivatives());
        assert!(!jpeg.supports_color());
        assert_eq!(jpeg.svg_with(Rgb::new(0x25, 0x63, 0xeb)), markup);
        assert_eq!(jpeg.static_svg_with(Rgb::new(0x25, 0x63, 0xeb)), markup);
        let (rendered, supports) = jpeg.static_svg_for(Some(Rgb::new(0x25, 0x63, 0xeb)));
        assert!(!supports);
        assert_eq!(rendered, markup);
    }
}
