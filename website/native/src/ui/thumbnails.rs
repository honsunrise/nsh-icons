//! Unified, theme-aware SVG thumbnails with bounded LRU caching for all 267 icon sets.
//!
//! Cached thumbnails return in O(1) without touching chunk storage or subscribing
//! to chunk fetch revisions. Cold thumbnails decode directly from hot decompressed
//! Zstd chunks and proactively prefetch the next sequential payload chunk for smooth scrolling.

use std::collections::HashMap;

use nsh_core::element::ImageSrc;

use crate::{
    model::{Item, KubaiLineVariant, KubaiVariant, PreviewStyle},
    store::{CollectionKind, StoreSignals},
};
use nsh_icons_kubai::line::{LineCap, LineShape};

const MAX_THUMBNAILS: usize = 2048;
const EVICT_BATCH: usize = 512;
const EMPTY_SVG_URI: &str =
    "data:image/svg+xml,%3Csvg%20xmlns%3D%27http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%27%2F%3E";

#[derive(Clone, PartialEq)]
pub struct Thumbnail {
    pub source: ImageSrc,
    pub fixed_paint: bool,
    pub white_paint: bool,
    pub supersample: bool,
    pub ready: bool,
}

impl Thumbnail {
    pub fn pending() -> Self {
        Self {
            source: ImageSrc::from(EMPTY_SVG_URI),
            fixed_paint: false,
            white_paint: false,
            supersample: false,
            ready: false,
        }
    }
}

type CacheKey = (Item, [u8; 3], bool, u64);

#[derive(Default)]
pub struct Thumbnails {
    sources: HashMap<CacheKey, (Thumbnail, u64)>,
    tick: u64,
}

fn pack_line_key(variant: KubaiLineVariant, shape: LineShape) -> u64 {
    let shape = shape.normalized();
    let v = match variant {
        KubaiLineVariant::Outline => 0u64,
        KubaiLineVariant::LineDuo => 1u64,
        KubaiLineVariant::Fill => 2u64,
        KubaiLineVariant::SolidTint => 3u64,
    };
    let q = |x: f32| (x * 1000.0).round() as u64;
    let cap = u64::from(shape.cap == LineCap::Flat);
    v | (cap << 2) | (q(shape.corner) << 4) | (q(shape.smooth) << 16) | (q(shape.space) << 28)
}

impl Thumbnails {
    fn key(
        item: Item,
        ink: [u8; 3],
        dark_mode: bool,
        kubai_variant: KubaiVariant,
        line_variant: KubaiLineVariant,
        line_shape: LineShape,
    ) -> CacheKey {
        let kind = item.library.kind();
        let uses_ink = matches!(kind, CollectionKind::KubaiLine | CollectionKind::Publisher);
        let lkey = match kind {
            CollectionKind::KubaiLayered => u64::from(kubai_variant == KubaiVariant::Soft),
            CollectionKind::KubaiLine => pack_line_key(line_variant, line_shape),
            CollectionKind::KubaiDuotone | CollectionKind::Publisher => 0,
        };
        (item, if uses_ink { ink } else { [0; 3] }, dark_mode, lkey)
    }

