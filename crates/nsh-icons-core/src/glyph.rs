//! `Glyph`: a compile-time tree-shakeable icon backed by an SVG `data:` URI.
//!
//! Inspired by `nsh-icon`'s zero-overhead constant pattern: each icon in a typed
//! set can be exposed as a `pub const` `Glyph` holding its upstream name and
//! compact `data:image/svg+xml,...` URI. Constants no code references are left
//! out of the compiled binary by dead-code elimination.

#[cfg(feature = "nsh")]
use nsh_core::element::{ImageSrc, IntoReactive, Reactive, SharedString};

/// A compile-time icon value holding its upstream name and SVG `data:` URI.
///
/// ```
/// use nsh_icons_core::Glyph;
///
/// const DOT: Glyph = Glyph::new(
///     "dot",
///     "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='currentColor'%3E%3Ccircle cx='12' cy='12' r='4'/%3E%3C/svg%3E",
/// );
/// assert_eq!(DOT.name(), "dot");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Glyph {
    name: &'static str,
    data_uri: &'static str,
}

impl Glyph {
    /// Creates a compile-time icon from its upstream name and `data:image/svg+xml` URI.
    pub const fn new(name: &'static str, data_uri: &'static str) -> Self {
        Self { name, data_uri }
    }

    /// The icon's upstream kebab-case name (for example `"chevron-down"`).
    pub const fn name(self) -> &'static str {
        self.name
    }

    /// The icon's SVG document as a compact `data:image/svg+xml` URI.
    pub const fn data_uri(self) -> &'static str {
        self.data_uri
    }

    /// Its borrowed NSH [`ImageSrc`], without copying the URI string.
    #[cfg(feature = "nsh")]
    pub fn src(self) -> ImageSrc {
        ImageSrc::from(self.data_uri)
    }

    /// Its NSH [`ImageSrc`] with every `stroke-width` replaced by `width`.
    ///
    /// Returns the original [`Self::src`] when `width` is not a positive finite
    /// number, matches the existing width, or the SVG has no `stroke-width`.
    #[cfg(feature = "nsh")]
    pub fn src_with_stroke_width(self, width: f32) -> ImageSrc {
        match with_stroke_width(self.data_uri, width) {
            Some(uri) => ImageSrc::from(uri),
            None => self.src(),
        }
    }
}

/// Replaces every `stroke-width='...'`, `stroke-width="..."` or URL-encoded
/// `stroke-width=%22...%22` attribute in `uri` with `width`.
///
/// Returns `None` when `width` is not positive/finite, no attribute exists, or
/// every occurrence already has that value.
#[allow(dead_code)]
pub(crate) fn with_stroke_width(uri: &str, width: f32) -> Option<String> {
    if !(width.is_finite() && width > 0.0) {
        return None;
    }
    let mut tail = uri;
    let mut copied = 0;
    let mut out = None;
    let mut formatted = None;
    while let Some((_, after)) = tail.split_once("stroke-width=") {
        let Some(quote) = ["'", "\"", "%22", "%27"].into_iter().find(|q| after.starts_with(q)) else {
            tail = after;
            continue;
        };
        let (value, rest) = after[quote.len()..].split_once(quote)?;
        let replacement = formatted.get_or_insert_with(|| width.to_string());
        if value != replacement.as_str() {
            let start = uri.len() - after.len() + quote.len();
            let buf = out.get_or_insert_with(|| String::with_capacity(uri.len()));
            buf.push_str(&uri[copied..start]);
            buf.push_str(replacement);
            copied = start + value.len();
        }
        tail = rest;
    }
    let mut out = out?;
    out.push_str(&uri[copied..]);
    Some(out)
}

#[cfg(feature = "nsh")]
impl From<Glyph> for SharedString {
    fn from(glyph: Glyph) -> Self {
        SharedString::from(glyph.data_uri)
    }
}

#[cfg(feature = "nsh")]
impl IntoReactive<ImageSrc> for Glyph {
    fn into_reactive(self) -> Reactive<ImageSrc> {
        Reactive::Static(self.src())
    }
}

#[cfg(test)]
mod tests {
    use super::with_stroke_width;

    #[test]
    fn stroke_width_replaces_single_and_double_quoted_attributes() {
        let single = "data:image/svg+xml,%3Csvg stroke-width='2'%3E%3Cpath stroke-width='2'/%3E%3C/svg%3E";
        assert_eq!(
            with_stroke_width(single, 1.5).as_deref(),
            Some("data:image/svg+xml,%3Csvg stroke-width='1.5'%3E%3Cpath stroke-width='1.5'/%3E%3C/svg%3E"),
        );
        assert_eq!(with_stroke_width(single, 2.0), None);
        assert_eq!(with_stroke_width(single, f32::NAN), None);
        assert_eq!(with_stroke_width(single, 0.0), None);

        let encoded = "data:image/svg+xml,%3Csvg stroke-width=%222%22%3E%3C/svg%3E";
        assert_eq!(
            with_stroke_width(encoded, 1.75).as_deref(),
            Some("data:image/svg+xml,%3Csvg stroke-width=%221.75%22%3E%3C/svg%3E"),
        );

        let mixed = "<svg stroke-width='2'><g stroke-width=\"1\"><path stroke-width=%222%22/><path stroke-width=%273%27/></g></svg>";
        assert_eq!(with_stroke_width(mixed, 2.0).as_deref(), Some(
            "<svg stroke-width='2'><g stroke-width=\"2\"><path stroke-width=%222%22/><path stroke-width=%272%27/></g></svg>"
        ));
    }
}
