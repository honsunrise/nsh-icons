//! Interactive Standard Icons showcase: static (22 curated sets · 243 icons) and
//! animated (5 curated sets · 147 icons) live zero-code-change demo, side-by-side
//! comparison, and searchable intersection explorer.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use nsh_base::SliderValue;
use nsh_core::{element::ImageSrc, prelude::*};
use nsh_icons_core::{
    CompiledIcon, RenderOptions, Rgb as CoreRgb,
    animation::{
        AnimationSpec, PlaybackHooks, PlaybackMode, PlaybackOptions, RepeatMode,
        animated_compiled_with_hooks, animated_frames_with_hooks, scrub_compiled_reactive,
        scrub_frames_reactive,
    },
    emit_compiled_svg, needs_raster_supersample,
};
use nsh_icons_kubai::line::{LineCap, LinePreset, LineShape};
use nsh_icons_semantic::{
    AnimatedIconSet, AnimatedSemanticIcon, IconSet as SemanticSet, SemanticCategory, SemanticIcon,
};

use super::chrome_icons::Lucide;
use super::components as ui;
use crate::{
    clipboard::Outcome,
    i18n,
    model::{self, KubaiLineVariant, KubaiVariant, PreviewStyle, SnippetKind},
    search::ExpandedQuery,
    state::SiteState,
    store::{CollectionKind, SemanticPack},
    theme,
};

pub(super) fn hover_ms() -> f32 {
    if reduce_motion() {
        0.0
    } else {
        ui::motion::HOVER_MS
    }
}

pub(super) fn press_scale() -> f32 {
    if reduce_motion() { 1.0 } else { 0.97 }
}

fn line_shape_slider_value(shape: LineShape) -> f64 {
    shape.slider_point().map(f64::from).unwrap_or_else(|| {
        f64::from((1.0 - shape.corner) * 100.0)
            .round()
            .clamp(0.0, 100.0)
    })
}

fn current_ink() -> [u8; 3] {
    let rgb = color(theme::ink()).to_rgb();
    let byte = |ch: f32| (ch.clamp(0.0, 1.0) * 255.0).round() as u8;
    [byte(rgb.r), byte(rgb.g), byte(rgb.b)]
}

const MAX_SEMANTIC_GLYPHS: usize = 4096;
const SEMANTIC_FRAME_BUDGET: Duration = Duration::from_micros(3000);
const MAX_COLD_HEAVY_SEMANTIC_PER_FRAME: usize = 2;
const MAX_COLD_LIGHT_SEMANTIC_PER_FRAME: usize = 3;
const MAX_WARM_SEMANTIC_SWAPS_PER_FRAME: usize = 8;
const MAX_WARM_KUBAI_VARIANT_SEMANTIC_SWAPS_PER_FRAME: usize = 16;
const MAX_PLAY_ALL_MOUNTS_PER_FRAME: usize = 2;
const MAX_PLAY_ALL_UNMOUNTS_PER_FRAME: usize = 5;
const SEMANTIC_LAYER_PROMOTION_SAFETY_MS: u64 = 350;
const SEMANTIC_LAYER_PROMOTION_COLD_SETTLE_MS: u64 = 160;
const SEMANTIC_LAYER_PROMOTION_WARM_SETTLE_MS: u64 = 120;
const HOVER_INTENT_DELAY_MS: u64 = 45;
const EXPLORER_CARD_W: f32 = 112.0;
const EXPLORER_CARD_H: f32 = 86.0;
const EXPLORER_CARD_GAP: f32 = 8.0;
const EXPLORER_ROW_STRIDE: f32 = EXPLORER_CARD_H + EXPLORER_CARD_GAP;
const EXPLORER_POOL_ROWS: usize = 28;
const EXPLORER_DIRECT_LIMIT: usize = 48;