    pub fn get_cached(
        &mut self,
        item: Item,
        ink: [u8; 3],
        dark_mode: bool,
        kubai_variant: KubaiVariant,
        line_variant: KubaiLineVariant,
        line_shape: LineShape,
    ) -> Option<Thumbnail> {
        let key = Self::key(
            item,
            ink,
            dark_mode,
            kubai_variant,
            line_variant,
            line_shape,
        );
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        let entry = self.sources.get_mut(&key)?;
        entry.1 = tick;
        Some(entry.0.clone())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_or_fetch(
        &mut self,
        store: StoreSignals,
        item: Item,
        ink: [u8; 3],
        dark_mode: bool,
        kubai_variant: KubaiVariant,
        line_variant: KubaiLineVariant,
        line_shape: LineShape,
    ) -> Thumbnail {
        if let Some(cached) = self.get_cached(
            item,
            ink,
            dark_mode,
            kubai_variant,
            line_variant,
            line_shape,
        ) {
            return cached;
        }
        let style =
            PreviewStyle::grid_with_styles(ink, dark_mode, kubai_variant, line_variant, line_shape);
        let Some((markup, supports_color)) = item.render_static(store, style) else {
            return Thumbnail::pending();
        };
        if let Some(chunk_id) = item.chunk_id() {
            store.prefetch_next_chunk(item.library.0, chunk_id);
        }
        let fixed_paint = item.library.kind() == CollectionKind::Publisher && !supports_color;
        let white_paint = fixed_paint && item.is_white_only(store);
        let thumb = Thumbnail {
            source: nsh_icons_core::svg_image_src(&markup),
            fixed_paint,
            white_paint,
            supersample: nsh_icons_core::needs_raster_supersample(&markup),
            ready: true,
        };
        self.insert(
            Self::key(
                item,
                ink,
                dark_mode,
                kubai_variant,
                line_variant,
                line_shape,
            ),
            thumb.clone(),
        );
        thumb
    }

    fn insert(&mut self, key: CacheKey, thumb: Thumbnail) {
        if self.sources.len() >= MAX_THUMBNAILS {
            self.evict_oldest(EVICT_BATCH);
        }
        self.tick = self.tick.wrapping_add(1);
        self.sources.insert(key, (thumb, self.tick));
    }

    fn evict_oldest(&mut self, count: usize) {
        if self.sources.len() <= count {
            self.sources.clear();
            return;
        }
        let mut by_age: Vec<(u64, CacheKey)> = self
            .sources
            .iter()
            .map(|(k, (_, last_used))| (*last_used, *k))
            .collect();
        by_age.select_nth_unstable_by_key(count, |(ts, _)| *ts);
        for &(_, key) in &by_age[..count] {
            self.sources.remove(&key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Library;

    #[test]
    fn lru_eviction_preserves_recently_touched_thumbnails() {
        let mut cache = Thumbnails::default();
        let lucide = Library::default_library();
        let hot = Item {
            library: lucide,
            index: 0,
        };
        let dummy = Thumbnail {
            source: ImageSrc::from("data:image/svg+xml,<svg/>"),
            fixed_paint: false,
            white_paint: false,
            supersample: false,
            ready: true,
        };
        cache.insert(
            Thumbnails::key(
                hot,
                [0; 3],
                false,
                KubaiVariant::Color,
                KubaiLineVariant::Outline,
                LineShape::ROUND,
            ),
            dummy.clone(),
        );
        for idx in 1..MAX_THUMBNAILS as u32 {
            cache.insert(
                Thumbnails::key(
                    Item {
                        library: lucide,
                        index: idx,
                    },
                    [0; 3],
                    false,
                    KubaiVariant::Color,
                    KubaiLineVariant::Outline,
                    LineShape::ROUND,
                ),
                dummy.clone(),
            );
        }
        // Touch index 0 right before triggering eviction so it survives.
        assert!(
            cache
                .get_cached(
                    hot,
                    [0; 3],
                    false,
                    KubaiVariant::Color,
                    KubaiLineVariant::Outline,
                    LineShape::ROUND
                )
                .is_some()
        );
        cache.insert(
            Thumbnails::key(
                Item {
                    library: lucide,
                    index: MAX_THUMBNAILS as u32,
                },
                [0; 3],
                false,
                KubaiVariant::Color,
                KubaiLineVariant::Outline,
                LineShape::ROUND,
            ),
            dummy,
        );
        assert!(
            cache
                .get_cached(
                    hot,
                    [0; 3],
                    false,
                    KubaiVariant::Color,
                    KubaiLineVariant::Outline,
                    LineShape::ROUND
                )
                .is_some()
        );
        assert_eq!(cache.sources.len(), MAX_THUMBNAILS - EVICT_BATCH + 1);
    }
}
