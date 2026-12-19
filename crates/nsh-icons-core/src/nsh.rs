//! Native Shell adapters and `nshm` registration.
//!
//! [`icon`] and [`icon_with`] render a collection [`crate::Icon`]'s static pose
//! (`static_svg()`). [`svg_icon`] and [`labeled_icon`] match `nsh-icon`'s
//! ergonomics for any [`crate::Glyph`], reactive closure, or SVG `ImageSrc`.

use nsh_core::{
    element::{ImageSrc, IntoReactive, Reactive, Svg},
    prelude::*,
};

use crate::{Icon, Rgb};

/// Default point size of [`svg_icon`] and [`labeled_icon`], matching body text line height.
pub const DEFAULT_SIZE: f32 = 16.0;

/// Builds a vector [`ImageSrc`] from SVG markup, resolving CSS `var(--..., fallback)`
/// paint fallbacks and ensuring a `viewBox` is present while preserving the authored
/// intrinsic dimensions without raster upscaling.
pub fn svg_image_src(markup: &str) -> ImageSrc {
    let resolved = crate::svg::resolve_css_var_fallbacks(markup);
    ImageSrc::svg_markup(&crate::svg::ensure_view_box(&resolved))
}

/// A decorative collection icon that inherits the surrounding text colour.
/// Construct the element inside an NSH component's reactive runtime.
///
/// Single-ink monochrome icons without `currentColor` are normalized to
/// `currentColor` automatically so `.text_color(...)` and light/dark themes work
/// uniformly; multi-color and chromatic icons keep their authored palette.
pub fn icon(icon: Icon) -> Svg {
    let raw = icon.static_svg();
    let markup = if icon.is_no_derivatives() {
        raw
    } else {
        crate::svg::normalize_monochrome(&raw).unwrap_or(raw)
    };
    svg(svg_image_src(&markup))
        .flex_shrink_0()
        .accessibility_elements_hidden(true)
}

/// A decorative collection icon with `currentColor` replaced by an explicit colour.
/// Construct the element inside an NSH component's reactive runtime.
///
/// Renders via NSH's vector [`svg`] element while preserving authored intrinsic dimensions.
pub fn icon_with(icon: Icon, color: Rgb) -> Svg {
    svg(svg_image_src(&icon.static_svg_with(color)))
        .flex_shrink_0()
        .accessibility_elements_hidden(true)
}

/// A decorative collection icon with an explicit `stroke-width` and optional explicit colour.
///
/// When `color` is `None`, single-ink monochrome icons inherit the surrounding text colour;
/// when `stroke_width` is positive and finite, every `stroke-width` attribute in the static
/// SVG is updated to match.
pub fn icon_with_stroke(icon: Icon, color: Option<Rgb>, stroke_width: f32) -> Svg {
    let mut markup = match color {
        Some(rgb) => icon.static_svg_with(rgb),
        None => {
            let raw = icon.static_svg();
            if icon.is_no_derivatives() {
                raw
            } else {
                crate::svg::normalize_monochrome(&raw).unwrap_or(raw)
            }
        }
    };
    if !icon.is_no_derivatives()
        && let Some(updated) = crate::glyph::with_stroke_width(&markup, stroke_width)
    {
        markup = updated;
    }
    svg(svg_image_src(&markup))
        .flex_shrink_0()
        .accessibility_elements_hidden(true)
}