fn is_heavy_semantic_glyph(pack: &SemanticPack, index: usize) -> bool {
    matches!(
        pack.kind,
        CollectionKind::KubaiLine | CollectionKind::KubaiLayered
    ) || pack.raw_bytes(index).is_some_and(|raw| raw.len() > 2048)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FramePriority {
    High,
    Low,
}

#[derive(Clone)]
struct GlyphWake {
    owner: Owner,
    wake: Signal<u64>,
    queued_gen: Rc<Cell<u64>>,
}

impl GlyphWake {
    fn new(owner: Owner) -> Self {
        Self {
            owner,
            wake: signal(0u64),
            queued_gen: Rc::new(Cell::new(0u64)),
        }
    }
}

struct PendingSemanticGlyph {
    owner: Owner,
    wake: Signal<u64>,
    queued_gen: Rc<Cell<u64>>,
    is_warm: bool,
    is_heavy: bool,
}

#[derive(Clone)]
pub(super) struct SemanticFrameBudget {
    owner: Owner,
    state: SiteState,
    variant_switching: Signal<bool>,
    variant_switch_seq: Rc<Cell<u64>>,
    generation: Rc<Cell<u64>>,
    wave: Rc<Cell<u64>>,
    style_wave: Rc<Cell<u64>>,
    yield_first_frame: Rc<Cell<bool>>,
    had_cold_in_wave: Rc<Cell<bool>>,
    high_deferred: Rc<Cell<bool>>,
    frame_start: Rc<Cell<Option<nsh_core::time::Instant>>>,
    cold_count: Rc<Cell<usize>>,
    warm_count: Rc<Cell<usize>>,
    raf_armed: Rc<Cell<bool>>,
    high_queue: Rc<RefCell<VecDeque<PendingSemanticGlyph>>>,
    low_queue: Rc<RefCell<VecDeque<PendingSemanticGlyph>>>,
    play_all_entries: Rc<RefCell<Vec<(Owner, Signal<bool>)>>>,
    play_all_target: Rc<Cell<bool>>,
    play_all_raf: Rc<Cell<bool>>,
}

impl SemanticFrameBudget {
    pub(super) fn new(owner: Owner, state: SiteState) -> Self {
        Self {
            owner,
            state,
            variant_switching: signal(false),
            variant_switch_seq: Rc::new(Cell::new(0u64)),
            generation: Rc::new(Cell::new(1u64)),
            wave: Rc::new(Cell::new(u64::MAX)),
            style_wave: Rc::new(Cell::new(u64::MAX)),
            yield_first_frame: Rc::new(Cell::new(false)),
            had_cold_in_wave: Rc::new(Cell::new(false)),
            high_deferred: Rc::new(Cell::new(false)),
            frame_start: Rc::new(Cell::new(None)),
            cold_count: Rc::new(Cell::new(0)),
            warm_count: Rc::new(Cell::new(0)),
            raf_armed: Rc::new(Cell::new(false)),
            high_queue: Rc::new(RefCell::new(VecDeque::new())),
            low_queue: Rc::new(RefCell::new(VecDeque::new())),
            play_all_entries: Rc::new(RefCell::new(Vec::new())),
            play_all_target: Rc::new(Cell::new(false)),
            play_all_raf: Rc::new(Cell::new(false)),
        }
    }

    fn register_play_all_slot(&self, owner: Owner) -> Signal<bool> {
        let slot = owner.run(|| signal(false));
        let mut entries = self.play_all_entries.borrow_mut();
        entries.retain(|(o, _)| o.is_live());
        entries.push((owner, slot));
        drop(entries);
        if self.play_all_target.get() {
            self.arm_play_all_raf();
        }
        slot
    }

    fn set_play_all(&self, active: bool) {
        if self.play_all_target.replace(active) != active {
            self.arm_play_all_raf();
        }
    }

    fn arm_play_all_raf(&self) {
        if !self.play_all_raf.replace(true) {
            let budget = self.clone();
            self.owner.run(|| {
                request_animation_frame(move |_| {
                    budget.drain_play_all_frame();
                });
            });
        }
    }

    fn drain_play_all_frame(&self) {
        self.play_all_raf.set(false);
        let target = self.play_all_target.get();
        let cap = if target {
            MAX_PLAY_ALL_MOUNTS_PER_FRAME
        } else {
            MAX_PLAY_ALL_UNMOUNTS_PER_FRAME
        };
        let mut to_flip: Vec<Signal<bool>> = Vec::with_capacity(cap);
        let mut has_more = false;
        {
            let mut entries = self.play_all_entries.borrow_mut();
            entries.retain(|(o, _)| o.is_live());
            for (_, slot) in entries.iter() {
                if untracked(|| slot.try_get()) != Some(target) {
                    if to_flip.len() < cap {
                        to_flip.push(*slot);
                    } else {
                        has_more = true;
                        break;
                    }
                }
            }
        }
        if !to_flip.is_empty() {
            batch(|| {
                for slot in to_flip {
                    let _ = slot.try_set(target);
                }
            });
        }
        if has_more {
            self.arm_play_all_raf();
        }
    }

    fn yield_mount_stage(&self) {
        self.yield_first_frame.set(true);
        self.frame_start.set(None);
        self.cold_count.set(0);
        self.warm_count.set(0);
        self.high_deferred.set(false);
        self.arm_raf();
    }

    fn arm_layer_promotion(&self, settle_ms: u64) {
        if untracked(|| self.variant_switching.try_get()) != Some(true) {
            let _ = self.variant_switching.try_set(true);
        }
        let seq = self.variant_switch_seq.get().wrapping_add(1);
        self.variant_switch_seq.set(seq);
        let budget = self.clone();
        self.owner.run(|| {
            set_timeout(Duration::from_millis(settle_ms), move || {
                if budget.owner.is_live() && budget.variant_switch_seq.get() == seq {
                    let _ = budget.variant_switching.try_set(false);
                }
            });
        });
    }

    fn is_yielding_first_frame(&self) -> bool {
        self.yield_first_frame.get()
    }

    fn on_transition(&self, dark_mode: bool) {
        let (wave, promote_wave) = self.page_waves(dark_mode);
        let prev = self.wave.get();
        if prev == wave {
            return;
        }
        let prev_promote = self.style_wave.get();
        self.wave.set(wave);
        self.style_wave.set(promote_wave);
        let next_gen = self.generation.get().wrapping_add(1).max(1);
        self.generation.set(next_gen);
        self.high_queue.borrow_mut().clear();
        self.low_queue.borrow_mut().clear();
        self.frame_start.set(None);
        self.cold_count.set(0);
        self.warm_count.set(0);
        self.high_deferred.set(false);
        self.had_cold_in_wave.set(false);
        if prev != u64::MAX {
            self.yield_first_frame.set(true);
            // Promote SVG layers only for set/mode/style switches — not for single
            // Explorer icon clicks or full-page Dark/Light theme flips (where promoting
            // 130 layers on top of a document-wide repaint adds ~5-9ms style/paint cost).
            if prev_promote != promote_wave {
                self.arm_layer_promotion(SEMANTIC_LAYER_PROMOTION_SAFETY_MS);
            }
            self.arm_raf();
        }
    }

    fn page_waves(&self, dark_mode: bool) -> (u64, u64) {
        let animated = self.state.semantic_animated_mode.get_untracked();
        let static_set = self.state.semantic_set.get_untracked() as u64;
        let anim_set = self.state.semantic_animated_set.get_untracked() as u64;
        let selected = self.state.semantic_selected.get_untracked() as u64;
        let variant = match self.state.variant.get_untracked() {
            KubaiVariant::Color => 0u64,
            KubaiVariant::Soft => 1u64,
        };
        let line_variant = match self.state.line_variant.get_untracked() {
            KubaiLineVariant::Outline => 0u64,
            KubaiLineVariant::LineDuo => 1u64,
            KubaiLineVariant::Fill => 2u64,
            KubaiLineVariant::SolidTint => 3u64,
        };
        let shape = self.state.grid_line_shape.get_untracked().normalized();
        let q = |x: f32| (x * 1000.0).round() as u64;
        let cap = u64::from(shape.cap == LineCap::Flat);
        let style_bits = line_variant
            | (cap << 2)
            | (variant << 3)
            | (q(shape.corner) << 4)
            | (q(shape.smooth) << 16)
            | (q(shape.space) << 28);
        let mut promote_hash = 0xcbf2_9ce4_8422_2325_u64;
        for part in [u64::from(animated), static_set, anim_set, style_bits] {
            promote_hash ^= part;
            promote_hash = promote_hash.wrapping_mul(0x1000_0000_01b3);
        }
        let mut full_hash = (promote_hash ^ u64::from(dark_mode)).wrapping_mul(0x1000_0000_01b3);
        full_hash = (full_hash ^ selected).wrapping_mul(0x1000_0000_01b3);
        (full_hash, promote_hash)
    }

    fn sync_wave(&self, dark_mode: bool) {
        let (wave, _) = self.page_waves(dark_mode);
        if self.wave.get() != wave {
            self.on_transition(dark_mode);
        }
    }

    fn arm_raf(&self) {
        if !self.raf_armed.replace(true) {
            let budget = self.clone();
            self.owner.run(|| {
                request_animation_frame(move |_| {
                    budget.drain_frame();
                });
            });
        }
    }

    fn drain_frame(&self) {
        self.raf_armed.set(false);
        self.yield_first_frame.set(false);
        self.high_deferred.set(false);
        self.frame_start.set(None);
        self.cold_count.set(0);
        self.warm_count.set(0);

        let cur_gen = self.generation.get();
        let warm_cap = self.warm_cap();
        let mut to_wake: Vec<Signal<u64>> = Vec::with_capacity(warm_cap);
        let mut planned_cold = 0usize;
        let mut planned_warm = 0usize;
        let mut high_remaining = false;
        {
            let mut hq = self.high_queue.borrow_mut();
            while let Some(item) = hq.pop_front() {
                if !item.owner.is_live() || item.queued_gen.get() != cur_gen {
                    continue;
                }
                let max_cold = if item.is_heavy {
                    MAX_COLD_HEAVY_SEMANTIC_PER_FRAME
                } else {
                    MAX_COLD_LIGHT_SEMANTIC_PER_FRAME
                };
                let planned_cost = planned_cold * 3 + planned_warm;
                let fits = if item.is_warm {
                    planned_cost < warm_cap
                } else {
                    planned_cold < max_cold && (planned_cold == 0 || planned_cost < warm_cap)
                };
                if !fits {
                    hq.push_front(item);
                    high_remaining = true;
                    break;
                }
                item.queued_gen.set(0);
                if item.is_warm {
                    planned_warm += 1;
                } else {
                    planned_cold += 1;
                    self.had_cold_in_wave.set(true);
                }
                to_wake.push(item.wake);
            }
        }
        if !high_remaining {
            let mut lq = self.low_queue.borrow_mut();
            while let Some(item) = lq.pop_front() {
                if !item.owner.is_live() || item.queued_gen.get() != cur_gen {
                    continue;
                }
                let max_cold = if item.is_heavy {
                    MAX_COLD_HEAVY_SEMANTIC_PER_FRAME
                } else {
                    MAX_COLD_LIGHT_SEMANTIC_PER_FRAME
                };
                let planned_cost = planned_cold * 3 + planned_warm;
                let fits = if item.is_warm {
                    planned_cost < warm_cap
                } else {
                    planned_cold < max_cold && (planned_cold == 0 || planned_cost < warm_cap)
                };
                if !fits {
                    lq.push_front(item);
                    break;
                }
                item.queued_gen.set(0);
                if item.is_warm {
                    planned_warm += 1;
                } else {
                    planned_cold += 1;
                    self.had_cold_in_wave.set(true);
                }
                to_wake.push(item.wake);
            }
        }

        if !to_wake.is_empty() {
            batch(|| {
                for wake in to_wake {
                    if let Some(v) = untracked(|| wake.try_get()) {
                        let _ = wake.try_set(v.wrapping_add(1));
                    }
                }
            });
        }

        let remaining = !self.high_queue.borrow().is_empty() || !self.low_queue.borrow().is_empty();
        if remaining {
            if untracked(|| self.variant_switching.try_get()) == Some(true) {
                self.arm_layer_promotion(SEMANTIC_LAYER_PROMOTION_SAFETY_MS);
            }
            self.arm_raf();
        } else if untracked(|| self.variant_switching.try_get()) == Some(true) {
            let settle_ms = if self.had_cold_in_wave.get() {
                SEMANTIC_LAYER_PROMOTION_COLD_SETTLE_MS
            } else {
                SEMANTIC_LAYER_PROMOTION_WARM_SETTLE_MS
            };
            self.arm_layer_promotion(settle_ms);
        }
    }

    fn defer_glyph(
        &self,
        glyph: &GlyphWake,
        priority: FramePriority,
        is_warm: bool,
        is_heavy: bool,
    ) {
        if priority == FramePriority::High {
            self.high_deferred.set(true);
        }
        let _ = glyph.wake.get();
        let cur_gen = self.generation.get();
        if glyph.queued_gen.get() != cur_gen {
            glyph.queued_gen.set(cur_gen);
            let entry = PendingSemanticGlyph {
                owner: glyph.owner,
                wake: glyph.wake,
                queued_gen: Rc::clone(&glyph.queued_gen),
                is_warm,
                is_heavy,
            };
            match priority {
                FramePriority::High => self.high_queue.borrow_mut().push_back(entry),
                FramePriority::Low => self.low_queue.borrow_mut().push_back(entry),
            }
        }
        self.arm_raf();
    }

    fn dom_cost(&self) -> usize {
        self.cold_count.get() * 3 + self.warm_count.get()
    }

    fn warm_cap(&self) -> usize {
        if untracked(|| self.variant_switching.try_get()) == Some(true) {
            MAX_WARM_KUBAI_VARIANT_SEMANTIC_SWAPS_PER_FRAME
        } else {
            MAX_WARM_SEMANTIC_SWAPS_PER_FRAME
        }
    }

    fn budget_exceeded(&self) -> bool {
        self.frame_start.get().is_some_and(|t| {
            nsh_core::time::now().saturating_duration_since(t) >= SEMANTIC_FRAME_BUDGET
        })
    }

    fn claim_warm_swap(&self, glyph: &GlyphWake, dark_mode: bool, priority: FramePriority) -> bool {
        self.sync_wave(dark_mode);
        if self.yield_first_frame.get()
            || (priority == FramePriority::Low && self.high_deferred.get())
        {
            self.defer_glyph(glyph, priority, true, false);
            return false;
        }
        let cost = self.dom_cost();
        if cost >= self.warm_cap() || (cost > 0 && self.budget_exceeded()) {
            self.defer_glyph(glyph, priority, true, false);
            return false;
        }
        if self.frame_start.get().is_none() {
            self.frame_start.set(Some(nsh_core::time::now()));
        }
        self.warm_count.set(self.warm_count.get() + 1);
        true
    }

    fn claim_cold_slot(
        &self,
        glyph: &GlyphWake,
        dark_mode: bool,
        priority: FramePriority,
        is_heavy: bool,
    ) -> bool {
        self.sync_wave(dark_mode);
        if self.yield_first_frame.get()
            || (priority == FramePriority::Low && self.high_deferred.get())
        {
            self.defer_glyph(glyph, priority, false, is_heavy);
            return false;
        }
        let cold = self.cold_count.get();
        let max_cold = if is_heavy {
            MAX_COLD_HEAVY_SEMANTIC_PER_FRAME
        } else {
            MAX_COLD_LIGHT_SEMANTIC_PER_FRAME
        };
        if cold >= max_cold
            || (cold > 0 && (self.dom_cost() >= self.warm_cap() || self.budget_exceeded()))
        {
            self.defer_glyph(glyph, priority, false, is_heavy);
            return false;
        }
        if self.frame_start.get().is_none() {
            self.frame_start.set(Some(nsh_core::time::now()));
        }
        self.had_cold_in_wave.set(true);
        self.cold_count.set(cold + 1);
        true
    }
}

#[derive(Clone, Copy, Debug)]
struct SemanticRenderEnv {
    ink: [u8; 3],
    dark_mode: bool,
    kubai_variant: KubaiVariant,
    line_variant: KubaiLineVariant,
    line_shape: LineShape,
}

impl SemanticRenderEnv {
    fn for_static_set(state: SiteState, set: SemanticSet) -> Self {
        let dark_mode = dark();
        let ink = current_ink();
        let kubai_variant = if set == SemanticSet::Kubai {
            state.variant.get()
        } else {
            KubaiVariant::Color
        };
        let (line_variant, line_shape) = if set == SemanticSet::KubaiLine {
            (state.line_variant.get(), state.grid_line_shape.get())
        } else {
            (KubaiLineVariant::Outline, LineShape::ROUND)
        };
        Self {
            ink,
            dark_mode,
            kubai_variant,
            line_variant,
            line_shape,
        }
    }

    fn for_animated_set(state: SiteState, set: AnimatedIconSet) -> Self {
        let dark_mode = dark();
        let ink = current_ink();
        let kubai_variant = if set == AnimatedIconSet::Kubai {
            state.variant.get()
        } else {
            KubaiVariant::Color
        };
        let (line_variant, line_shape) = if set == AnimatedIconSet::KubaiLine {
            (state.line_variant.get(), state.grid_line_shape.get())
        } else {
            (KubaiLineVariant::Outline, LineShape::ROUND)
        };
        Self {
            ink,
            dark_mode,
            kubai_variant,
            line_variant,
            line_shape,
        }
    }

    fn preview_style(self) -> PreviewStyle {
        PreviewStyle {
            variant: self.kubai_variant,
            ..PreviewStyle::grid_with_line(
                self.ink,
                self.dark_mode,
                self.line_variant,
                self.line_shape,
            )
        }
    }

    fn style_key(self, kind: CollectionKind) -> u64 {
        match kind {
            CollectionKind::KubaiLayered => match self.kubai_variant {
                KubaiVariant::Color => 0,
                KubaiVariant::Soft => 1,
            },
            CollectionKind::KubaiLine => {
                let shape = self.line_shape.normalized();
                let v = match self.line_variant {
                    KubaiLineVariant::Outline => 0u64,
                    KubaiLineVariant::LineDuo => 1u64,
                    KubaiLineVariant::Fill => 2u64,
                    KubaiLineVariant::SolidTint => 3u64,
                };
                let q = |x: f32| (x * 1000.0).round() as u64;
                let cap = u64::from(shape.cap == LineCap::Flat);
                v | (cap << 2)
                    | (q(shape.corner) << 4)
                    | (q(shape.smooth) << 16)
                    | (q(shape.space) << 28)
            }
            CollectionKind::KubaiDuotone | CollectionKind::Publisher => 0,
        }
    }
}

type SemanticGlyphKey = (String, usize, [u8; 3], bool, u64);

#[derive(Default)]
pub(super) struct SemanticGlyphCache {
    entries: HashMap<SemanticGlyphKey, (ImageSrc, bool)>,
}

impl SemanticGlyphCache {
    fn cache_key(
        pack_key: &str,
        pack: &SemanticPack,
        index: usize,
        env: SemanticRenderEnv,
    ) -> SemanticGlyphKey {
        let uses_ink = matches!(
            pack.kind,
            CollectionKind::KubaiLine | CollectionKind::Publisher
        );
        (
            pack_key.to_owned(),
            index,
            if uses_ink { env.ink } else { [0; 3] },
            env.dark_mode,
            env.style_key(pack.kind),
        )
    }

    fn get_cached(
        &self,
        pack_key: &str,
        pack: &SemanticPack,
        index: usize,
        env: SemanticRenderEnv,
    ) -> Option<(ImageSrc, bool)> {
        self.entries
            .get(&Self::cache_key(pack_key, pack, index, env))
            .cloned()
    }

    fn get_or_render(
        &mut self,
        pack_key: &str,
        pack: &SemanticPack,
        index: usize,
        env: SemanticRenderEnv,
    ) -> Option<(ImageSrc, bool)> {
        let cache_key = Self::cache_key(pack_key, pack, index, env);
        if let Some(hit) = self.entries.get(&cache_key) {
            return Some(hit.clone());
        }
        let raw = pack.raw_bytes(index)?;
        let style = env.preview_style();
        let (svg, supersample) = match pack.kind {
            CollectionKind::KubaiLayered => {
                let svg = nsh_icons_kubai::render_layered_template(
                    raw,
                    style.kubai_style(),
                    pack.tone(index),
                );
                let raster = needs_raster_supersample(&svg);
                (svg, raster)
            }
            CollectionKind::KubaiDuotone => {
                let json = std::str::from_utf8(raw).ok()?;
                let svg = nsh_icons_kubai::duotone::render_record_json(
                    json,
                    style.kubai_duotone_style(),
                    pack.tone(index),
                );
                let raster = needs_raster_supersample(&svg);
                (svg, raster)
            }
            CollectionKind::KubaiLine => {
                let json = std::str::from_utf8(raw).ok()?;
                let line_style = style.kubai_line_style();
                let svg =
                    nsh_icons_kubai::line::render_record_json(json, line_style, pack.tone(index));
                let raster = needs_raster_supersample(&svg);
                (svg, raster)
            }
            CollectionKind::Publisher => {
                let compiled = CompiledIcon::decode(raw).ok()?;
                let color = compiled
                    .supports_color()
                    .then_some(CoreRgb::new(env.ink[0], env.ink[1], env.ink[2]));
                let svg = emit_compiled_svg(
                    &compiled,
                    RenderOptions {
                        color,
                        ..RenderOptions::default()
                    },
                );
                let raster = needs_raster_supersample(&svg);
                (svg, raster)
            }
        };
        let rendered = (ImageSrc::svg_markup(&svg), supersample);
        if self.entries.len() >= MAX_SEMANTIC_GLYPHS {
            self.entries.clear();
        }
        self.entries.insert(cache_key, rendered.clone());
        Some(rendered)
    }
}

fn bind_hover_intent(
    owner: Owner,
    hovered: Signal<bool>,
    mounted: Signal<bool>,
    settled: Signal<u64>,
    player_created: Rc<Cell<bool>>,
    enabled: impl Fn() -> bool + Copy + 'static,
) {
    let seq = Rc::new(Cell::new(0u64));
    let timer: Rc<RefCell<Option<Spawned<()>>>> = Rc::new(RefCell::new(None));
    {
        let seq = Rc::clone(&seq);
        let timer = Rc::clone(&timer);
        let player_created = Rc::clone(&player_created);
        effect(move || {
            let active = hovered.get() && enabled();
            let next_seq = seq.get().wrapping_add(1);
            seq.set(next_seq);
            if let Some(prev) = timer.borrow_mut().take() {
                prev.cancel();
            }
            if !active {
                if mounted.get_untracked() && !player_created.get() {
                    mounted.set(false);
                }
                return;
            }
            if mounted.get_untracked() {
                return;
            }
            let seq_cb = Rc::clone(&seq);
            let timer_cb = Rc::clone(&timer);
            let handle = owner.run(|| {
                set_timeout(Duration::from_millis(HOVER_INTENT_DELAY_MS), move || {
                    let _ = timer_cb.borrow_mut().take();
                    if !owner.is_live()
                        || seq_cb.get() != next_seq
                        || !untracked(|| hovered.get() && enabled())
                    {
                        return;
                    }
                    if !mounted.get_untracked() {
                        mounted.set(true);
                    }
                })
            });
            *timer.borrow_mut() = Some(handle);
        });
    }
    effect(move || {
        let _ = settled.get();
        if (!hovered.get_untracked() || !untracked(enabled)) && mounted.get_untracked() {
            mounted.set(false);
        }
    });
}

pub(super) fn reactive_static_glyph(
    state: SiteState,
    cache: Rc<RefCell<SemanticGlyphCache>>,
    set_src: impl Fn() -> SemanticSet + Copy + 'static,
    icon_src: impl Fn() -> SemanticIcon + 'static,
    size: f32,
    budget: Option<SemanticFrameBudget>,
) -> AnyElement {
    let glyph_wake = GlyphWake::new(Owner::current());
    let last_rendered: Rc<RefCell<Option<(ImageSrc, bool, bool)>>> = Rc::new(RefCell::new(None));
    let resolved = computed(move || {
        if !state.semantic_open.get() || state.semantic_animated_mode.get() {
            return last_rendered.borrow().clone();
        }
        let set = set_src();
        let icon = icon_src();
        let env = SemanticRenderEnv::for_static_set(state, set);
        if let Some(ref frame_budget) = budget {
            frame_budget.sync_wave(env.dark_mode);
            if frame_budget.is_yielding_first_frame() {
                frame_budget.defer_glyph(&glyph_wake, FramePriority::Low, false, false);
                return last_rendered.borrow().clone();
            }
        }
        let pack_key = format!("static-{}", set.prefix());
        let Some(pack) = state.store.get_or_fetch_semantic_pack(&pack_key) else {
            let _ = state.store.semantic_rev.get();
            return last_rendered.borrow().clone();
        };
        let is_layered = pack.kind == CollectionKind::KubaiLayered;
        let idx = icon as usize;
        let prev = last_rendered.borrow().clone();
        if let Some((source, supersample)) = cache.borrow().get_cached(&pack_key, &pack, idx, env) {
            if let Some(ref frame_budget) = budget
                && prev
                    .as_ref()
                    .is_none_or(|(prev_src, _, _)| *prev_src != source)
                && !frame_budget.claim_warm_swap(&glyph_wake, env.dark_mode, FramePriority::Low)
            {
                return prev;
            }
            *last_rendered.borrow_mut() = Some((source.clone(), supersample, is_layered));
            return Some((source, supersample, is_layered));
        }
        if let Some(ref frame_budget) = budget
            && !frame_budget.claim_cold_slot(
                &glyph_wake,
                env.dark_mode,
                FramePriority::Low,
                is_heavy_semantic_glyph(&pack, idx),
            )
        {
            return prev;
        }
        let rendered = cache
            .borrow_mut()
            .get_or_render(&pack_key, &pack, idx, env)
            .map(|(source, supersample)| (source, supersample, is_layered));
        if let Some(ref entry) = rendered {
            *last_rendered.borrow_mut() = Some(entry.clone());
        }
        rendered
    });

    let placeholder = view()
        .size(px(size))
        .rounded(px(4.0))
        .border_1()
        .border_color(theme::line())
        .bg(theme::background())
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .style_with(move |s| s.opacity(if resolved.get().is_some() { 0.0 } else { 0.7 }));

    let (layered_box, layered_off) = nsh_icons_kubai::layered_bleed_bounds(size);
    let svg_layer = nsh_icons_core::reactive_keyed_svg_view::<()>(
        || (),
        move || resolved.get().map(|(src, _, _)| src),
        move || resolved.get().is_some_and(|(_, ss, _)| ss),
        || false,
    )
    .absolute()
    .style_with(move |s| {
        let layered = resolved.get().is_some_and(|(_, _, l)| l);
        let (sz, off) = if layered {
            (layered_box, layered_off)
        } else {
            (size, 0.0)
        };
        s.w(px(sz)).h(px(sz)).top(px(off)).left(px(off))
    });

    view()
        .size(px(size))
        .flex_shrink_0()
        .relative()
        .child(placeholder)
        .child(svg_layer)
        .into_element()
}

fn reactive_static_glyph_opt(
    state: SiteState,
    cache: Rc<RefCell<SemanticGlyphCache>>,
    icon_memo: Memo<Option<SemanticIcon>>,
    size: f32,
    budget: SemanticFrameBudget,
    fast_scrolling: Signal<bool>,
) -> AnyElement {
    let glyph_wake = GlyphWake::new(Owner::current());
    let last_rendered: Rc<RefCell<Option<(SemanticIcon, ImageSrc, bool, bool)>>> =
        Rc::new(RefCell::new(None));
    let resolved = computed(move || {
        if !state.semantic_open.get() || state.semantic_animated_mode.get() {
            return last_rendered
                .borrow()
                .as_ref()
                .map(|(_, src, ss, lay)| (src.clone(), *ss, *lay));
        }
        let Some(icon) = icon_memo.get() else {
            return None;
        };
        let set = state.semantic_set.get();
        let env = SemanticRenderEnv::for_static_set(state, set);
        let prev = last_rendered
            .borrow()
            .as_ref()
            .filter(|(prev_icon, _, _, _)| *prev_icon == icon)
            .map(|(_, src, ss, lay)| (src.clone(), *ss, *lay));
        budget.sync_wave(env.dark_mode);
        if budget.is_yielding_first_frame() {
            budget.defer_glyph(&glyph_wake, FramePriority::Low, false, false);
            return prev;
        }
        let pack_key = format!("static-{}", set.prefix());
        let Some(pack) = state.store.get_or_fetch_semantic_pack(&pack_key) else {
            let _ = state.store.semantic_rev.get();
            return prev;
        };
        let is_layered = pack.kind == CollectionKind::KubaiLayered;
        let idx = icon as usize;
        if let Some((source, supersample)) = cache.borrow().get_cached(&pack_key, &pack, idx, env) {
            if prev
                .as_ref()
                .is_none_or(|(prev_src, _, _)| *prev_src != source)
                && !budget.claim_warm_swap(&glyph_wake, env.dark_mode, FramePriority::Low)
            {
                return prev;
            }
            *last_rendered.borrow_mut() = Some((icon, source.clone(), supersample, is_layered));
            return Some((source, supersample, is_layered));
        }
        if fast_scrolling.get() {
            return prev;
        }
        if !budget.claim_cold_slot(
            &glyph_wake,
            env.dark_mode,
            FramePriority::Low,
            is_heavy_semantic_glyph(&pack, idx),
        ) {
            return prev;
        }
        let rendered = cache
            .borrow_mut()
            .get_or_render(&pack_key, &pack, idx, env)
            .map(|(source, supersample)| (source, supersample, is_layered));
        if let Some((ref src, ss, lay)) = rendered {
            *last_rendered.borrow_mut() = Some((icon, src.clone(), ss, lay));
        }
        rendered
    });

    let placeholder = view()
        .size(px(size))
        .rounded(px(4.0))
        .border_1()
        .border_color(theme::line())
        .bg(theme::background())
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .style_with(move |s| s.opacity(if resolved.get().is_some() { 0.0 } else { 0.7 }));

    let (layered_box, layered_off) = nsh_icons_kubai::layered_bleed_bounds(size);
    let svg_layer = nsh_icons_core::reactive_keyed_svg_view(
        icon_memo,
        move || resolved.get().map(|(src, _, _)| src),
        move || resolved.get().is_some_and(|(_, ss, _)| ss),
        || false,
    )
    .absolute()
    .style_with(move |s| {
        let layered = resolved.get().is_some_and(|(_, _, l)| l);
        let (sz, off) = if layered {
            (layered_box, layered_off)
        } else {
            (size, 0.0)
        };
        s.w(px(sz)).h(px(sz)).top(px(off)).left(px(off))
    });

    view()
        .size(px(size))
        .flex_shrink_0()
        .relative()
        .child(placeholder)
        .child(svg_layer)
        .into_element()
}

fn drive_semantic_frames(
    static_source: ImageSrc,
    supersample: bool,
    spec: AnimationSpec,
    build: impl Fn() -> Vec<ImageSrc> + 'static,
    hovered: Option<Signal<bool>>,
    hooks: PlaybackHooks,
) -> View {
    match hovered {
        Some(active) => {
            animated_frames_with_hooks(static_source, supersample, spec, build, active, Some(hooks))
        }
        None => {
            let bank_rev = signal(0u64);
            let playing = signal(true);
            let current_frame = signal(0usize);
            let opts = PlaybackOptions {
                repeat: RepeatMode::Loop,
                ..PlaybackOptions::default()
            };
            scrub_frames_reactive(
                static_source,
                supersample,
                spec,
                build,
                playing,
                current_frame,
                Reactive::Static(opts),
                Reactive::Static(0u64),
                Some(hooks),
                bank_rev,
            )
        }
    }
}

fn build_semantic_animated_player(
    pack: Arc<SemanticPack>,
    index: usize,
    env: SemanticRenderEnv,
    static_source: ImageSrc,
    supersample: bool,
    hovered: Option<Signal<bool>>,
    hooks: PlaybackHooks,
) -> Option<View> {
    let raw = pack.raw_bytes(index)?;
    let entry = *pack.entries.get(index)?;
    let style = env.preview_style();
    match pack.kind {
        CollectionKind::KubaiLayered => {
            let motion_bytes = pack.motion_bytes(index)?.to_vec();
            let kubai_style = style.kubai_style();
            let tone = pack.tone(index).map(str::to_owned);
            let spec = nsh_icons_kubai::layered_motion_spec(&motion_bytes);
            let build = move || {
                let motion = nsh_icons_kubai::render_layered_motion(
                    &motion_bytes,
                    kubai_style,
                    tone.as_deref(),
                );
                let mut out: Vec<ImageSrc> = motion
                    .forward
                    .into_iter()
                    .map(|svg| ImageSrc::svg_markup(&svg))
                    .collect();
                if let Some(reverse) = motion.reverse {
                    out.extend(reverse.into_iter().map(|svg| ImageSrc::svg_markup(&svg)));
                }
                out
            };
            Some(drive_semantic_frames(
                static_source,
                supersample,
                spec,
                build,
                hovered,
                hooks,
            ))
        }
        CollectionKind::KubaiDuotone => {
            let json = std::str::from_utf8(raw).ok()?.to_owned();
            let duotone_style = style.kubai_duotone_style();
            let tone = pack.tone(index).map(str::to_owned);
            let spec = nsh_icons_kubai::duotone::record_motion_spec(&json);
            let build = move || {
                nsh_icons_kubai::duotone::playback_frames_record_json(
                    &json,
                    duotone_style,
                    tone.as_deref(),
                )
                .into_iter()
                .map(|svg| ImageSrc::svg_markup(&svg))
                .collect()
            };
            Some(drive_semantic_frames(
                static_source,
                supersample,
                spec,
                build,
                hovered,
                hooks,
            ))
        }
        CollectionKind::KubaiLine => {
            let json = std::str::from_utf8(raw).ok()?.to_owned();
            let tone = pack.tone(index).map(str::to_owned);
            let loops = entry.loops();
            let line_style = style.kubai_line_style();
            let duration_ms =
                nsh_icons_kubai::line::record_duration_ms(&json, line_style.variant) as f32;
            let mode = if loops {
                PlaybackMode::Loop { duration_ms }
            } else {
                PlaybackMode::OneShot {
                    duration_ms,
                    reset_on_end: true,
                }
            };
            let spec = AnimationSpec::new(mode, 61);
            let build = move || {
                nsh_icons_kubai::line::frames_record_json(&json, line_style, tone.as_deref(), loops)
                    .into_iter()
                    .map(|svg| ImageSrc::svg_markup(&svg))
                    .collect()
            };
            Some(drive_semantic_frames(
                static_source,
                supersample,
                spec,
                build,
                hovered,
                hooks,
            ))
        }
        CollectionKind::Publisher => {
            let compiled = CompiledIcon::decode(raw).ok()?;
            let rgb = compiled
                .supports_color()
                .then_some(CoreRgb::new(env.ink[0], env.ink[1], env.ink[2]));
            Some(match hovered {
                Some(active) => animated_compiled_with_hooks(
                    compiled,
                    rgb,
                    None,
                    32.0,
                    PlaybackOptions::default(),
                    active,
                    Some(hooks),
                ),
                None => {
                    let bank_rev = signal(0u64);
                    let playing = signal(true);
                    let current_frame = signal(0usize);
                    let opts = PlaybackOptions {
                        repeat: RepeatMode::Loop,
                        ..PlaybackOptions::default()
                    };
                    scrub_compiled_reactive(
                        compiled,
                        move || rgb,
                        || None,
                        64.0,
                        playing,
                        current_frame,
                        Reactive::Static(opts),
                        Reactive::Static(0u64),
                        Some(hooks),
                        Some(bank_rev),
                    )
                }
            })
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn reactive_animated_glyph(
    state: SiteState,
    cache: Rc<RefCell<SemanticGlyphCache>>,
    set_src: impl Fn() -> AnimatedIconSet + Copy + 'static,
    icon_src: impl Fn() -> AnimatedSemanticIcon + Copy + 'static,
    size: f32,
    hovered: Signal<bool>,
    allow_loop_all: bool,
    budget: Option<SemanticFrameBudget>,
) -> AnyElement {
    let owner = Owner::current();
    let last_rendered: Rc<RefCell<Option<(ImageSrc, bool, bool)>>> = Rc::new(RefCell::new(None));
    let mounted = signal(false);
    let settled = signal(0u64);
    let player_visible = signal(false);
    let player_created = Rc::new(Cell::new(false));
    let hooks = PlaybackHooks {
        visible: player_visible,
        settled,
    };
    bind_hover_intent(
        owner,
        hovered,
        mounted,
        settled,
        Rc::clone(&player_created),
        move || state.semantic_open.get() && state.semantic_animated_mode.get(),
    );

    let loop_slot = if allow_loop_all {
        budget.as_ref().map(|b| b.register_play_all_slot(owner))
    } else {
        None
    };
    let glyph_wake = GlyphWake::new(owner);
    let cache_static = Rc::clone(&cache);
    let last_static = Rc::clone(&last_rendered);
    let resolved = computed(move || {
        if !state.semantic_open.get() || !state.semantic_animated_mode.get() {
            return last_static.borrow().clone();
        }
        let set = set_src();
        let icon = icon_src();
        let env = SemanticRenderEnv::for_animated_set(state, set);
        if let Some(ref frame_budget) = budget {
            frame_budget.sync_wave(env.dark_mode);
            if frame_budget.is_yielding_first_frame() {
                frame_budget.defer_glyph(&glyph_wake, FramePriority::Low, false, false);
                return last_static.borrow().clone();
            }
        }
        let pack_key = format!("anim-{}", set.prefix());
        let Some(pack) = state.store.get_or_fetch_semantic_pack(&pack_key) else {
            let _ = state.store.semantic_rev.get();
            return last_static.borrow().clone();
        };
        let is_layered = pack.kind == CollectionKind::KubaiLayered;
        let idx = icon as usize;
        let prev = last_static.borrow().clone();
        if let Some((source, supersample)) =
            cache_static.borrow().get_cached(&pack_key, &pack, idx, env)
        {
            if let Some(ref frame_budget) = budget
                && prev
                    .as_ref()
                    .is_none_or(|(prev_src, _, _)| *prev_src != source)
                && !frame_budget.claim_warm_swap(&glyph_wake, env.dark_mode, FramePriority::Low)
            {
                return prev;
            }
            *last_static.borrow_mut() = Some((source.clone(), supersample, is_layered));
            return Some((source, supersample, is_layered));
        }
        if let Some(ref frame_budget) = budget
            && !frame_budget.claim_cold_slot(
                &glyph_wake,
                env.dark_mode,
                FramePriority::Low,
                is_heavy_semantic_glyph(&pack, idx),
            )
        {
            return prev;
        }
        let rendered = cache_static
            .borrow_mut()
            .get_or_render(&pack_key, &pack, idx, env)
            .map(|(source, supersample)| (source, supersample, is_layered));
        if let Some(ref entry) = rendered {
            *last_static.borrow_mut() = Some(entry.clone());
        }
        rendered
    });

    let is_loop_active = move || {
        allow_loop_all
            && state.semantic_open.get()
            && state.semantic_animated_mode.get()
            && match loop_slot {
                Some(sig) => sig.get(),
                None => state.semantic_play_all.get(),
            }
    };
    let overlay_active = move || {
        state.semantic_open.get()
            && state.semantic_animated_mode.get()
            && (is_loop_active() || mounted.get())
    };

    let placeholder = view()
        .size(px(size))
        .rounded(px(4.0))
        .border_1()
        .border_color(theme::line())
        .bg(theme::background())
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .style_with(move |s| s.opacity(if resolved.get().is_some() { 0.0 } else { 0.7 }));

    let (layered_box, layered_off) = nsh_icons_kubai::layered_bleed_bounds(size);
    let base_svg = nsh_icons_core::reactive_keyed_svg_view::<()>(
        || (),
        move || resolved.get().map(|(src, _, _)| src),
        move || resolved.get().is_some_and(|(_, ss, _)| ss),
        move || overlay_active() && player_visible.get(),
    )
    .absolute()
    .style_with(move |s| {
        let layered = resolved.get().is_some_and(|(_, _, l)| l);
        let (sz, off) = if layered {
            (layered_box, layered_off)
        } else {
            (size, 0.0)
        };
        s.w(px(sz)).h(px(sz)).top(px(off)).left(px(off))
    });

    let animated_overlay = view()
        .absolute()
        .style_with(move |s| {
            let layered = set_src() == AnimatedIconSet::Kubai;
            let (sz, off) = if layered {
                (layered_box, layered_off)
            } else {
                (size, 0.0)
            };
            s.w(px(sz)).h(px(sz)).top(px(off)).left(px(off))
        })
        .child(dynamic(move || {
            player_created.set(false);
            if untracked(|| player_visible.try_get()) == Some(true) {
                let _ = player_visible.try_set(false);
            }
            if !state.semantic_open.get() || !state.semantic_animated_mode.get() {
                if untracked(|| mounted.try_get()) == Some(true) {
                    let _ = mounted.try_set(false);
                }
                return view().into_element();
            }
            let loop_active = is_loop_active();
            if !loop_active && !mounted.get() {
                return view().into_element();
            }
            if !loop_active && !untracked(|| hovered.get()) {
                let _ = mounted.try_set(false);
                return view().into_element();
            }
            let set = set_src();
            let icon = icon_src();
            let env = SemanticRenderEnv::for_animated_set(state, set);
            let pack_key = format!("anim-{}", set.prefix());
            let Some(pack) = state.store.get_or_fetch_semantic_pack(&pack_key) else {
                let _ = state.store.semantic_rev.get();
                return view().into_element();
            };
            let idx = icon as usize;
            let Some((static_source, supersample)) =
                cache.borrow_mut().get_or_render(&pack_key, &pack, idx, env)
            else {
                return view().into_element();
            };
            let player_hooks = PlaybackHooks {
                visible: player_visible,
                settled: if loop_active {
                    signal(0u64)
                } else {
                    hooks.settled
                },
            };
            let draw_size = if set == AnimatedIconSet::Kubai {
                layered_box
            } else {
                size
            };
            if let Some(player) = build_semantic_animated_player(
                Arc::clone(&pack),
                idx,
                env,
                static_source,
                supersample,
                if loop_active { None } else { Some(hovered) },
                player_hooks,
            ) {
                player_created.set(true);
                return player.size(px(draw_size)).flex_shrink_0().into_element();
            }
            view().into_element()
        }));

    view()
        .size(px(size))
        .flex_shrink_0()
        .relative()
        .child(placeholder)
        .child(base_svg)
        .child(animated_overlay)
        .into_element()
}

/// Persistent double-buffered glyph renderer for the live interactive demo.
/// Keeps its `<img>` elements mounted across set switches, Static/Animated mode switches,
/// style engine drags, and icon-toggle swaps (`Play`/`Pause`, `Lock`/`Unlock`, etc.)
/// so switching sets never tears down the window or flashes blank placeholders.
#[allow(clippy::too_many_arguments)]
pub(super) fn reactive_live_semantic_glyph(
    state: SiteState,
    cache: Rc<RefCell<SemanticGlyphCache>>,
    icon_src: impl Fn() -> AnimatedSemanticIcon + Copy + 'static,
    size: f32,
    hovered: Signal<bool>,
    allow_loop_all: bool,
    budget: SemanticFrameBudget,
) -> AnyElement {
    let owner = Owner::current();
    let last_rendered: Rc<RefCell<Option<(ImageSrc, bool, bool)>>> = Rc::new(RefCell::new(None));
    let mounted = signal(false);
    let settled = signal(0u64);
    let player_visible = signal(false);
    let player_created = Rc::new(Cell::new(false));
    let hooks = PlaybackHooks {
        visible: player_visible,
        settled,
    };

    bind_hover_intent(
        owner,
        hovered,
        mounted,
        settled,
        Rc::clone(&player_created),
        move || state.semantic_open.get() && state.semantic_animated_mode.get(),
    );

    let loop_slot = if allow_loop_all {
        Some(budget.register_play_all_slot(owner))
    } else {
        None
    };
    let glyph_wake = GlyphWake::new(owner);
    let cache_static = Rc::clone(&cache);
    let budget_static = budget.clone();
    let last_static = Rc::clone(&last_rendered);
    let resolved = computed(move || {
        if !state.semantic_open.get() {
            return last_static.borrow().clone();
        }
        let icon = icon_src();
        let animated = state.semantic_animated_mode.get();
        let env = if animated {
            SemanticRenderEnv::for_animated_set(state, state.semantic_animated_set.get())
        } else {
            SemanticRenderEnv::for_static_set(state, state.semantic_set.get())
        };
        budget_static.sync_wave(env.dark_mode);
        if budget_static.is_yielding_first_frame() {
            budget_static.defer_glyph(&glyph_wake, FramePriority::High, false, false);
            return last_static.borrow().clone();
        }
        let (pack_key, idx) = if animated {
            let set = state.semantic_animated_set.get();
            (format!("anim-{}", set.prefix()), icon as usize)
        } else {
            let set = state.semantic_set.get();
            (
                format!("static-{}", set.prefix()),
                icon.as_semantic() as usize,
            )
        };

        let Some(pack) = state.store.get_or_fetch_semantic_pack(&pack_key) else {
            let _ = state.store.semantic_rev.get();
            return last_static.borrow().clone();
        };
        let is_layered = pack.kind == CollectionKind::KubaiLayered;

        let prev = last_static.borrow().clone();
        if let Some((source, supersample)) =
            cache_static.borrow().get_cached(&pack_key, &pack, idx, env)
        {
            if prev
                .as_ref()
                .is_none_or(|(prev_src, _, _)| *prev_src != source)
                && !budget_static.claim_warm_swap(&glyph_wake, env.dark_mode, FramePriority::High)
            {
                return prev;
            }
            *last_static.borrow_mut() = Some((source.clone(), supersample, is_layered));
            return Some((source, supersample, is_layered));
        }
        if !budget_static.claim_cold_slot(
            &glyph_wake,
            env.dark_mode,
            FramePriority::High,
            is_heavy_semantic_glyph(&pack, idx),
        ) {
            return prev;
        }
        let rendered = cache_static
            .borrow_mut()
            .get_or_render(&pack_key, &pack, idx, env)
            .map(|(source, supersample)| (source, supersample, is_layered));
        if let Some(ref entry) = rendered {
            *last_static.borrow_mut() = Some(entry.clone());
        }
        rendered
    });

    let is_loop_active = move || {
        allow_loop_all
            && state.semantic_open.get()
            && state.semantic_animated_mode.get()
            && loop_slot.is_some_and(|sig| sig.get())
    };
    let overlay_active = move || {
        state.semantic_open.get()
            && state.semantic_animated_mode.get()
            && (is_loop_active() || mounted.get())
    };

    let placeholder = view()
        .size(px(size))
        .rounded(px(4.0))
        .border_1()
        .border_color(theme::line())
        .bg(theme::background())
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .style_with(move |s| s.opacity(if resolved.get().is_some() { 0.0 } else { 0.7 }));

    let (layered_box, layered_off) = nsh_icons_kubai::layered_bleed_bounds(size);
    let base_svg = nsh_icons_core::reactive_keyed_svg_view::<()>(
        || (),
        move || resolved.get().map(|(src, _, _)| src),
        move || resolved.get().is_some_and(|(_, ss, _)| ss),
        move || overlay_active() && player_visible.get(),
    )
    .absolute()
    .style_with(move |s| {
        let layered = resolved.get().is_some_and(|(_, _, l)| l);
        let (sz, off) = if layered {
            (layered_box, layered_off)
        } else {
            (size, 0.0)
        };
        s.w(px(sz)).h(px(sz)).top(px(off)).left(px(off))
    });

    let animated_overlay = view()
        .absolute()
        .style_with(move |s| {
            let layered = state.semantic_animated_mode.get()
                && state.semantic_animated_set.get() == AnimatedIconSet::Kubai;
            let (sz, off) = if layered {
                (layered_box, layered_off)
            } else {
                (size, 0.0)
            };
            s.w(px(sz)).h(px(sz)).top(px(off)).left(px(off))
        })
        .child(dynamic(move || {
            player_created.set(false);
            if untracked(|| player_visible.try_get()) == Some(true) {
                let _ = player_visible.try_set(false);
            }
            if !state.semantic_open.get() || !state.semantic_animated_mode.get() {
                if untracked(|| mounted.try_get()) == Some(true) {
                    let _ = mounted.try_set(false);
                }
                return view().into_element();
            }
            let loop_active = is_loop_active();
            if !loop_active && !mounted.get() {
                return view().into_element();
            }
            if !loop_active && !untracked(|| hovered.get()) {
                let _ = mounted.try_set(false);
                return view().into_element();
            }
            let set = state.semantic_animated_set.get();
            let icon = icon_src();
            let env = SemanticRenderEnv::for_animated_set(state, set);
            let pack_key = format!("anim-{}", set.prefix());
            let Some(pack) = state.store.get_or_fetch_semantic_pack(&pack_key) else {
                let _ = state.store.semantic_rev.get();
                return view().into_element();
            };
            let idx = icon as usize;
            let Some((static_source, supersample)) =
                cache.borrow_mut().get_or_render(&pack_key, &pack, idx, env)
            else {
                return view().into_element();
            };

            let player_hooks = PlaybackHooks {
                visible: player_visible,
                settled: if loop_active {
                    signal(0u64)
                } else {
                    hooks.settled
                },
            };
            let draw_size = if set == AnimatedIconSet::Kubai {
                layered_box
            } else {
                size
            };
            if let Some(player) = build_semantic_animated_player(
                Arc::clone(&pack),
                idx,
                env,
                static_source,
                supersample,
                if loop_active { None } else { Some(hovered) },
                player_hooks,
            ) {
                player_created.set(true);
                return player.size(px(draw_size)).flex_shrink_0().into_element();
            }
            view().into_element()
        }));

    view()
        .size(px(size))
        .flex_shrink_0()
        .relative()
        .child(placeholder)
        .child(base_svg)
        .child(animated_overlay)
        .into_element()
}

fn rust_set_variant(set: SemanticSet) -> &'static str {
    match set {
        SemanticSet::Kubai => "Kubai",
        SemanticSet::KubaiDuotone => "KubaiDuotone",
        SemanticSet::KubaiLine => "KubaiLine",
        SemanticSet::Lucide => "Lucide",
        SemanticSet::Tabler => "Tabler",
        SemanticSet::Phosphor => "Phosphor",
        SemanticSet::Remix => "Remix",
        SemanticSet::MingCute => "MingCute",
        SemanticSet::MaterialSymbols => "MaterialSymbols",
        SemanticSet::Fluent => "Fluent",
        SemanticSet::Hugeicons => "Hugeicons",
        SemanticSet::Mdi => "Mdi",
        SemanticSet::EnergyIcons => "EnergyIcons",
        SemanticSet::Boxicons => "Boxicons",
        SemanticSet::WithiconsClay => "WithiconsClay",
        SemanticSet::WithiconsGlass => "WithiconsGlass",
        SemanticSet::WithiconsSoft3d => "WithiconsSoft3d",
        SemanticSet::WithiconsBento => "WithiconsBento",
        SemanticSet::WithiconsPastel => "WithiconsPastel",
        SemanticSet::WithiconsLiquid => "WithiconsLiquid",
        SemanticSet::WithiconsSticker => "WithiconsSticker",
        SemanticSet::WithiconsRetro => "WithiconsRetro",
    }
}

fn rust_animated_set_variant(set: AnimatedIconSet) -> &'static str {
    match set {
        AnimatedIconSet::Kubai => "Kubai",
        AnimatedIconSet::KubaiDuotone => "KubaiDuotone",
        AnimatedIconSet::KubaiLine => "KubaiLine",
        AnimatedIconSet::AnimateIcons => "AnimateIcons",
        AnimatedIconSet::HeroiconsAnimated => "HeroiconsAnimated",
    }
}

fn rust_icon_variant(icon: SemanticIcon) -> String {
    format!("{icon:?}")
}

fn demo_install_command(state: SiteState, kind: SnippetKind) -> String {
    let crate_name = if state.semantic_animated_mode.get() {
        state.semantic_animated_set.get().crate_name()
    } else {
        state.semantic_set.get().crate_name()
    };
    match kind {
        SnippetKind::Tsx => {
            format!("nsh add nsh-icons-core\nnsh add nsh-icons-semantic\nnsh add {crate_name}")
        }
        SnippetKind::Rust if crate_name == "nsh-icons-kubai" => {
            format!("nsh-icons-semantic = \"0.1\"\n{crate_name} = \"0.2\"")
        }
        SnippetKind::Rust => format!(
            "nsh-icons-core = \"0.2\"\nnsh-icons-semantic = \"0.1\"\n{crate_name} = \"0.2\""
        ),
    }
}

fn rust_register_line(crate_name: &str) -> String {
    if crate_name == "nsh-icons-kubai" {
        "nsh_icons_kubai::register();".to_owned()
    } else {
        let crate_ident = crate_name.replace('-', "_");
        format!("nsh_icons_core::register_collection(&{crate_ident}::COLLECTION);")
    }
}

fn demo_usage_snippet(state: SiteState, kind: SnippetKind) -> String {
    let animated = state.semantic_animated_mode.get();
    let selected = state.semantic_selected.get();
    if animated {
        let anim_icon = selected
            .to_animated()
            .unwrap_or(AnimatedSemanticIcon::Search);
        let key = anim_icon.key();
        let variant = format!("{anim_icon:?}");
        let set = state.semantic_animated_set.get();
        let set_prefix = set.prefix();
        let set_variant = rust_animated_set_variant(set);
        let register_line = rust_register_line(set.crate_name());
        match kind {
            SnippetKind::Tsx => format!(
                r#"import {{ AnimatedSemanticIcon, setAnimatedIconSet }} from "nsh-icons-semantic";

// Switch animated icon pack in one line — call sites never change
setAnimatedIconSet("{set_prefix}");

export function Toolbar() {{
  return (
    <>
      <AnimatedSemanticIcon name="{key}" size={{20}} />
      <AnimatedSemanticIcon name="home" size={{20}} />
      <AnimatedSemanticIcon name="settings" size={{20}} />
    </>
  );
}}"#
            ),
            SnippetKind::Rust => format!(
                r#"use nsh_core::prelude::*;
use nsh_icons_semantic::{{
    AnimatedIconSet, AnimatedSemanticIcon, animated_semantic_icon, provide_animated_icon_set,
}};

// Register once at startup (auto-registered in nshm TSX apps)
{register_line}

// Switch animated icon pack in one line — call sites never change
let active = provide_animated_icon_set(AnimatedIconSet::{set_variant});

view()
    .flex_row()
    .gap(px(12.0))
    .child(animated_semantic_icon(AnimatedSemanticIcon::{variant}))
    .child(animated_semantic_icon(AnimatedSemanticIcon::Home))
    .child(animated_semantic_icon(AnimatedSemanticIcon::Settings))"#
            ),
        }
    } else {
        let key = selected.key();
        let variant = rust_icon_variant(selected);
        let set = state.semantic_set.get();
        let set_prefix = set.prefix();
        let set_variant = rust_set_variant(set);
        let register_line = rust_register_line(set.crate_name());
        match kind {
            SnippetKind::Tsx => format!(
                r#"import {{ SemanticIcon, setIconSet }} from "nsh-icons-semantic";

// Switch icon pack in one line — call sites never change
setIconSet("{set_prefix}");

export function Toolbar() {{
  return (
    <>
      <SemanticIcon name="{key}" size={{20}} />
      <SemanticIcon name="home" size={{20}} />
      <SemanticIcon name="settings" size={{20}} />
    </>
  );
}}"#
            ),
            SnippetKind::Rust => format!(
                r#"use nsh_core::prelude::*;
use nsh_icons_semantic::{{IconSet, SemanticIcon, provide_icon_set, semantic_icon}};

// Register once at startup (auto-registered in nshm TSX apps)
{register_line}

// Switch icon pack in one line — call sites never change
let active = provide_icon_set(IconSet::{set_variant});

view()
    .flex_row()
    .gap(px(12.0))
    .child(semantic_icon(SemanticIcon::{variant}))
    .child(semantic_icon(SemanticIcon::Home))
    .child(semantic_icon(SemanticIcon::Settings))"#
            ),
        }
    }
}

fn category_label(cat: SemanticCategory) -> String {
    match cat {
        SemanticCategory::Navigation => i18n::tr("semantic.cat.navigation"),
        SemanticCategory::Actions => i18n::tr("semantic.cat.actions"),
        SemanticCategory::Status => i18n::tr("semantic.cat.status"),
        SemanticCategory::Files => i18n::tr("semantic.cat.files"),
        SemanticCategory::Communication => i18n::tr("semantic.cat.communication"),
        SemanticCategory::User => i18n::tr("semantic.cat.user"),
        SemanticCategory::Media => i18n::tr("semantic.cat.media"),
        SemanticCategory::Device => i18n::tr("semantic.cat.device"),
        SemanticCategory::Layout => i18n::tr("semantic.cat.layout"),
        SemanticCategory::Commerce => i18n::tr("semantic.cat.commerce"),
        SemanticCategory::Travel => i18n::tr("semantic.cat.travel"),
        SemanticCategory::Health => i18n::tr("semantic.cat.health"),
        SemanticCategory::Objects => i18n::tr("semantic.cat.objects"),
        SemanticCategory::Weather => i18n::tr("semantic.cat.weather"),
        SemanticCategory::System => i18n::tr("semantic.cat.system"),
    }
}

fn filter_semantic_icons(
    active_set: SemanticSet,
    category: Option<SemanticCategory>,
    query: &str,
) -> Vec<SemanticIcon> {
    let trimmed = query.trim();
    let expanded = if trimmed.is_empty() {
        None
    } else {
        Some(ExpandedQuery::parse(trimmed))
    };
    SemanticIcon::ALL
        .iter()
        .copied()
        .filter(|&icon| {
            if let Some(want_cat) = category
                && icon.category() != want_cat
            {
                return false;
            }
            let Some(ref eq) = expanded else {
                return true;
            };
            let key = icon.key();
            let mapped = icon.name_in(active_set);
            let cat_key = icon.category().key();
            let haystack = format!("{key} {mapped} {cat_key}");
            eq.matches_name(&haystack)
        })
        .collect()
}

fn filter_animated_icons(
    active_set: AnimatedIconSet,
    category: Option<SemanticCategory>,
    query: &str,
) -> Vec<AnimatedSemanticIcon> {
    let trimmed = query.trim();
    let expanded = if trimmed.is_empty() {
        None
    } else {
        Some(ExpandedQuery::parse(trimmed))
    };
    AnimatedSemanticIcon::ALL
        .iter()
        .copied()
        .filter(|&icon| {
            if let Some(want_cat) = category
                && icon.category() != want_cat
            {
                return false;
            }
            let Some(ref eq) = expanded else {
                return true;
            };
            let key = icon.key();
            let mapped = icon.name_in(active_set);
            let cat_key = icon.category().key();
            let haystack = format!("{key} {mapped} {cat_key}");
            eq.matches_name(&haystack)
        })
        .collect()
}

pub fn panel(state: SiteState, cache: Rc<RefCell<SemanticGlyphCache>>) -> AnyElement {
    let panel_owner = Owner::current();
    let page_budget = SemanticFrameBudget::new(panel_owner, state);
    {
        let budget_watch = page_budget.clone();
        effect(move || {
            if !state.semantic_open.get() {
                return;
            }
            let dark_mode = dark();
            let _ = (
                state.semantic_animated_mode.get(),
                state.semantic_set.get(),
                state.semantic_animated_set.get(),
                state.semantic_selected.get(),
                state.variant.get(),
                state.line_variant.get(),
                state.grid_line_shape.get(),
            );
            budget_watch.on_transition(dark_mode);
        });
    }
    {
        let budget_play = page_budget.clone();
        effect(move || {
            let active = state.semantic_open.get()
                && state.semantic_animated_mode.get()
                && state.semantic_play_all.get();
            budget_play.set_play_all(active);
        });
    }
    let measured_width = signal(1120.0_f32);
    let measured_height = signal(900.0_f32);
    let above_explorer_h = signal(1180.0_f32);
    let scroll_y_bucket = signal(0_i32);
    let fast_scrolling = signal(false);
    let last_scroll_y = stored(0.0_f32);
    let scroll_settle_seq = stored(0_u64);
    let mount_stage = signal(0_u8);
    let reveal = animated_value(if reduce_motion() { 1.0 } else { 0.0 });
    let rise = animated_value(if reduce_motion() { 0.0 } else { 8.0 });
    let stage_budget = page_budget.clone();
    request_animation_frame(move |_| {
        if !panel_owner.is_live() {
            return;
        }
        if !reduce_motion() {
            reveal.timing(1.0, ui::motion::ENTER_MS, Easing::EaseOut);
            rise.timing(0.0, ui::motion::ENTER_MS, Easing::EaseOut);
        }
        stage_budget.yield_mount_stage();
        let _ = mount_stage.try_set(1);
        let stage_budget_2 = stage_budget.clone();
        panel_owner.run(|| {
            // Stage 1 mounts the demo shell; its active pane mounts 1 frame later,
            // so wait one extra frame before mounting the 22 comparison cards.
            request_animation_frame(move |_| {
                if !panel_owner.is_live() {
                    return;
                }
                stage_budget_2.yield_mount_stage();
                let stage_budget_3 = stage_budget_2.clone();
                panel_owner.run(|| {
                    request_animation_frame(move |_| {
                        if !panel_owner.is_live() {
                            return;
                        }
                        stage_budget_3.yield_mount_stage();
                        let _ = mount_stage.try_set(2);
                        let stage_budget_4 = stage_budget_3.clone();
                        panel_owner.run(|| {
                            request_animation_frame(move |_| {
                                if !panel_owner.is_live() {
                                    return;
                                }
                                stage_budget_4.yield_mount_stage();
                                let _ = mount_stage.try_set(3);
                                let stage_budget_5 = stage_budget_4.clone();
                                panel_owner.run(|| {
                                    request_animation_frame(move |_| {
                                        if panel_owner.is_live() {
                                            stage_budget_5.yield_mount_stage();
                                            let _ = mount_stage.try_set(4);
                                        }
                                    });
                                });
                            });
                        });
                    });
                });
            });
        });
    });

    let cache_demo = Rc::clone(&cache);
    let budget_demo = page_budget.clone();
    let cache_compare = Rc::clone(&cache);
    let budget_compare = page_budget.clone();
    let variant_switching_sig = page_budget.variant_switching;
    let cache_explorer = cache;
    let budget_explorer = page_budget;

    view()
        .test_id("semantic-view")
        .relative()
        .w_full()
        .flex_1()
        .min_h(px(0.0))
        .bind_opacity(&reveal)
        .bind_translate_y(&rise)
        .on_layout(move |bounds: &Bounds<Points>| {
            let h = bounds.size.height.0;
            if h > 0.0 && (measured_height.get_untracked() - h).abs() > 1.0 {
                measured_height.set(h);
            }
        })
        .child(when(
            move || panel_owner.is_live() && variant_switching_sig.try_get() == Some(true),
            || {
                view()
                    .test_id("nsh-style-switching")
                    .size(px(0.0))
                    .absolute()
                    .pointer_events(PointerEvents::None)
                    .accessible(false)
            },
        ))
        .child(
            scroll()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .on_scroll(move |event: &ScrollEvent| {
                    let y = event.offset.y.0;
                    let prev_y = last_scroll_y.with(|p| {
                        let old = *p;
                        *p = y;
                        old
                    });
                    if (y - prev_y).abs() > 180.0 && !fast_scrolling.get_untracked() {
                        fast_scrolling.set(true);
                    }
                    if fast_scrolling.get_untracked() {
                        let seq = scroll_settle_seq.with(|s| {
                            *s = s.wrapping_add(1);
                            *s
                        });
                        panel_owner.run(|| {
                            set_timeout(Duration::from_millis(60), move || {
                                if panel_owner.is_live()
                                    && scroll_settle_seq.with(|s| *s) == seq
                                    && fast_scrolling.get_untracked()
                                {
                                    fast_scrolling.set(false);
                                }
                            });
                        });
                    }
                    let bucket = (y / EXPLORER_ROW_STRIDE).floor() as i32;
                    if scroll_y_bucket.get_untracked() != bucket {
                        scroll_y_bucket.set(bucket);
                    }
                })
                .child(
                    view()
                        .w_full()
                        .flex_col()
                        .items_center()
                        .px(move || px(super::content_horizontal_pad(state)))
                        .child(
                            view()
                                .w_full()
                                .max_w(px(1440.0))
                                .flex_col()
                                .pt(px(12.0))
                                .pb(px(40.0))
                                .gap(px(18.0))
                                .on_layout(move |bounds: &Bounds<Points>| {
                                    let w = bounds.size.width.0;
                                    if w > 0.0 && (measured_width.get_untracked() - w).abs() > 1.0 {
                                        measured_width.set(w);
                                    }
                                })
                                .child(
                                    view()
                                        .w_full()
                                        .flex_col()
                                        .gap(px(18.0))
                                        .on_layout(move |bounds: &Bounds<Points>| {
                                            let h = bounds.size.height.0;
                                            if h > 0.0
                                                && (above_explorer_h.get_untracked() - h).abs()
                                                    > 4.0
                                            {
                                                above_explorer_h.set(h);
                                            }
                                        })
                                        .child(masthead(state))
                                        .child(set_switcher_bar(state))
                                        .child(kubai_style_controls_bar(state))
                                        .child(when(
                                            move || mount_stage.get() >= 1,
                                            move || {
                                                super::semantic_demo::live_demo_card(
                                                    state,
                                                    Rc::clone(&cache_demo),
                                                    budget_demo.clone(),
                                                    measured_width,
                                                )
                                            },
                                        ))
                                        .child(when(
                                            move || mount_stage.get() >= 2,
                                            move || {
                                                cross_set_comparison(
                                                    state,
                                                    Rc::clone(&cache_compare),
                                                    budget_compare.clone(),
                                                )
                                            },
                                        ))
                                        .child(when(
                                            move || mount_stage.get() >= 3,
                                            move || usage_code_card(state),
                                        )),
                                )
                                .child(when(
                                    move || mount_stage.get() >= 4,
                                    move || {
                                        explorer_section(
                                            state,
                                            Rc::clone(&cache_explorer),
                                            budget_explorer.clone(),
                                            measured_width,
                                            measured_height,
                                            above_explorer_h,
                                            scroll_y_bucket,
                                            fast_scrolling,
                                        )
                                    },
                                )),
                        ),
                ),
        )
        .into_element()
}

fn masthead(state: SiteState) -> AnyElement {
    let install_cmd = "nsh add nsh-icons-semantic".to_owned();
    let copy_for_click = install_cmd.clone();
    let copy_for_check = install_cmd.clone();

    let mode_tabs = ui::compact_segmented_tabs()
        .child(
            ui::compact_option_tab_reactive(move || {
                let c = model::count(SemanticIcon::COUNT);
                i18n::tr_args("semantic.mode_static", &[("count", &c)])
            })
            .test_id("semantic-mode-static")
            .selected(move || !state.semantic_animated_mode.get())
            .on_press(move |_: &()| state.set_semantic_animated_mode(false)),
        )
        .child(
            ui::compact_option_tab_reactive(move || {
                let c = model::count(AnimatedSemanticIcon::COUNT);
                i18n::tr_args("semantic.mode_animated", &[("count", &c)])
            })
            .test_id("semantic-mode-animated")
            .selected(move || state.semantic_animated_mode.get())
            .on_press(move |_: &()| state.set_semantic_animated_mode(true)),
        );

    view()
        .test_id("semantic-masthead")
        .w_full()
        .flex_col()
        .gap(px(10.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            text(move || i18n::tr("semantic.title"))
                                .role(AccessibilityRole::Header)
                                .font_family(theme::sans())
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(28.0))
                                .line_height(px(33.0))
                                .letter_spacing(theme::type_scale::display_tracking())
                                .text_color(theme::ink()),
                        )
                        .child(
                            text("nsh-icons-semantic")
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(999.0))
                                .bg(theme::inset())
                                .font_family(theme::mono())
                                .text_size(px(11.0))
                                .line_height(px(15.0))
                                .text_color(theme::secondary_ink()),
                        )
                        .child(mode_tabs),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            nsh_base::button()
                                .test_id("semantic-copy-install")
                                .h(px(32.0))
                                .px(px(12.0))
                                .rounded(px(ui::RADIUS_MD))
                                .border_1()
                                .border_color(theme::line())
                                .bg(theme::sheet())
                                .transition()
                                .duration(hover_ms())
                                .ease_out()
                                .hover(|s| {
                                    s.border_color(theme::line_strong())
                                        .bg(theme::inset())
                                        .translate_y(px(-1.0))
                                })
                                .active(|s| s.scale(press_scale()))
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .on_press(move |_: &()| {
                                    state.copy_semantic_code(copy_for_click.clone());
                                })
                                .child(
                                    text(install_cmd)
                                        .font_family(theme::mono())
                                        .text_size(px(11.5))
                                        .line_height(px(16.0))
                                        .text_color(theme::ink()),
                                )
                                .child(dynamic(move || {
                                    let copied = state.semantic_copy.with(|c| {
                                        c.as_ref().is_some_and(|(txt, out)| {
                                            txt == &copy_for_check && *out == Outcome::Copied
                                        })
                                    });
                                    ui::glyph(
                                        if copied { Lucide::Check } else { Lucide::Copy },
                                        13.0,
                                        if copied { theme::ink } else { theme::quiet },
                                    )
                                })),
                        )
                        .child(
                            ui::small_action_reactive(|| i18n::tr("semantic.back_to_catalog"))
                                .test_id("semantic-back")
                                .on_press(move |_: &()| state.close_semantic()),
                        ),
                ),
        )
        .child(
            text(move || {
                if state.semantic_animated_mode.get() {
                    let icons = model::count(AnimatedSemanticIcon::COUNT);
                    let sets = model::count(AnimatedIconSet::COUNT);
                    i18n::tr_args(
                        "semantic.subtitle_animated",
                        &[("icons", &icons), ("sets", &sets)],
                    )
                } else {
                    let icons = model::count(SemanticIcon::COUNT);
                    let sets = model::count(SemanticSet::COUNT);
                    i18n::tr_args("semantic.subtitle", &[("icons", &icons), ("sets", &sets)])
                }
            })
            .test_id("semantic-subtitle")
            .w_full()
            .max_w(px(theme::type_scale::PROSE_MAX_W))
            .font_family(theme::sans())
            .text_size(px(14.0))
            .line_height(px(22.0))
            .letter_spacing(theme::type_scale::ui_tracking())
            .text_color(theme::secondary_ink()),
        )
        .into_element()
}

