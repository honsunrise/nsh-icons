//! Icon values, rendering and identity.

use std::{
    fmt,
    hash::{Hash, Hasher},
    io::Read,
};

use flate2::read::ZlibDecoder;

use crate::{Collection, Rgb, svg::recolor_adaptive};

/// One icon or alias in a [`Collection`].
///
/// Values are small: a reference to the collection and a record index. Copies
/// compare equal, and hash identically, when they denote the same icon.
pub struct Icon {
    collection: &'static Collection,
    index: u32,
}

impl Icon {
    pub(crate) const fn new(collection: &'static Collection, index: usize) -> Self {
        Self {
            collection,
            index: index as u32,
        }
    }

    /// The collection this icon belongs to.
    ///
    /// For a collection assembled from sharded data packages this is the part
    /// that stores the icon; its prefix and metadata match the merged
    /// collection.
    pub const fn collection(self) -> &'static Collection {
        self.collection
    }

    /// The exact publisher catalog name, including authored aliases.
    pub fn name(self) -> &'static str {
        self.collection.name(self.index as usize)
    }

    /// The complete upstream SVG document, as generated.
    ///
    /// Animated sets keep their `<animate>` elements and CSS; the document is
    /// otherwise unchanged. Use [`Icon::static_svg`] for a native-friendly
    /// still pose.
    pub fn svg(self) -> String {
        decompress(self.collection.compressed(self.index as usize, false))
    }

    /// The complete SVG document recolored with `color`.
    ///
    /// Replaces `currentColor` when present, or adapts single-ink monochrome
    /// artwork (implicit black or hardcoded monochrome ink) while preserving
    /// intrinsic multi-color palettes, gradients, dimensions, and assets under
    /// no-derivatives (`*-ND-*`) licenses.
    pub fn svg_with(self, color: Rgb) -> String {
        let raw = self.svg();
        if self.is_no_derivatives() {
            return raw;
        }
        recolor_adaptive(&raw, color)
    }

    /// A static SVG for renderers that do not run SVG animation.
    ///
    /// For animated sets this is the document with SMIL animations removed and
    /// their targets set to a visible representative state (for example a
    /// `0;1;0` opacity loop becomes `1`, a drawing reveal becomes fully drawn,
    /// and a `scale(0)` initial state becomes `scale(1)`). CSS animation rules
    /// are removed too, so the preview is not an empty initial state. When an
    /// upstream SVG declares numeric `width`/`height` without a `viewBox`, a
    /// matching `viewBox="0 0 <w> <h>"` is inserted so renderers scale cleanly
    /// to arbitrary sizes; documents that already carry a `viewBox` stay
    /// byte-identical to [`Icon::svg`].
    pub fn static_svg(self) -> String {
        let markup = decompress(self.collection.compressed(self.index as usize, true));
        crate::svg::ensure_view_box(&markup)
    }

    /// [`Icon::static_svg`] recolored with `color` when the icon uses
    /// `currentColor` or single-ink monochrome artwork and its license permits
    /// derivatives.
    pub fn static_svg_with(self, color: Rgb) -> String {
        let raw = self.static_svg();
        if self.is_no_derivatives() {
            return raw;
        }
        recolor_adaptive(&raw, color)
    }

    /// The static SVG and whether it accepts color tinting (via `currentColor`
    /// or single-ink monochrome normalization), decoded once. `color = None`
    /// preserves the authored paint.
    ///
    /// This is the allocation-conscious form for callers that need both the
    /// rendered markup and the colour capability; calling
    /// [`Icon::static_svg_with`] and [`Icon::supports_color`] separately
    /// decompresses the same record twice.
    pub fn static_svg_for(self, color: Option<Rgb>) -> (String, bool) {
        let markup = self.static_svg();
        if self.is_no_derivatives() {
            return (markup, false);
        }
        let supports_color = crate::svg::supports_color_adaptive(&markup);
        let markup = match (supports_color, color) {
            (true, Some(color)) => crate::svg::recolor_adaptive(&markup, color),
            _ => markup,
        };
        (markup, supports_color)
    }

    /// Whether the native static SVG accepts color tinting (either via
    /// `currentColor` or single-ink monochrome normalization).
    ///
    /// False means [`Icon::static_svg_with`] leaves this artwork's colours
    /// unchanged. This decodes the static SVG, so cache the result for a
    /// selected icon.
    pub fn supports_color(self) -> bool {
        if self.is_no_derivatives() {
            return false;
        }
        crate::svg::supports_color_adaptive(&self.static_svg())
    }

    /// Whether this icon is covered by a no-derivatives (`*-ND-*`) license
    /// that forbids recoloring, monochrome normalization, and stroke edits.
    pub fn is_no_derivatives(self) -> bool {
        self.collection.is_no_derivatives(self.index as usize)
    }

    /// Whether the upstream SVG contains SMIL or CSS animations.
    pub fn is_animated(self) -> bool {
        self.collection.is_animated(self.index as usize)
    }

    /// Returns the inferred playback specification for an animated icon, or `None` when static.
    pub fn animation_spec(self) -> Option<crate::animation::AnimationSpec> {
        if !self.is_animated() {
            return None;
        }
        crate::svg_anim::inspect_svg_animation(&self.svg())
    }

    /// Samples `frame_count` standalone static SVG frames across the icon's animation cycle.
    pub fn sample_frames(self, frame_count: usize, color: Option<Rgb>) -> Vec<String> {
        let color = if self.is_no_derivatives() { None } else { color };
        if !self.is_animated() {
            let markup = match color {
                Some(rgb) => self.static_svg_with(rgb),
                None => self.static_svg(),
            };
            return vec![markup; frame_count.max(1)];
        }
        crate::svg_anim::sample_svg_frames(&self.svg(), frame_count, color)
    }

    /// Every upstream category this icon belongs to, in sorted order.
    ///
    /// The slice is empty for sets without category metadata.
    pub fn categories(self) -> &'static [&'static str] {
        self.collection.categories(self.index as usize)
    }

    /// The first category, or the collection's category when there is none.
    pub fn category(self) -> &'static str {
        self.categories()
            .first()
            .copied()
            .unwrap_or(self.collection.category)
    }
}

impl Clone for Icon {
    fn clone(&self) -> Self {
        *self
    }
}

impl Copy for Icon {}

impl PartialEq for Icon {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.collection, other.collection) && self.index == other.index
    }
}

impl Eq for Icon {}

impl Hash for Icon {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.collection.prefix.hash(state);
        self.index.hash(state);
    }
}

impl fmt::Debug for Icon {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Icon")
            .field("collection", &self.collection.prefix)
            .field("name", &self.name())
            .finish()
    }
}

fn decompress(bytes: &[u8]) -> String {
    let mut decoder = ZlibDecoder::new(bytes);
    let mut markup = String::with_capacity(bytes.len().saturating_mul(3));
    decoder
        .read_to_string(&mut markup)
        .expect("generated icon data is a valid zlib-compressed UTF-8 SVG document");
    markup
}
