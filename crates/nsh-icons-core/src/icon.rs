//! Icon values, AOT `VA01` decoding, Stage 2 rasterization, and SVG emission.

use std::{
    fmt,
    hash::{Hash, Hasher},
    io::Read,
};

use flate2::read::ZlibDecoder;
use vecanim_ir::{AnimationSpec, AssetFlags as IconFlags, CompiledAsset as CompiledIcon, IrPayload, Rgb};

use crate::{
    Collection,
    render::{RenderOptions, emit_compiled_svg, rasterize_compiled_rgba, replace_current_color_fast},
    svg_lite,
};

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

    /// Decodes the icon's AOT-compiled `VA01` payload.
    ///
    /// For AOT-compiled collections this decompresses and decodes `VA01` directly
    /// with zero XML/CSS/SMIL parsing. For legacy raw-SVG payloads, enables
    /// seamless fallback (compiling via `nsh-icons-compiler` when the `compiler`
    /// feature is active, or wrapping as `IrPayload::BakedFrames` otherwise).
    pub fn compiled(self) -> CompiledIcon {
        let raw_bytes = decompress_bytes(self.collection.compressed(self.index as usize, false));
        if CompiledIcon::is_va01(&raw_bytes) {
            let mut icon = CompiledIcon::decode(&raw_bytes)
                .expect("generated icon data is a valid VA01 payload");
            if self.is_no_derivatives() {
                icon.flags.insert(IconFlags::NO_DERIVATIVES);
            }
            return icon;
        }

        // Legacy raw SVG fallback (for custom uncompiled collections or tests).
        let raw_svg = String::from_utf8(raw_bytes)
            .expect("legacy icon payload must be valid UTF-8 SVG");
        let static_hint = if self.collection.is_animated(self.index as usize) {
            let static_bytes =
                decompress_bytes(self.collection.compressed(self.index as usize, true));
            if CompiledIcon::is_va01(&static_bytes) {
                None
            } else {
                String::from_utf8(static_bytes).ok()
            }
        } else {
            None
        };

        #[cfg(feature = "compiler")]
        {
            let opts = vecanim_compiler::CompileOptions {
                no_derivatives: self.is_no_derivatives(),
                prefer_vector: true,
            };
            if let Ok(compiled) = vecanim_compiler::compile_svg_with_static(
                &raw_svg,
                static_hint.as_deref(),
                opts,
            ) {
                return compiled;
            }
        }

        let mut flags = IconFlags::default();
        if self.is_no_derivatives() {
            flags.insert(IconFlags::NO_DERIVATIVES);
        } else if raw_svg
            .as_bytes()
            .windows(12)
            .any(|w| w.eq_ignore_ascii_case(b"currentcolor"))
        {
            flags.insert(IconFlags::SUPPORTS_COLOR);
            flags.insert(IconFlags::PURE_CURRENT_COLOR);
        }
        let chosen_static = static_hint.unwrap_or(raw_svg);
        let static_svg = if self.is_no_derivatives() {
            chosen_static
        } else {
            svg_lite::ensure_view_box(&chosen_static)
        };
        if svg_lite::needs_raster_supersample(&static_svg) {
            flags.insert(IconFlags::NEEDS_RASTER);
        }
        // Without the `compiler` feature, legacy raw SVG collections cannot be compiled into
        // animation tracks or frames at runtime; leave `IconFlags::ANIMATED` unset so `is_animated`
        // remains consistent with `anim: None` and empty `anim_frames`.
        CompiledIcon {
            flags,
            view_box: [0.0, 0.0, 24.0, 24.0],
            width: None,
            height: None,
            anim: None,
            payload: IrPayload::BakedFrames {
                static_svg,
                anim_frames: Vec::new(),
            },
        }
    }

    /// Evaluates and rasterizes the icon's static pose directly into a straight RGBA8 pixel
    /// buffer of `px_size × px_size` pixels using Stage 2 `tiny-skia` rendering.
    ///
    /// Returns `None` for `BakedFrames` fallback icons or when `px_size == 0`.
    pub fn rasterize_rgba(
        self,
        px_size: u32,
        color: Option<Rgb>,
        stroke_width: Option<f32>,
    ) -> Option<Vec<u8>> {
        let compiled = self.compiled();
        rasterize_compiled_rgba(
            &compiled,
            px_size,
            RenderOptions {
                time_ms: None,
                time_secs: None,
                color,
                stroke_width,
                apply_bleed: false,
                white_tint_mask: false,
            },
        )
    }

    /// A canonical SVG document for this icon.
    ///
    /// For AOT-compiled `VA01` collections this emits clean standalone SVG directly from the
    /// compiled vector scene (or verbatim artwork for `NoDerivatives` icons). For legacy raw
    /// SVG collections this returns the decompressed document.
    pub fn svg(self) -> String {
        let raw_bytes = decompress_bytes(self.collection.compressed(self.index as usize, false));
        if CompiledIcon::is_va01(&raw_bytes) {
            let compiled = CompiledIcon::decode(&raw_bytes)
                .expect("generated icon data is a valid VA01 payload");
            return emit_compiled_svg(&compiled, RenderOptions::default());
        }
        String::from_utf8(raw_bytes).expect("legacy icon payload is valid UTF-8")
    }

    /// [`Icon::svg`] recolored with `color` when the icon accepts color tinting and its
    /// license permits derivatives.
    pub fn svg_with(self, color: Rgb) -> String {
        if self.is_no_derivatives() {
            return self.svg();
        }
        let raw_bytes = decompress_bytes(self.collection.compressed(self.index as usize, false));
        if CompiledIcon::is_va01(&raw_bytes) {
            let compiled = CompiledIcon::decode(&raw_bytes)
                .expect("generated icon data is a valid VA01 payload");
            if !compiled.supports_color() {
                return emit_compiled_svg(&compiled, RenderOptions::default());
            }
            return emit_compiled_svg(
                &compiled,
                RenderOptions {
                    color: Some(color),
                    ..RenderOptions::default()
                },
            );
        }
        let raw = String::from_utf8(raw_bytes).expect("legacy icon payload is valid UTF-8");
        #[cfg(feature = "compiler")]
        {
            vecanim_compiler::svg::recolor_adaptive(&raw, color)
        }
        #[cfg(not(feature = "compiler"))]
        {
            replace_current_color_fast(&raw, color)
        }
    }

    /// A standalone static SVG representing the icon's resting still pose.
    pub fn static_svg(self) -> String {
        let bytes = decompress_bytes(self.collection.compressed(self.index as usize, true));
        if CompiledIcon::is_va01(&bytes) {
            let compiled = CompiledIcon::decode(&bytes)
                .expect("generated icon data is a valid VA01 payload");
            return emit_compiled_svg(&compiled, RenderOptions::default());
        }
        let raw = String::from_utf8(bytes).expect("legacy icon payload is valid UTF-8");
        if self.is_no_derivatives() {
            raw
        } else {
            svg_lite::ensure_view_box(&raw)
        }
    }

    /// [`Icon::static_svg`] recolored with `color` when the icon accepts color tinting
    /// and its license permits derivatives.
    pub fn static_svg_with(self, color: Rgb) -> String {
        let compiled = self.compiled();
        let eff_color = if compiled.supports_color() {
            Some(color)
        } else {
            None
        };
        emit_compiled_svg(
            &compiled,
            RenderOptions {
                color: eff_color,
                ..RenderOptions::default()
            },
        )
    }

    /// The static SVG and whether it accepts color tinting, decoded once.
    pub fn static_svg_for(self, color: Option<Rgb>) -> (String, bool) {
        let compiled = self.compiled();
        let supports_color = compiled.supports_color();
        let eff_color = if supports_color { color } else { None };
        let markup = emit_compiled_svg(
            &compiled,
            RenderOptions {
                color: eff_color,
                ..RenderOptions::default()
            },
        );
        (markup, supports_color)
    }

    /// Whether the icon accepts adaptive color tinting.
    pub fn supports_color(self) -> bool {
        if self.is_no_derivatives() {
            return false;
        }
        self.compiled().supports_color()
    }

    /// Whether every visible paint in the icon is opaque white.
    pub fn is_white_only(self) -> bool {
        self.compiled().is_white_only()
    }

    /// Whether this icon requires raster compositing (`<mask>`, `<filter>`, etc.).
    pub fn needs_raster(self) -> bool {
        self.compiled().needs_raster()
    }

    /// Whether this icon is covered by a no-derivatives (`*-ND-*`) license
    /// that forbids recoloring, monochrome normalization, and stroke edits.
    pub fn is_no_derivatives(self) -> bool {
        self.collection.is_no_derivatives(self.index as usize)
    }

    /// Whether the icon contains playable animation tracks or baked animation frames.
    pub fn is_animated(self) -> bool {
        if !self.collection.is_animated(self.index as usize) {
            return false;
        }
        #[cfg(feature = "compiler")]
        {
            true
        }
        #[cfg(not(feature = "compiler"))]
        {
            self.compiled().is_animated()
        }
    }

    /// Returns the precomputed playback specification for an animated icon, or `None` when static.
    pub fn animation_spec(self) -> Option<AnimationSpec> {
        if !self.is_animated() {
            return None;
        }
        self.compiled().animation_spec()
    }

    /// Samples `frame_count` standalone static SVG frames across the icon's animation cycle.
    pub fn sample_frames(self, frame_count: usize, color: Option<Rgb>) -> Vec<String> {
        let compiled = self.compiled();
        let eff_color = if compiled.supports_color() {
            color
        } else {
            None
        };
        let count = frame_count.max(1);
        let Some(anim) = compiled.anim else {
            let static_doc = emit_compiled_svg(
                &compiled,
                RenderOptions {
                    color: eff_color,
                    ..RenderOptions::default()
                },
            );
            return vec![static_doc; count];
        };
        if count == 1 {
            return vec![emit_compiled_svg(
                &compiled,
                RenderOptions {
                    time_secs: Some(anim.sample_time_for_frame(0, 2)),
                    color: eff_color,
                    apply_bleed: true,
                    ..RenderOptions::default()
                },
            )];
        }
        (0..count)
            .map(|i| {
                let t = anim.sample_time_for_frame(i, count);
                emit_compiled_svg(
                    &compiled,
                    RenderOptions {
                        time_secs: Some(t),
                        color: eff_color,
                        apply_bleed: true,
                        ..RenderOptions::default()
                    },
                )
            })
            .collect()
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

fn decompress_bytes(bytes: &[u8]) -> Vec<u8> {
    let mut decoder = ZlibDecoder::new(bytes);
    let mut buf = Vec::with_capacity(bytes.len().saturating_mul(3));
    decoder
        .read_to_end(&mut buf)
        .expect("generated icon data is a valid zlib-compressed payload");
    buf
}

#[allow(dead_code)]
pub(crate) fn recolor_markup_fast(markup: &str, color: Rgb) -> String {
    replace_current_color_fast(markup, color)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::{Compression, write::ZlibEncoder};

    use super::*;
    use crate::collection::CollectionMeta;

    fn compress(bytes: &[u8]) -> Vec<u8> {
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(bytes).unwrap();
        enc.finish().unwrap()
    }

    #[test]
    fn legacy_animated_svg_with_recolors_raw_animation_markup() {
        let raw_anim = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8" fill="currentColor"><animate attributeName="opacity" values="1;0;1" dur="1s" repeatCount="indefinite"/></circle></svg>"##;
        let raw_still = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8" fill="currentColor"/></svg>"##;
        let names: &'static [u8] = b"pulse";
        let c_anim = compress(raw_anim);
        let c_still = compress(raw_still);

        let mut payload = Vec::new();
        let raw_off = payload.len() as u32;
        payload.extend_from_slice(&c_anim);
        let still_off = payload.len() as u32;
        payload.extend_from_slice(&c_still);

        let mut index = Vec::with_capacity(24);
        index.extend_from_slice(&0u32.to_le_bytes()); // name_offset
        index.extend_from_slice(&(names.len() as u16).to_le_bytes()); // name_len
        index.extend_from_slice(&0u16.to_le_bytes()); // category_set
        index.extend_from_slice(&raw_off.to_le_bytes());
        index.extend_from_slice(&(c_anim.len() as u32).to_le_bytes());
        index.extend_from_slice(&still_off.to_le_bytes());
        index.extend_from_slice(&(c_still.len() as u32).to_le_bytes());

        const META: CollectionMeta = CollectionMeta {
            prefix: "legacy-test",
            name: "Legacy Test",
            author: "Test",
            license: "MIT",
            license_url: "",
            source: "",
            license_file: "",
            palette: false,
            category: "General",
            tags: &[],
            version: "",
        };
        const EMPTY_CATS: &[&[&str]] = &[&[]];

        let col: &'static Collection = Box::leak(Box::new(Collection::new(
            META,
            EMPTY_CATS,
            Box::leak(index.into_boxed_slice()),
            names,
            Box::leak(payload.into_boxed_slice()),
        )));
        let icon = Icon::new(col, 0);
        let recolored = icon.svg_with(Rgb::new(0x11, 0x22, 0x33));
        assert!(
            recolored.contains("<animate"),
            "legacy animated svg_with must preserve <animate>: {recolored}"
        );
        assert!(recolored.contains("#112233"));

        #[cfg(not(feature = "compiler"))]
        {
            assert!(!icon.is_animated());
            let compiled = icon.compiled();
            assert!(!compiled.is_animated());
            assert!(compiled.animation_spec().is_none());
        }
        #[cfg(feature = "compiler")]
        {
            // Legacy monochrome SVG without `currentColor` must still recolor adaptively.
            let raw_mono = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8" fill="#000"><animate attributeName="opacity" values="1;0;1" dur="1s" repeatCount="indefinite"/></circle></svg>"##;
            let c_mono = compress(raw_mono);
            let mut idx2 = Vec::with_capacity(24);
            idx2.extend_from_slice(&0u32.to_le_bytes());
            idx2.extend_from_slice(&(names.len() as u16).to_le_bytes());
            idx2.extend_from_slice(&0u16.to_le_bytes());
            idx2.extend_from_slice(&0u32.to_le_bytes());
            idx2.extend_from_slice(&(c_mono.len() as u32).to_le_bytes());
            idx2.extend_from_slice(&0u32.to_le_bytes());
            idx2.extend_from_slice(&0u32.to_le_bytes());
            let col2: &'static Collection = Box::leak(Box::new(Collection::new(
                META,
                EMPTY_CATS,
                Box::leak(idx2.into_boxed_slice()),
                names,
                Box::leak(c_mono.into_boxed_slice()),
            )));
            let out2 = Icon::new(col2, 0).svg_with(Rgb::new(0xaa, 0xbb, 0xcc));
            assert!(out2.contains("<animate"));
            assert!(out2.contains("#aabbcc"));
        }
    }
}