fn set_switcher_bar(state: SiteState) -> AnyElement {
    view()
        .w_full()
        .flex_col()
        .gap(px(8.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    text(move || i18n::tr("semantic.active_set_label"))
                        .font_family(theme::sans())
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(12.0))
                        .line_height(px(16.0))
                        .text_color(theme::quiet()),
                )
                .child(
                    text(move || {
                        if state.semantic_animated_mode.get() {
                            let s = state.semantic_animated_set.get();
                            format!("{}  ·  prefix: {}", s.crate_name(), s.prefix())
                        } else {
                            let s = state.semantic_set.get();
                            format!("{}  ·  prefix: {}", s.crate_name(), s.prefix())
                        }
                    })
                    .test_id("semantic-active-set-meta")
                    .font_family(theme::mono())
                    .text_size(px(11.0))
                    .line_height(px(16.0))
                    .text_color(theme::quiet()),
                ),
        )
        .child({
            let switcher_owner = Owner::current();
            let anim_pills_mounted = signal(state.semantic_animated_mode.get_untracked());
            effect(move || {
                if state.semantic_animated_mode.get() && !anim_pills_mounted.get_untracked() {
                    switcher_owner.run(|| {
                        request_animation_frame(move |_| {
                            if switcher_owner.is_live() && !anim_pills_mounted.get_untracked() {
                                let _ = anim_pills_mounted.try_set(true);
                            }
                        });
                    });
                }
            });
            let anim_pills = when(
                move || anim_pills_mounted.get(),
                move || {
                    let mut pills = view()
                        .w_full()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .style_with(move |s| {
                            if state.semantic_animated_mode.get() {
                                s
                            } else {
                                s.hidden()
                            }
                        });
                    for &set in AnimatedIconSet::ALL {
                        let tid = format!("semantic-anim-set-{}", set.prefix());
                        pills = pills.child(
                            nsh_base::button()
                                .test_id(tid.as_str())
                                .h(px(30.0))
                                .px(px(10.0))
                                .rounded(px(ui::RADIUS_MD))
                                .border_1()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .style_with(move |s| {
                                    if state.semantic_animated_set.get() == set {
                                        s.bg(theme::ink()).border_color(theme::ink())
                                    } else {
                                        s.bg(theme::sheet()).border_color(theme::line())
                                    }
                                })
                                .transition()
                                .duration(hover_ms())
                                .ease_out()
                                .hover(|s| s.opacity(0.88).translate_y(px(-1.0)))
                                .active(|s| s.scale(press_scale()))
                                .on_press(move |_: &()| state.set_semantic_animated_set(set))
                                .child(
                                    text(set.name())
                                        .font_family(theme::sans())
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_size(px(12.0))
                                        .line_height(px(16.0))
                                        .style_with(move |s| {
                                            if state.semantic_animated_set.get() == set {
                                                s.text_color(theme::background())
                                            } else {
                                                s.text_color(theme::ink())
                                            }
                                        }),
                                ),
                        );
                    }
                    pills.child(
                        nsh_base::button()
                            .test_id("semantic-play-all")
                            .h(px(30.0))
                            .px(px(10.0))
                            .rounded(px(ui::RADIUS_MD))
                            .border_1()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .style_with(move |s| {
                                if state.semantic_play_all.get() {
                                    s.bg(theme::accent_soft()).border_color(theme::ink())
                                } else {
                                    s.bg(theme::background()).border_color(theme::line())
                                }
                            })
                            .transition()
                            .duration(hover_ms())
                            .ease_out()
                            .hover(|s| s.bg(theme::inset()).translate_y(px(-1.0)))
                            .active(|s| s.scale(press_scale()))
                            .on_press(move |_: &()| state.toggle_semantic_play_all())
                            .child(dynamic(move || {
                                let active = state.semantic_play_all.get();
                                ui::glyph(
                                    if active { Lucide::Pause } else { Lucide::Play },
                                    12.0,
                                    if active {
                                        theme::ink
                                    } else {
                                        theme::secondary_ink
                                    },
                                )
                            }))
                            .child(
                                text(move || {
                                    if state.semantic_play_all.get() {
                                        i18n::tr("semantic.play_all")
                                    } else {
                                        i18n::tr("semantic.hover_to_play")
                                    }
                                })
                                .font_family(theme::sans())
                                .font_weight(FontWeight::MEDIUM)
                                .text_size(px(12.0))
                                .line_height(px(16.0))
                                .text_color(theme::ink()),
                            ),
                    )
                },
            );

            let mut static_pills = view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .style_with(move |s| {
                    if state.semantic_animated_mode.get() {
                        s.hidden()
                    } else {
                        s
                    }
                });
            for &set in SemanticSet::ALL {
                let tid = format!("semantic-set-{}", set.prefix());
                static_pills = static_pills.child(
                    nsh_base::button()
                        .test_id(tid.as_str())
                        .h(px(30.0))
                        .px(px(10.0))
                        .rounded(px(ui::RADIUS_MD))
                        .border_1()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .style_with(move |s| {
                            if state.semantic_set.get() == set {
                                s.bg(theme::ink()).border_color(theme::ink())
                            } else {
                                s.bg(theme::sheet()).border_color(theme::line())
                            }
                        })
                        .transition()
                        .duration(hover_ms())
                        .ease_out()
                        .hover(|s| s.opacity(0.88).translate_y(px(-1.0)))
                        .active(|s| s.scale(press_scale()))
                        .on_press(move |_: &()| state.set_semantic_set(set))
                        .child(
                            text(set.name())
                                .font_family(theme::sans())
                                .font_weight(FontWeight::MEDIUM)
                                .text_size(px(12.0))
                                .line_height(px(16.0))
                                .style_with(move |s| {
                                    if state.semantic_set.get() == set {
                                        s.text_color(theme::background())
                                    } else {
                                        s.text_color(theme::ink())
                                    }
                                }),
                        ),
                );
            }

            view()
                .test_id("semantic-set-switcher")
                .w_full()
                .child(static_pills)
                .child(anim_pills)
        })
        .into_element()
}