/// Renders any SVG [`ImageSrc`] at `size` points using the unified cross-platform
/// anti-aliasing and capability backend:
/// - On Web (`wasm32`), wraps `svg(src)` in a 4× supersampled layer marked with
///   [`crate::animation::WEB_AA_SVG_TEST_ID`] so DPR-matched Nyquist prefiltering
///   yields analytic-grade vector edges across all browsers.
/// - On native targets, routes SVGs that require `resvg` (`raster == true`, such as
///   `<mask>`, `<filter>`, `<pattern>`, `<image>`, or `<text>`) through `image(src)`
///   and draws pure vector SVGs directly via `svg(src)`.
pub fn render_svg_view(
    src: impl IntoReactive<ImageSrc>,
    raster: bool,
    size: f32,
    label: Option<SharedString>,
) -> AnyElement {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = raster;
        let factor = crate::animation::WEB_AA_SUPERSAMPLE;
        let off = 0.5 - factor * 0.5;
        let container = view()
            .size(px(size))
            .flex_shrink_0()
            .relative()
            .child(
                svg(src)
                    .test_id(crate::animation::WEB_AA_SVG_TEST_ID)
                    .absolute()
                    .top(relative(off))
                    .left(relative(off))
                    .size(relative(factor))
                    .scale(1.0 / factor)
                    .accessible(false),
            );
        crate::animation::apply_view_accessibility(container, label).into_element()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if raster {
            image(src)
                .size(px(size))
                .flex_shrink_0()
                .object_fit(nsh_core::ResizeMode::Contain)
                .fade_duration(0.0)
                .accessible(label.is_some())
                .accessibility_elements_hidden(label.is_none())
                .role(AccessibilityRole::Image)
                .label(label.unwrap_or_default())
                .into_element()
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

/// Renders a collection icon's static pose at `size` points, automatically using
/// NSH's `image` (`resvg`) path when the SVG uses `<filter>`, `<mask>`, `<pattern>`,
/// `<image>`, or `<text>` on native targets, and unified 4× vector AA on Web.
pub fn render_icon(icon: Icon, color: Option<Rgb>, size: f32) -> AnyElement {
    let markup = match color {
        Some(rgb) => icon.static_svg_with(rgb),
        None => {
            let raw = icon.static_svg();
            if icon.is_no_derivatives() {
                raw
            } else {
                crate::svg::normalize_monochrome(&raw).unwrap_or(raw)
            }
        }
    };
    let src = svg_image_src(&markup);
    render_svg_view(src, crate::svg::needs_raster_supersample(&markup), size, None)
}

/// A decorative icon at [`DEFAULT_SIZE`] points in the inherited text colour,
/// hidden from screen readers.
///
/// Accepts a compile-time [`crate::Glyph`], a collection [`crate::Icon`], a
/// reactive closure (`move || if dark.get() { Lucide::Moon } else { Lucide::Sun }`),
/// or any NSH [`ImageSrc`].
pub fn svg_icon(src: impl IntoReactive<ImageSrc>) -> Svg {
    svg(src)
        .size(px(DEFAULT_SIZE))
        .flex_shrink_0()
        .accessibility_elements_hidden(true)
}

/// An icon that stands alone and conveys meaning (for example inside an icon-only
/// button): screen readers announce `label` as an image.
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
        Reactive::Static(ImageSrc::svg_markup(&self.static_svg()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Collection, CollectionMeta};

    #[test]
    fn icon_into_reactive_preserves_authored_intrinsic_dimensions() {
        // Build a minimal zlib-compressed 24×24 SVG icon record and verify
        // IntoReactive<ImageSrc> does not inflate root width/height to 256×256.
        let markup = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="M2 12h20"/></svg>"#;
        let normalized = svg_image_src(markup);
        let raw = ImageSrc::svg_markup(markup);
        assert_eq!(normalized, raw, "svg_image_src must preserve authored vector dimensions when viewBox exists");
        let no_vb = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M2 12h20"/></svg>"#;
        assert_eq!(
            svg_image_src(no_vb),
            ImageSrc::svg_markup(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="M2 12h20"/></svg>"#),
            "svg_image_src must inject missing viewBox without inflating width/height"
        );

        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut enc, markup.as_bytes()).unwrap();
        let payload: &'static [u8] = Box::leak(enc.finish().unwrap().into_boxed_slice());
        let names: &'static [u8] = b"demo";
        let mut idx = Vec::with_capacity(24);
        idx.extend_from_slice(&0u32.to_le_bytes()); // name_off
        idx.extend_from_slice(&4u16.to_le_bytes()); // name_len
        idx.extend_from_slice(&0u16.to_le_bytes()); // cat_id
        idx.extend_from_slice(&0u32.to_le_bytes()); // raw_off
        idx.extend_from_slice(&(payload.len() as u32).to_le_bytes()); // raw_len
        idx.extend_from_slice(&0u32.to_le_bytes()); // static_off
        idx.extend_from_slice(&0u32.to_le_bytes()); // static_len
        let index: &'static [u8] = Box::leak(idx.into_boxed_slice());
        let col: &'static Collection = Box::leak(Box::new(Collection::new(
            CollectionMeta {
                prefix: "test",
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
            index,
            names,
            payload,
        )));
        let icon = col.icon("demo").expect("demo icon");
        let Reactive::Static(src) = icon.into_reactive() else {
            panic!("Icon::into_reactive must yield Static ImageSrc");
        };
        assert_eq!(
            src, raw,
            "IntoReactive<ImageSrc> for Icon must preserve authored intrinsic size instead of upscaling to 256"
        );
    }

    #[test]
    fn with_stroke_width_updates_decimal_stroke_for_collection_markup() {
        let markup = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2"><path d="M2 12h20"/></svg>"#;
        let updated = crate::with_stroke_width(markup, 1.73).expect("stroke replaced");
        assert!(updated.contains("stroke-width=\"1.73\""), "updated: {updated}");
    }

    #[test]
    fn no_derivatives_icons_refuse_recolor_and_normalization() {
        let markup = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M2 12h20"/></svg>"#;
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut enc, markup.as_bytes()).unwrap();
        let payload: &'static [u8] = Box::leak(enc.finish().unwrap().into_boxed_slice());
        let names: &'static [u8] = b"cc0iconjpeg";
        let mut idx = Vec::with_capacity(48);
        for (off, len) in [(0u32, 7u16), (7u32, 4u16)] {
            idx.extend_from_slice(&off.to_le_bytes());
            idx.extend_from_slice(&len.to_le_bytes());
            idx.extend_from_slice(&0u16.to_le_bytes());
            idx.extend_from_slice(&0u32.to_le_bytes());
            idx.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            idx.extend_from_slice(&0u32.to_le_bytes());
            idx.extend_from_slice(&0u32.to_le_bytes());
        }
        let index: &'static [u8] = Box::leak(idx.into_boxed_slice());
        let col: &'static Collection = Box::leak(Box::new(
            Collection::new(
                CollectionMeta {
                    prefix: "simple-icons",
                    name: "Simple Icons",
                    author: "Simple Icons",
                    license: "CC0-1.0 AND CC-BY-ND-4.0",
                    license_url: "",
                    source: "",
                    license_file: "",
                    palette: false,
                    category: "",
                    tags: &[],
                    version: "",
                },
                &[&[]],
                index,
                names,
                payload,
            )
            .with_no_derivatives(&["jpeg"]),
        ));

        let cc0 = col.icon("cc0icon").expect("cc0 icon");
        let jpeg = col.icon("jpeg").expect("nd icon");
        assert!(!cc0.is_no_derivatives());
        assert!(cc0.supports_color());
        assert!(cc0.static_svg_with(Rgb::new(0x25, 0x63, 0xeb)).contains("#2563eb"));

        assert!(jpeg.is_no_derivatives());
        assert!(!jpeg.supports_color());
        assert_eq!(jpeg.svg_with(Rgb::new(0x25, 0x63, 0xeb)), markup);
        assert_eq!(jpeg.static_svg_with(Rgb::new(0x25, 0x63, 0xeb)), markup);
        let (rendered, supports) = jpeg.static_svg_for(Some(Rgb::new(0x25, 0x63, 0xeb)));
        assert!(!supports);
        assert_eq!(rendered, markup);
    }
}
