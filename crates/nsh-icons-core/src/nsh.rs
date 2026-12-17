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
    let markup = crate::svg::normalize_monochrome(&raw).unwrap_or(raw);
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

/// Renders a collection icon's static pose at `size` points, automatically using
/// NSH's `image` (`resvg`) path when the SVG contains `<filter>` or `<mask>` and
/// pure vector `svg` otherwise.
pub fn render_icon(icon: Icon, color: Option<Rgb>, size: f32) -> AnyElement {
    let markup = match color {
        Some(rgb) => icon.static_svg_with(rgb),
        None => {
            let raw = icon.static_svg();
            crate::svg::normalize_monochrome(&raw).unwrap_or(raw)
        }
    };
    let src = svg_image_src(&markup);
    if crate::svg::needs_raster_supersample(&markup) {
        image(src)
            .size(px(size))
            .flex_shrink_0()
            .object_fit(nsh_core::ResizeMode::Contain)
            .fade_duration(0.0)
            .accessibility_elements_hidden(true)
            .into_element()
    } else {
        svg(src)
            .size(px(size))
            .flex_shrink_0()
            .accessibility_elements_hidden(true)
            .into_element()
    }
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
}