fn compact_axis_slider(
    test_id: &'static str,
    label_key: &'static str,
    value_pct: impl Fn() -> f32 + Copy + 'static,
    on_change: impl Fn(f32) + Copy + 'static,
) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .child(
            text(move || i18n::tr(label_key))
                .font_family(theme::sans())
                .text_size(px(11.0))
                .line_height(px(15.0))
                .text_color(theme::secondary_ink()),
        )
        .child(
            nsh_base::slider()
                .test_id(test_id)
                .w(px(92.0))
                .min(0.0)
                .max(100.0)
                .step(1.0)
                .value(move || {
                    Some(SliderValue::Single(
                        f64::from(value_pct()).clamp(0.0, 100.0),
                    ))
                })
                .accessibility_label(move || SharedString::from(i18n::tr(label_key)))
                .track_style(|s| s.h(px(18.0)).justify_center())
                .indicator_style(|s| s.h(px(3.0)).rounded_full().bg(theme::line_strong()))
                .range_style(|s| s.rounded_full().bg(theme::ink()))
                .thumb_style(|s| {
                    s.size(px(10.0))
                        .rounded_full()
                        .border_2()
                        .border_color(theme::ink())
                        .bg(theme::sheet())
                })
                .on_change(move |val: &SliderValue| {
                    on_change(((val.start() / 100.0).clamp(0.0, 1.0)) as f32);
                }),
        )
        .child(
            text(move || format!("{:.0}%", value_pct().round()))
                .w(px(30.0))
                .font_family(theme::mono())
                .tabular_nums()
                .text_size(px(10.5))
                .line_height(px(14.0))
                .text_color(theme::quiet()),
        )
        .into_element()
}

fn kubai_style_controls_bar(state: SiteState) -> AnyElement {
    dynamic(move || {
        let is_line = if state.semantic_animated_mode.get() {
            state.semantic_animated_set.get() == AnimatedIconSet::KubaiLine
        } else {
            state.semantic_set.get() == SemanticSet::KubaiLine
        };
        let is_layered = if state.semantic_animated_mode.get() {
            state.semantic_animated_set.get() == AnimatedIconSet::Kubai
        } else {
            state.semantic_set.get() == SemanticSet::Kubai
        };
        if !is_line && !is_layered {
            return view().into_element();
        }

        let bar_reveal = animated_value(if reduce_motion() { 1.0 } else { 0.0 });
        let bar_shift = animated_value(if reduce_motion() { 0.0 } else { -4.0 });
        if !reduce_motion() {
            request_animation_frame(move |_| {
                bar_reveal.timing(1.0, ui::motion::ENTER_MS, Easing::EaseOut);
                bar_shift.timing(0.0, ui::motion::ENTER_MS, Easing::EaseOut);
            });
        }

        if is_line {
            let mut variant_tabs = ui::compact_segmented_tabs();
            for variant in KubaiLineVariant::ALL {
                variant_tabs = variant_tabs.child(
                    ui::compact_option_tab_reactive(move || variant.localized_label())
                        .selected(move || state.line_variant.get() == variant)
                        .on_press(move |_: &()| state.set_line_variant(variant)),
                );
            }

            let mut preset_tabs = ui::compact_segmented_tabs();
            for (preset, tid) in [
                (LinePreset::Round, "line-preset-round"),
                (LinePreset::Neutral, "line-preset-neutral"),
                (LinePreset::Crisp, "line-preset-crisp"),
                (LinePreset::Sharp, "line-preset-sharp"),
            ] {
                preset_tabs = preset_tabs.child(
                    ui::compact_option_tab_reactive(move || model::localized_line_preset(preset))
                        .test_id(tid)
                        .selected(move || state.line_shape.get().preset() == Some(preset))
                        .on_press(move |_: &()| state.set_line_shape_immediate(preset.shape())),
                );
            }

            let shape_slider = nsh_base::slider()
                .test_id("line-shape-slider")
                .w(px(124.0))
                .min(0.0)
                .max(100.0)
                .step(1.0)
                .value(move || {
                    Some(SliderValue::Single(line_shape_slider_value(
                        state.line_shape.get(),
                    )))
                })
                .accessibility_label(move || {
                    SharedString::from(i18n::tr("inspector.shape_slider_a11y"))
                })
                .track_style(|s| s.h(px(18.0)).justify_center())
                .indicator_style(|s| s.h(px(3.0)).rounded_full().bg(theme::line_strong()))
                .range_style(|s| s.rounded_full().bg(theme::ink()))
                .thumb_style(|s| {
                    s.size(px(10.0))
                        .rounded_full()
                        .border_2()
                        .border_color(theme::ink())
                        .bg(theme::sheet())
                })
                .on_change(move |val: &SliderValue| {
                    state.set_line_shape(LineShape::from_slider(val.start().round() as f32));
                });

            let tune_btn = nsh_base::button()
                .test_id("line-shape-apart-toggle")
                .h(px(24.0))
                .px(px(8.0))
                .rounded(px(ui::RADIUS_SM))
                .border_1()
                .style_with(move |s| {
                    if state.line_shape_apart.get() {
                        s.bg(theme::accent_soft()).border_color(theme::ink())
                    } else {
                        s.bg(theme::raised()).border_color(theme::line())
                    }
                })
                .transition()
                .duration(hover_ms())
                .ease_out()
                .hover(|s| s.bg(theme::inset()))
                .active(|s| s.scale(press_scale()))
                .flex_row()
                .items_center()
                .accessibility_label(move || SharedString::from(i18n::tr("inspector.shape_tune")))
                .on_press(move |_: &()| {
                    state.line_shape_apart.update(|v| *v = !*v);
                })
                .child(
                    text(move || i18n::tr("inspector.shape_tune"))
                        .font_family(theme::sans())
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(px(11.0))
                        .line_height(px(15.0))
                        .text_color(theme::ink()),
                );

            let top_row = view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(10.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(ui::field_label_reactive(|| {
                            i18n::tr("inspector.line_style")
                        }))
                        .child(variant_tabs),
                )
                .child(view().w(px(1.0)).h(px(16.0)).bg(theme::line()))
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(ui::field_label_reactive(|| {
                            i18n::tr("inspector.style_engine")
                        }))
                        .child(preset_tabs)
                        .child(shape_slider)
                        .child(
                            text(move || model::format_line_shape_readout(state.line_shape.get()))
                                .test_id("line-shape-readout")
                                .font_family(theme::mono())
                                .tabular_nums()
                                .text_size(px(11.0))
                                .line_height(px(15.0))
                                .text_color(theme::quiet()),
                        )
                        .child(tune_btn),
                );

            let apart_drawer = when(
                move || state.line_shape_apart.get(),
                move || {
                    let drawer_reveal = animated_value(if reduce_motion() { 1.0 } else { 0.0 });
                    let drawer_shift = animated_value(if reduce_motion() { 0.0 } else { -4.0 });
                    if !reduce_motion() {
                        request_animation_frame(move |_| {
                            drawer_reveal.timing(1.0, 140.0, Easing::EaseOut);
                            drawer_shift.timing(0.0, 140.0, Easing::EaseOut);
                        });
                    }
                    let mut cap_tabs = ui::compact_segmented_tabs();
                    for (cap, key, tid) in [
                        (
                            LineCap::Round,
                            "inspector.shape_cap.round",
                            "line-axis-cap-round",
                        ),
                        (
                            LineCap::Flat,
                            "inspector.shape_cap.flat",
                            "line-axis-cap-flat",
                        ),
                    ] {
                        cap_tabs = cap_tabs.child(
                            ui::compact_option_tab_reactive(move || i18n::tr(key))
                                .test_id(tid)
                                .selected(move || state.line_shape.get().cap == cap)
                                .on_press(move |_: &()| {
                                    let cur = state.line_shape.get_untracked();
                                    state.set_line_shape_immediate(LineShape::new(
                                        cur.corner, cur.smooth, cur.space, cap,
                                    ));
                                }),
                        );
                    }

                    view()
                        .test_id("line-shape-axes")
                        .w_full()
                        .pt(px(8.0))
                        .border_t_1()
                        .border_color(theme::line())
                        .bind_opacity(&drawer_reveal)
                        .bind_translate_y(&drawer_shift)
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(14.0))
                        .child(compact_axis_slider(
                            "line-axis-corners",
                            "inspector.shape_axis.corners",
                            move || state.line_shape.get().corner * 100.0,
                            move |v| {
                                let cur = state.line_shape.get_untracked();
                                state.set_line_shape(LineShape::new(
                                    v, cur.smooth, cur.space, cur.cap,
                                ));
                            },
                        ))
                        .child(compact_axis_slider(
                            "line-axis-curves",
                            "inspector.shape_axis.curves",
                            move || state.line_shape.get().smooth * 100.0,
                            move |v| {
                                let cur = state.line_shape.get_untracked();
                                state.set_line_shape(LineShape::new(
                                    cur.corner, v, cur.space, cur.cap,
                                ));
                            },
                        ))
                        .child(compact_axis_slider(
                            "line-axis-spacing",
                            "inspector.shape_axis.spacing",
                            move || state.line_shape.get().space * 100.0,
                            move |v| {
                                let cur = state.line_shape.get_untracked();
                                state.set_line_shape(LineShape::new(
                                    cur.corner, cur.smooth, v, cur.cap,
                                ));
                            },
                        ))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    text(move || i18n::tr("inspector.shape_axis.ends"))
                                        .font_family(theme::sans())
                                        .text_size(px(11.0))
                                        .line_height(px(15.0))
                                        .text_color(theme::secondary_ink()),
                                )
                                .child(cap_tabs),
                        )
                        .into_element()
                },
            );

            return view()
                .test_id("semantic-kubai-line-style-panel")
                .w_full()
                .rounded(px(10.0))
                .border_1()
                .border_color(theme::line())
                .bg(theme::sheet())
                .px(px(12.0))
                .py(px(8.0))
                .bind_opacity(&bar_reveal)
                .bind_translate_y(&bar_shift)
                .flex_col()
                .gap(px(8.0))
                .child(top_row)
                .child(apart_drawer)
                .into_element();
        }

        let mut tabs = ui::compact_segmented_tabs();
        for variant in [KubaiVariant::Color, KubaiVariant::Soft] {
            let tid = match variant {
                KubaiVariant::Color => "semantic-kubai-color",
                KubaiVariant::Soft => "semantic-kubai-soft",
            };
            tabs = tabs.child(
                ui::compact_option_tab_reactive(move || variant.localized_label())
                    .test_id(tid)
                    .selected(move || state.variant.get() == variant)
                    .on_press(move |_: &()| state.set_variant(variant)),
            );
        }
        view()
            .test_id("semantic-kubai-variant-panel")
            .w_full()
            .rounded(px(10.0))
            .border_1()
            .border_color(theme::line())
            .bg(theme::sheet())
            .px(px(12.0))
            .py(px(7.0))
            .bind_opacity(&bar_reveal)
            .bind_translate_y(&bar_shift)
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(ui::field_label_reactive(|| {
                i18n::tr("inspector.palette_style")
            }))
            .child(tabs)
            .into_element()
    })
    .into_element()
}

fn usage_code_card(state: SiteState) -> AnyElement {
    let mut tabs = ui::compact_segmented_tabs();
    for kind in [SnippetKind::Tsx, SnippetKind::Rust] {
        let tid = match kind {
            SnippetKind::Tsx => "semantic-tab-tsx",
            SnippetKind::Rust => "semantic-tab-rust",
        };
        tabs = tabs.child(
            ui::compact_option_tab_reactive(move || kind.label().to_owned())
                .test_id(tid)
                .selected(move || state.semantic_snippet_kind.get() == kind)
                .on_press(move |_: &()| state.set_semantic_snippet_kind(kind)),
        );
    }

    view()
        .test_id("semantic-usage-card")
        .w_full()
        .rounded(px(14.0))
        .border_1()
        .border_color(theme::line())
        .bg(theme::sheet())
        .p(px(18.0))
        .flex_col()
        .gap(px(12.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    text(move || i18n::tr("semantic.usage_title"))
                        .font_family(theme::sans())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(14.0))
                        .line_height(px(20.0))
                        .text_color(theme::ink()),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(tabs)
                        .child(
                            ui::small_action_reactive(move || {
                                let code =
                                    demo_usage_snippet(state, state.semantic_snippet_kind.get());
                                let copied = state.semantic_copy.with(|c| {
                                    c.as_ref().is_some_and(|(txt, out)| {
                                        txt == &code && *out == Outcome::Copied
                                    })
                                });
                                if copied {
                                    i18n::tr("inspector.copied_short")
                                } else {
                                    i18n::tr("inspector.copy")
                                }
                            })
                            .test_id("semantic-copy-code")
                            .on_press(move |_: &()| {
                                let code = demo_usage_snippet(
                                    state,
                                    state.semantic_snippet_kind.get_untracked(),
                                );
                                state.copy_semantic_code(code);
                            }),
                        ),
                ),
        )
        .child(
            view()
                .w_full()
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .bg(theme::inset())
                .child(
                    text(move || demo_install_command(state, state.semantic_snippet_kind.get()))
                        .font_family(theme::mono())
                        .text_size(px(11.5))
                        .line_height(px(17.0))
                        .text_color(theme::secondary_ink()),
                ),
        )
        .child(
            view()
                .w_full()
                .flex_1()
                .p(px(12.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(theme::line())
                .bg(theme::background())
                .child(
                    text(move || demo_usage_snippet(state, state.semantic_snippet_kind.get()))
                        .test_id("semantic-code-snippet")
                        .font_family(theme::mono())
                        .text_size(px(11.5))
                        .line_height(px(18.0))
                        .text_color(theme::ink()),
                ),
        )
        .into_element()
}

fn cross_set_comparison(
    state: SiteState,
    cache: Rc<RefCell<SemanticGlyphCache>>,
    budget: SemanticFrameBudget,
) -> AnyElement {
    let badge_opacity = animated_value(1.0);
    let badge_shift = animated_value(0.0);
    let last_selected = stored(None::<(bool, SemanticIcon)>);
    effect(move || {
        let key = (
            state.semantic_animated_mode.get(),
            state.semantic_selected.get(),
        );
        let changed = last_selected.with(|prev| {
            let differed = prev.is_some_and(|p| p != key);
            *prev = Some(key);
            differed
        });
        if changed && !reduce_motion() {
            badge_opacity.set(0.55);
            badge_shift.set(2.0);
            request_animation_frame(move |_| {
                badge_opacity.timing(1.0, 120.0, Easing::EaseOut);
                badge_shift.timing(0.0, 120.0, Easing::EaseOut);
            });
        }
    });

    view()
        .test_id("semantic-comparison")
        .w_full()
        .rounded(px(14.0))
        .border_1()
        .border_color(theme::line())
        .bg(theme::sheet())
        .p(px(18.0))
        .flex_col()
        .gap(px(12.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            text(move || i18n::tr("semantic.compare_title"))
                                .role(AccessibilityRole::Header)
                                .font_family(theme::sans())
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(14.0))
                                .line_height(px(20.0))
                                .letter_spacing(theme::type_scale::heading_tracking())
                                .text_color(theme::ink()),
                        )
                        .child(
                            text(move || {
                                let icon = state.semantic_selected.get();
                                if state.semantic_animated_mode.get() {
                                    let a =
                                        icon.to_animated().unwrap_or(AnimatedSemanticIcon::Search);
                                    format!("AnimatedSemanticIcon::{a:?}  ·  \"{}\"", a.key())
                                } else {
                                    format!(
                                        "SemanticIcon::{}  ·  \"{}\"",
                                        rust_icon_variant(icon),
                                        icon.key()
                                    )
                                }
                            })
                            .test_id("semantic-selected-badge")
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(999.0))
                            .bg(theme::inset())
                            .bind_opacity(&badge_opacity)
                            .bind_translate_y(&badge_shift)
                            .font_family(theme::mono())
                            .text_size(px(11.0))
                            .line_height(px(16.0))
                            .text_color(theme::secondary_ink()),
                        )
                        .child(
                            nsh_base::button()
                                .test_id("semantic-copy-link")
                                .h(px(22.0))
                                .px(px(7.0))
                                .rounded(px(999.0))
                                .border_1()
                                .border_color(theme::line())
                                .bg(theme::background())
                                .transition()
                                .duration(hover_ms())
                                .ease_out()
                                .hover(|s| s.border_color(theme::line_strong()).bg(theme::inset()))
                                .active(|s| s.scale(press_scale()))
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .tooltip(ui::text_tooltip_reactive(
                                    move || state.current_route().to_hash(),
                                    Placement::Bottom,
                                ))
                                .accessibility_label(move || {
                                    SharedString::from(format!(
                                        "{}: {}",
                                        i18n::tr("inspector.copy"),
                                        state.current_route().to_hash()
                                    ))
                                })
                                .on_press(move |_: &()| state.copy_current_link())
                                .child(dynamic(move || {
                                    let copied = state.link_copied.get();
                                    ui::glyph(
                                        if copied { Lucide::Check } else { Lucide::Link },
                                        11.0,
                                        if copied { theme::ink } else { theme::quiet },
                                    )
                                })),
                        ),
                )
                .child(
                    text(move || {
                        if state.semantic_animated_mode.get() {
                            i18n::tr("semantic.animated_compare_hint")
                        } else {
                            i18n::tr("semantic.compare_hint")
                        }
                    })
                    .font_family(theme::sans())
                    .text_size(px(11.0))
                    .line_height(px(16.0))
                    .text_color(theme::quiet()),
                ),
        )
        .child({
            let compare_owner = Owner::current();
            let second_half_mounted = signal(false);
            compare_owner.run(|| {
                request_animation_frame(move |_| {
                    if compare_owner.is_live() {
                        let _ = second_half_mounted.try_set(true);
                    }
                });
            });
            let animated_mounted = signal(state.semantic_animated_mode.get_untracked());
            effect(move || {
                if state.semantic_animated_mode.get() && !animated_mounted.get_untracked() {
                    compare_owner.run(|| {
                        request_animation_frame(move |_| {
                            if compare_owner.is_live() && !animated_mounted.get_untracked() {
                                let _ = animated_mounted.try_set(true);
                            }
                        });
                    });
                }
            });
            let cache_anim = Rc::clone(&cache);
            let budget_anim = budget.clone();
            let build_static_card =
                move |set: SemanticSet,
                      cache: Rc<RefCell<SemanticGlyphCache>>,
                      budget: SemanticFrameBudget| {
                    let tid = format!("semantic-compare-{}", set.prefix());
                    nsh_base::button()
                        .test_id(tid.as_str())
                        .w(px(124.0))
                        .p(px(10.0))
                        .rounded(px(10.0))
                        .border_1()
                        .style_with(move |s| {
                            if state.semantic_set.get() == set {
                                s.border_color(theme::ink()).bg(theme::inset())
                            } else {
                                s.border_color(theme::line()).bg(theme::background())
                            }
                        })
                        .transition()
                        .duration(hover_ms())
                        .ease_out()
                        .hover(|s| {
                            s.border_color(theme::line_strong())
                                .bg(theme::inset())
                                .translate_y(px(-1.0))
                        })
                        .active(|s| s.scale(press_scale()))
                        .flex_col()
                        .items_center()
                        .gap(px(6.0))
                        .on_press(move |_: &()| state.set_semantic_set(set))
                        .child(reactive_static_glyph(
                            state,
                            cache,
                            move || set,
                            move || state.semantic_selected.get(),
                            24.0,
                            Some(budget),
                        ))
                        .child(
                            text(set.name())
                                .w_full()
                                .text_center()
                                .number_of_lines(1)
                                .font_family(theme::sans())
                                .font_weight(FontWeight::MEDIUM)
                                .text_size(px(11.0))
                                .line_height(px(15.0))
                                .text_color(theme::ink()),
                        )
                        .child(
                            text(move || state.semantic_selected.get().name_in(set).to_owned())
                                .w_full()
                                .text_center()
                                .number_of_lines(1)
                                .font_family(theme::mono())
                                .text_size(px(10.0))
                                .line_height(px(14.0))
                                .text_color(theme::quiet()),
                        )
                };
            let split = SemanticSet::ALL.len() / 2;
            let mut static_first = view().w_full().flex_row().flex_wrap().gap(px(8.0));
            for &set in &SemanticSet::ALL[..split] {
                static_first =
                    static_first.child(build_static_card(set, Rc::clone(&cache), budget.clone()));
            }
            let cache_second = Rc::clone(&cache);
            let budget_second = budget.clone();
            let static_row = view()
                .w_full()
                .flex_col()
                .gap(px(8.0))
                .style_with(move |s| {
                    if state.semantic_animated_mode.get() {
                        s.hidden()
                    } else {
                        s
                    }
                })
                .child(static_first)
                .child(when(
                    move || second_half_mounted.get(),
                    move || {
                        let mut static_second = view().w_full().flex_row().flex_wrap().gap(px(8.0));
                        for &set in &SemanticSet::ALL[split..] {
                            static_second = static_second.child(build_static_card(
                                set,
                                Rc::clone(&cache_second),
                                budget_second.clone(),
                            ));
                        }
                        static_second
                    },
                ));

            view().w_full().child(static_row).child(when(
                move || animated_mounted.get(),
                move || {
                    let mut anim_row = view()
                        .w_full()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(8.0))
                        .style_with(move |s| {
                            if state.semantic_animated_mode.get() {
                                s
                            } else {
                                s.hidden()
                            }
                        });
                    for &set in AnimatedIconSet::ALL {
                        let tid = format!("semantic-compare-anim-{}", set.prefix());
                        let hovered = signal(false);
                        anim_row = anim_row.child(
                            nsh_base::button()
                                .test_id(tid.as_str())
                                .w(px(164.0))
                                .p(px(14.0))
                                .rounded(px(10.0))
                                .border_1()
                                .style_with(move |s| {
                                    if state.semantic_animated_set.get() == set {
                                        s.border_color(theme::ink()).bg(theme::inset())
                                    } else {
                                        s.border_color(theme::line()).bg(theme::background())
                                    }
                                })
                                .transition()
                                .duration(hover_ms())
                                .ease_out()
                                .hover(|s| {
                                    s.border_color(theme::line_strong())
                                        .bg(theme::inset())
                                        .translate_y(px(-1.0))
                                })
                                .active(|s| s.scale(press_scale()))
                                .flex_col()
                                .items_center()
                                .gap(px(8.0))
                                .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
                                .on_mouse_leave(move |_: &MouseEvent| hovered.set(false))
                                .on_press(move |_: &()| state.set_semantic_animated_set(set))
                                .child(reactive_animated_glyph(
                                    state,
                                    Rc::clone(&cache_anim),
                                    move || set,
                                    move || {
                                        state
                                            .semantic_selected
                                            .get()
                                            .to_animated()
                                            .unwrap_or(AnimatedSemanticIcon::Search)
                                    },
                                    28.0,
                                    hovered,
                                    true,
                                    Some(budget_anim.clone()),
                                ))
                                .child(
                                    text(set.name())
                                        .w_full()
                                        .text_center()
                                        .number_of_lines(1)
                                        .font_family(theme::sans())
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_size(px(12.0))
                                        .line_height(px(16.0))
                                        .text_color(theme::ink()),
                                )
                                .child(
                                    text(move || {
                                        let a = state
                                            .semantic_selected
                                            .get()
                                            .to_animated()
                                            .unwrap_or(AnimatedSemanticIcon::Search);
                                        a.name_in(set).to_owned()
                                    })
                                    .w_full()
                                    .text_center()
                                    .number_of_lines(1)
                                    .font_family(theme::mono())
                                    .text_size(px(10.0))
                                    .line_height(px(14.0))
                                    .text_color(theme::quiet()),
                                ),
                        );
                    }
                    anim_row
                },
            ))
        })
        .into_element()
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ExplorerWindow {
    cols: usize,
    total_rows: usize,
    start_row: usize,
    end_row: usize,
    mounted_mask: u32,
}

fn explorer_recycled_static_card(
    state: SiteState,
    cache: Rc<RefCell<SemanticGlyphCache>>,
    budget: SemanticFrameBudget,
    icon_memo: Memo<Option<SemanticIcon>>,
    fast_scrolling: Signal<bool>,
) -> AnyElement {
    nsh_base::button()
        .w(px(EXPLORER_CARD_W))
        .h(px(EXPLORER_CARD_H))
        .py(px(10.0))
        .px(px(8.0))
        .rounded(px(10.0))
        .border_1()
        .style_with(move |s| match icon_memo.get() {
            None => s.hidden(),
            Some(icon) => {
                if state.semantic_selected.get() == icon {
                    s.border_color(theme::ink()).bg(theme::inset())
                } else {
                    s.border_color(theme::line()).bg(theme::sheet())
                }
            }
        })
        .hover(|s| s.border_color(theme::line_strong()).bg(theme::inset()))
        .active(|s| s.scale(press_scale()))
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(5.0))
        .accessibility_label(move || {
            icon_memo
                .get()
                .map(|icon| SharedString::from(icon.key()))
                .unwrap_or_default()
        })
        .on_press(move |_: &()| {
            if let Some(icon) = icon_memo.get_untracked() {
                state.select_semantic_icon(icon);
            }
        })
        .child(reactive_static_glyph_opt(
            state,
            cache,
            icon_memo,
            22.0,
            budget,
            fast_scrolling,
        ))
        .child(
            text(move || {
                icon_memo
                    .get()
                    .map(|icon| icon.key().to_owned())
                    .unwrap_or_default()
            })
            .w_full()
            .text_center()
            .number_of_lines(1)
            .font_family(theme::sans())
            .font_weight(FontWeight::MEDIUM)
            .text_size(px(11.0))
            .line_height(px(15.0))
            .text_color(theme::ink()),
        )
        .child(
            text(move || {
                icon_memo
                    .get()
                    .map(|icon| icon.name_in(state.semantic_set.get()).to_owned())
                    .unwrap_or_default()
            })
            .w_full()
            .text_center()
            .number_of_lines(1)
            .font_family(theme::mono())
            .text_size(px(9.5))
            .line_height(px(13.0))
            .text_color(theme::quiet()),
        )
        .into_element()
}

fn assigned_pool_row(slot: usize, start_row: usize, end_row: usize) -> Option<usize> {
    if start_row >= end_row {
        return None;
    }
    let rem = start_row % EXPLORER_POOL_ROWS;
    let delta = (slot + EXPLORER_POOL_ROWS - rem) % EXPLORER_POOL_ROWS;
    let row = start_row + delta;
    (row < end_row).then_some(row)
}

fn explorer_static_card(
    state: SiteState,
    cache: Rc<RefCell<SemanticGlyphCache>>,
    budget: SemanticFrameBudget,
    icon: SemanticIcon,
) -> AnyElement {
    let key = icon.key();
    let tid = format!("semantic-icon-{key}");
    nsh_base::button()
        .test_id(tid.as_str())
        .w(px(EXPLORER_CARD_W))
        .h(px(EXPLORER_CARD_H))
        .py(px(10.0))
        .px(px(8.0))
        .rounded(px(10.0))
        .border_1()
        .style_with(move |s| {
            if state.semantic_selected.get() == icon {
                s.border_color(theme::ink()).bg(theme::inset())
            } else {
                s.border_color(theme::line()).bg(theme::sheet())
            }
        })
        .transition()
        .duration(hover_ms())
        .ease_out()
        .hover(|s| {
            s.border_color(theme::line_strong())
                .bg(theme::inset())
                .translate_y(px(-1.0))
        })
        .active(|s| s.scale(press_scale()))
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(5.0))
        .tooltip(ui::text_tooltip_reactive(
            move || {
                let set = state.semantic_set.get();
                format!("{} -> {}/{}", key, set.prefix(), icon.name_in(set))
            },
            Placement::Bottom,
        ))
        .on_press(move |_: &()| state.select_semantic_icon(icon))
        .child(reactive_static_glyph(
            state,
            cache,
            move || state.semantic_set.get(),
            move || icon,
            22.0,
            Some(budget),
        ))
        .child(
            text(key)
                .w_full()
                .text_center()
                .number_of_lines(1)
                .font_family(theme::sans())
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(11.0))
                .line_height(px(15.0))
                .text_color(theme::ink()),
        )
        .child(
            text(move || icon.name_in(state.semantic_set.get()).to_owned())
                .w_full()
                .text_center()
                .number_of_lines(1)
                .font_family(theme::mono())
                .text_size(px(9.5))
                .line_height(px(13.0))
                .text_color(theme::quiet()),
        )
        .into_element()
}

fn explorer_animated_card(
    state: SiteState,
    cache: Rc<RefCell<SemanticGlyphCache>>,
    budget: SemanticFrameBudget,
    icon: AnimatedSemanticIcon,
) -> AnyElement {
    let sem_icon = icon.as_semantic();
    let key = icon.key();
    let tid = format!("semantic-icon-{key}");
    let hovered = signal(false);
    nsh_base::button()
        .test_id(tid.as_str())
        .w(px(EXPLORER_CARD_W))
        .h(px(EXPLORER_CARD_H))
        .py(px(10.0))
        .px(px(8.0))
        .rounded(px(10.0))
        .border_1()
        .style_with(move |s| {
            if state.semantic_selected.get() == sem_icon {
                s.border_color(theme::ink()).bg(theme::inset())
            } else {
                s.border_color(theme::line()).bg(theme::sheet())
            }
        })
        .transition()
        .duration(hover_ms())
        .ease_out()
        .hover(|s| {
            s.border_color(theme::line_strong())
                .bg(theme::inset())
                .translate_y(px(-1.0))
        })
        .active(|s| s.scale(press_scale()))
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(5.0))
        .tooltip(ui::text_tooltip_reactive(
            move || {
                let set = state.semantic_animated_set.get();
                format!("{} -> {}/{}", key, set.prefix(), icon.name_in(set))
            },
            Placement::Bottom,
        ))
        .on_mouse_enter(move |_: &MouseEvent| hovered.set(true))
        .on_mouse_leave(move |_: &MouseEvent| hovered.set(false))
        .on_press(move |_: &()| state.select_animated_semantic_icon(icon))
        .child(reactive_animated_glyph(
            state,
            cache,
            move || state.semantic_animated_set.get(),
            move || icon,
            22.0,
            hovered,
            false,
            Some(budget),
        ))
        .child(
            text(key)
                .w_full()
                .text_center()
                .number_of_lines(1)
                .font_family(theme::sans())
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(11.0))
                .line_height(px(15.0))
                .text_color(theme::ink()),
        )
        .child(
            text(move || icon.name_in(state.semantic_animated_set.get()).to_owned())
                .w_full()
                .text_center()
                .number_of_lines(1)
                .font_family(theme::mono())
                .text_size(px(9.5))
                .line_height(px(13.0))
                .text_color(theme::quiet()),
        )
        .into_element()
}

#[allow(clippy::too_many_arguments)]
fn explorer_section(
    state: SiteState,
    cache: Rc<RefCell<SemanticGlyphCache>>,
    budget: SemanticFrameBudget,
    measured_width: Signal<f32>,
    measured_height: Signal<f32>,
    above_explorer_h: Signal<f32>,
    scroll_y_bucket: Signal<i32>,
    fast_scrolling: Signal<bool>,
) -> AnyElement {
    let header_h = signal(84.0_f32);
    view()
        .test_id("semantic-explorer")
        .w_full()
        .flex_col()
        .gap(px(12.0))
        .child(
            view()
                .w_full()
                .flex_col()
                .gap(px(12.0))
                .on_layout(move |bounds: &Bounds<Points>| {
                    let h = bounds.size.height.0;
                    if h > 0.0 && (header_h.get_untracked() - h).abs() > 4.0 {
                        header_h.set(h);
                    }
                })
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            text(move || i18n::tr("semantic.explorer_title"))
                                .role(AccessibilityRole::Header)
                                .font_family(theme::sans())
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(15.0))
                                .line_height(px(21.0))
                                .letter_spacing(theme::type_scale::heading_tracking())
                                .text_color(theme::ink()),
                        )
                        .child(
                            text(move || {
                                let shown = if state.semantic_animated_mode.get() {
                                    filter_animated_icons(
                                        state.semantic_animated_set.get(),
                                        state.semantic_category.get(),
                                        &state.query.get(),
                                    )
                                    .len()
                                } else {
                                    filter_semantic_icons(
                                        state.semantic_set.get(),
                                        state.semantic_category.get(),
                                        &state.query.get(),
                                    )
                                    .len()
                                };
                                let count = model::count(shown);
                                i18n::tr_args("masthead.icon_count", &[("count", &count)])
                            })
                            .test_id("semantic-explorer-count")
                            .font_family(theme::sans())
                            .tabular_nums()
                            .text_size(px(12.0))
                            .line_height(px(18.0))
                            .text_color(theme::quiet()),
                        ),
                )
                .child(category_pills(state)),
        )
        .child(dynamic(move || {
            let animated = state.semantic_animated_mode.get();
            let query = state.query.get();
            let has_query = !query.trim().is_empty();

            if animated {
                let active_set = if has_query {
                    state.semantic_animated_set.get()
                } else {
                    state.semantic_animated_set.get_untracked()
                };
                let items = Rc::new(filter_animated_icons(
                    active_set,
                    state.semantic_category.get(),
                    &query,
                ));
                if items.is_empty() {
                    return empty_explorer();
                }
                if items.len() <= EXPLORER_DIRECT_LIMIT {
                    let mut grid = view()
                        .w_full()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(EXPLORER_CARD_GAP));
                    for &icon in items.iter() {
                        grid = grid.child(explorer_animated_card(
                            state,
                            Rc::clone(&cache),
                            budget.clone(),
                            icon,
                        ));
                    }
                    return grid.into_element();
                }
                let item_count = items.len();
                let mounted_mask = Rc::new(Cell::new(0u32));
                let window = computed(move || {
                    let w = measured_width.get();
                    let vh = measured_height.get();
                    let grid_top = 12.0 + above_explorer_h.get() + 18.0 + header_h.get() + 12.0;
                    let sy = (scroll_y_bucket.get().max(0) as f32) * EXPLORER_ROW_STRIDE;
                    let cols = ((w + EXPLORER_CARD_GAP) / (EXPLORER_CARD_W + EXPLORER_CARD_GAP))
                        .floor()
                        .max(1.0) as usize;
                    let total_rows = item_count.div_ceil(cols);
                    let rel_top = sy - grid_top;
                    let rel_bottom = sy + vh - grid_top;
                    let (start_row, end_row) = if rel_bottom <= -EXPLORER_ROW_STRIDE {
                        (0, 0)
                    } else {
                        let vis_start = ((rel_top / EXPLORER_ROW_STRIDE).floor().max(0.0) as usize)
                            .min(total_rows);
                        let vis_end = ((rel_bottom / EXPLORER_ROW_STRIDE).ceil().max(0.0) as usize)
                            .min(total_rows);
                        let s = if vis_end.saturating_sub(vis_start) >= EXPLORER_POOL_ROWS {
                            vis_start
                        } else {
                            vis_start.saturating_sub(1)
                        };
                        let e = (vis_end + 2).min(total_rows).min(s + EXPLORER_POOL_ROWS);
                        (s, e)
                    };
                    let mut mask = mounted_mask.get();
                    for r in start_row..end_row {
                        mask |= 1u32 << (r % EXPLORER_POOL_ROWS);
                    }
                    mounted_mask.set(mask);
                    ExplorerWindow {
                        cols,
                        total_rows,
                        start_row,
                        end_row,
                        mounted_mask: mask,
                    }
                });
                let mut host = view().w_full().relative().style_with(move |s| {
                    let total = window.get().total_rows;
                    let h = if total == 0 {
                        0.0
                    } else {
                        total as f32 * EXPLORER_ROW_STRIDE - EXPLORER_CARD_GAP
                    };
                    s.h(px(h))
                });
                for slot in 0..EXPLORER_POOL_ROWS {
                    let items_slot = Rc::clone(&items);
                    let cache_slot = Rc::clone(&cache);
                    let budget_slot = budget.clone();
                    let row_spec = computed(move || {
                        let w = window.get();
                        assigned_pool_row(slot, w.start_row, w.end_row).map(|r| (r, w.cols))
                    });
                    host = host.child(
                        view()
                            .absolute()
                            .left(px(0.0))
                            .right(px(0.0))
                            .style_with(move |s| match row_spec.get() {
                                Some((r, _)) => s.top(px(r as f32 * EXPLORER_ROW_STRIDE)),
                                None => s.top(px(0.0)).hidden(),
                            })
                            .child(dynamic(move || {
                                let Some((r, cols)) = row_spec.get() else {
                                    return view().into_element();
                                };
                                let start = r * cols;
                                let end = (start + cols).min(items_slot.len());
                                let mut row = view()
                                    .w_full()
                                    .h(px(EXPLORER_CARD_H))
                                    .flex_row()
                                    .gap(px(EXPLORER_CARD_GAP));
                                for &icon in &items_slot[start..end] {
                                    row = row.child(explorer_animated_card(
                                        state,
                                        Rc::clone(&cache_slot),
                                        budget_slot.clone(),
                                        icon,
                                    ));
                                }
                                row.into_element()
                            })),
                    );
                }
                return host.into_element();
            }

            let active_set = if has_query {
                state.semantic_set.get()
            } else {
                state.semantic_set.get_untracked()
            };
            let items = Rc::new(filter_semantic_icons(
                active_set,
                state.semantic_category.get(),
                &query,
            ));
            if items.is_empty() {
                return empty_explorer();
            }
            if items.len() <= EXPLORER_DIRECT_LIMIT {
                let mut grid = view()
                    .w_full()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(EXPLORER_CARD_GAP));
                for &icon in items.iter() {
                    grid = grid.child(explorer_static_card(
                        state,
                        Rc::clone(&cache),
                        budget.clone(),
                        icon,
                    ));
                }
                return grid.into_element();
            }

            let item_count = items.len();
            let mounted_mask = Rc::new(Cell::new(0u32));
            let window = computed(move || {
                let w = measured_width.get();
                let vh = measured_height.get();
                let grid_top = 12.0 + above_explorer_h.get() + 18.0 + header_h.get() + 12.0;
                let sy = (scroll_y_bucket.get().max(0) as f32) * EXPLORER_ROW_STRIDE;
                let cols = ((w + EXPLORER_CARD_GAP) / (EXPLORER_CARD_W + EXPLORER_CARD_GAP))
                    .floor()
                    .max(1.0) as usize;
                let total_rows = item_count.div_ceil(cols);
                let rel_top = sy - grid_top;
                let rel_bottom = sy + vh - grid_top;
                let (start_row, end_row) = if rel_bottom <= -EXPLORER_ROW_STRIDE {
                    (0, 0)
                } else {
                    let vis_start =
                        ((rel_top / EXPLORER_ROW_STRIDE).floor().max(0.0) as usize).min(total_rows);
                    let vis_end = ((rel_bottom / EXPLORER_ROW_STRIDE).ceil().max(0.0) as usize)
                        .min(total_rows);
                    let s = if vis_end.saturating_sub(vis_start) >= EXPLORER_POOL_ROWS {
                        vis_start
                    } else {
                        vis_start.saturating_sub(1)
                    };
                    let e = (vis_end + 2).min(total_rows).min(s + EXPLORER_POOL_ROWS);
                    (s, e)
                };
                let mut mask = mounted_mask.get();
                for r in start_row..end_row {
                    mask |= 1u32 << (r % EXPLORER_POOL_ROWS);
                }
                mounted_mask.set(mask);
                ExplorerWindow {
                    cols,
                    total_rows,
                    start_row,
                    end_row,
                    mounted_mask: mask,
                }
            });
            let mut host = view().w_full().relative().style_with(move |s| {
                let total = window.get().total_rows;
                let h = if total == 0 {
                    0.0
                } else {
                    total as f32 * EXPLORER_ROW_STRIDE - EXPLORER_CARD_GAP
                };
                s.h(px(h))
            });
            for slot in 0..EXPLORER_POOL_ROWS {
                let items_slot = Rc::clone(&items);
                let cache_slot = Rc::clone(&cache);
                let budget_slot = budget.clone();
                let row_spec = computed(move || {
                    let w = window.get();
                    assigned_pool_row(slot, w.start_row, w.end_row).map(|r| (r, w.cols))
                });
                let slot_mount_cols = computed(move || {
                    let w = window.get();
                    ((w.mounted_mask & (1u32 << slot)) != 0).then_some(w.cols)
                });
                host = host.child(
                    view()
                        .absolute()
                        .left(px(0.0))
                        .right(px(0.0))
                        .style_with(move |s| match row_spec.get() {
                            Some((r, _)) => s.top(px(r as f32 * EXPLORER_ROW_STRIDE)),
                            None => s.top(px(0.0)).hidden(),
                        })
                        .child(dynamic(move || {
                            let Some(cols) = slot_mount_cols.get() else {
                                return view().into_element();
                            };
                            let mut row = view()
                                .w_full()
                                .h(px(EXPLORER_CARD_H))
                                .flex_row()
                                .gap(px(EXPLORER_CARD_GAP));
                            for col in 0..cols {
                                let items_cell = Rc::clone(&items_slot);
                                let cell_icon = computed(move || {
                                    let (r, c) = row_spec.get()?;
                                    items_cell.get(r * c + col).copied()
                                });
                                row = row.child(explorer_recycled_static_card(
                                    state,
                                    Rc::clone(&cache_slot),
                                    budget_slot.clone(),
                                    cell_icon,
                                    fast_scrolling,
                                ));
                            }
                            row.into_element()
                        })),
                );
            }
            host.into_element()
        }))
        .into_element()
}

fn empty_explorer() -> AnyElement {
    view()
        .w_full()
        .py(px(36.0))
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .child(
            text(i18n::tr("semantic.empty"))
                .font_family(theme::sans())
                .text_size(px(13.0))
                .text_color(theme::quiet()),
        )
        .into_element()
}

fn category_pills(state: SiteState) -> AnyElement {
    dynamic(move || {
        let _lang = i18n::active_locale();
        let active_cat = state.semantic_category.get();
        let animated = state.semantic_animated_mode.get();
        let total = if animated {
            AnimatedSemanticIcon::COUNT
        } else {
            SemanticIcon::COUNT
        };
        let mut row = view()
            .test_id("semantic-category-pills")
            .w_full()
            .flex_row()
            .flex_wrap()
            .gap(px(6.0));

        row = row.child(category_pill(
            "semantic-cat-all",
            format!("{} ({total})", i18n::tr("category.all")),
            active_cat.is_none(),
            move || state.set_semantic_category(None),
        ));

        for &cat in SemanticCategory::ALL {
            if animated
                && !AnimatedSemanticIcon::ALL
                    .iter()
                    .any(|icon| icon.category() == cat)
            {
                continue;
            }
            let tid = format!("semantic-cat-{}", cat.key());
            row = row.child(category_pill(
                &tid,
                category_label(cat),
                active_cat == Some(cat),
                move || state.set_semantic_category(Some(cat)),
            ));
        }

        row.into_element()
    })
    .into_element()
}

fn category_pill(
    tid: &str,
    label: String,
    active: bool,
    on_click: impl Fn() + 'static,
) -> AnyElement {
    nsh_base::button()
        .test_id(tid)
        .h(px(26.0))
        .px(px(10.0))
        .rounded(px(999.0))
        .border_1()
        .border_color(if active { theme::ink() } else { theme::line() })
        .bg(if active { theme::ink() } else { theme::sheet() })
        .transition()
        .duration(hover_ms())
        .ease_out()
        .hover(|s| s.opacity(0.86).translate_y(px(-1.0)))
        .active(|s| s.scale(press_scale()))
        .items_center()
        .justify_center()
        .on_press(move |_: &()| on_click())
        .child(
            text(label)
                .font_family(theme::sans())
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(11.0))
                .line_height(px(15.0))
                .text_color(if active {
                    theme::background()
                } else {
                    theme::secondary_ink()
                }),
        )
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        model::Library,
        store::{CollectionKind, load_chunk_sync, load_index_sync, load_semantic_pack_sync},
    };

    #[test]
    fn all_12_curated_semantic_sets_decode_and_render_all_icons_from_packs() {
        for &set in SemanticSet::ALL {
            let pack_key = format!("static-{}", set.prefix());
            let pack = load_semantic_pack_sync(&pack_key);
            assert_eq!(pack.entries.len(), SemanticIcon::COUNT);
            let lib = Library::by_key(set.prefix())
                .unwrap_or_else(|| panic!("missing library for semantic set {}", set.prefix()));
            assert_eq!(pack.kind, lib.kind());
            let idx = load_index_sync(lib.0);

            for &icon in SemanticIcon::ALL {
                assert_eq!(SemanticIcon::ALL[icon as usize], icon);
                let name = icon.name_in(set);
                let pack_raw = pack.raw_bytes(icon as usize).unwrap_or_else(|| {
                    panic!(
                        "semantic bundle {} missing icon {} ({})",
                        pack_key,
                        icon.key(),
                        name
                    )
                });
                let icon_idx = idx.find_by_name(name).unwrap_or_else(|| {
                    panic!(
                        "semantic icon {} -> {}:{} missing from index.pack",
                        icon.key(),
                        set.prefix(),
                        name
                    )
                });
                let rec = idx.records[icon_idx as usize];
                let chunk = load_chunk_sync(lib.0, false, rec.chunk_id);
                let raw_slice = &chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize];
                assert_eq!(
                    pack_raw,
                    raw_slice,
                    "semantic bundle {} payload mismatch vs collection chunk for {}:{}",
                    pack_key,
                    set.prefix(),
                    name
                );

                let svg = match lib.kind() {
                    CollectionKind::Publisher => {
                        let compiled = nsh_icons_core::CompiledIcon::decode(pack_raw)
                            .unwrap_or_else(|e| {
                                panic!(
                                    "semantic icon {} -> {}:{} decode failed: {e}",
                                    icon.key(),
                                    set.prefix(),
                                    name
                                )
                            });
                        nsh_icons_core::emit_compiled_svg(
                            &compiled,
                            nsh_icons_core::RenderOptions::default(),
                        )
                    }
                    CollectionKind::KubaiLayered => nsh_icons_kubai::render_layered_template(
                        pack_raw,
                        PreviewStyle::probe().kubai_style(),
                        pack.tone(icon as usize),
                    ),
                    CollectionKind::KubaiDuotone => {
                        let json = std::str::from_utf8(pack_raw).expect("duotone JSON UTF-8");
                        nsh_icons_kubai::duotone::render_record_json(
                            json,
                            PreviewStyle::probe().kubai_duotone_style(),
                            pack.tone(icon as usize),
                        )
                    }
                    CollectionKind::KubaiLine => {
                        let json = std::str::from_utf8(pack_raw).expect("kubai-line JSON UTF-8");
                        nsh_icons_kubai::line::render_record_json(
                            json,
                            PreviewStyle::probe().kubai_line_style(),
                            pack.tone(icon as usize),
                        )
                    }
                };
                assert!(
                    svg.contains("<svg"),
                    "semantic icon {} -> {}:{} rendered empty SVG",
                    icon.key(),
                    set.prefix(),
                    name
                );
            }
        }
    }

    #[test]
    fn all_5_curated_animated_semantic_sets_decode_and_animate_all_icons_from_packs() {
        for &set in AnimatedIconSet::ALL {
            let pack_key = format!("anim-{}", set.prefix());
            let pack = load_semantic_pack_sync(&pack_key);
            assert_eq!(pack.entries.len(), AnimatedSemanticIcon::COUNT);
            let lib = Library::by_key(set.prefix()).unwrap_or_else(|| {
                panic!("missing library for animated semantic set {}", set.prefix())
            });
            assert_eq!(pack.kind, lib.kind());
            let idx = load_index_sync(lib.0);

            for &icon in AnimatedSemanticIcon::ALL {
                assert_eq!(AnimatedSemanticIcon::ALL[icon as usize], icon);
                let name = icon.name_in(set);
                let entry = pack.entries[icon as usize];
                assert!(
                    entry.is_animated(),
                    "animated semantic bundle {} entry {} ({}) not marked animated",
                    pack_key,
                    icon.key(),
                    name
                );
                let pack_raw = pack.raw_bytes(icon as usize).expect("semantic raw bytes");
                let icon_idx = idx.find_by_name(name).unwrap_or_else(|| {
                    panic!(
                        "animated semantic icon {} -> {}:{} missing from index.pack",
                        icon.key(),
                        set.prefix(),
                        name
                    )
                });
                let rec = idx.records[icon_idx as usize];
                assert!(
                    rec.is_animated(),
                    "animated semantic icon {} -> {}:{} is not marked animated in pack",
                    icon.key(),
                    set.prefix(),
                    name
                );
                let chunk = load_chunk_sync(lib.0, false, rec.chunk_id);
                let raw_slice = &chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize];
                assert_eq!(pack_raw, raw_slice);

                match lib.kind() {
                    CollectionKind::Publisher => {
                        let compiled = nsh_icons_core::CompiledIcon::decode(pack_raw)
                            .unwrap_or_else(|e| {
                                panic!(
                                    "animated semantic icon {} -> {}:{} decode failed: {e}",
                                    icon.key(),
                                    set.prefix(),
                                    name
                                )
                            });
                        assert!(
                            compiled.is_animated(),
                            "animated semantic icon {} -> {}:{} VA01 payload is not animated",
                            icon.key(),
                            set.prefix(),
                            name
                        );
                    }
                    CollectionKind::KubaiLayered => {
                        let motion = pack
                            .motion_bytes(icon as usize)
                            .expect("kubai layered motion bytes in anim-kubai.pack");
                        let spec = nsh_icons_kubai::layered_motion_spec(motion);
                        assert!(spec.duration_ms() > 0.0);
                    }
                    CollectionKind::KubaiDuotone | CollectionKind::KubaiLine => {
                        let json = std::str::from_utf8(pack_raw).expect("kubai JSON UTF-8");
                        assert!(!json.is_empty());
                    }
                }
            }
        }
    }
}
